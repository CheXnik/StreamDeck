// ================================================ // ПРОГРАММА STREAMDECK
// Окно настроек (src/, Preact) и работа в фоне: связь с платой (deck.rs) и выполнение биндов (actions.rs).
// Закрыл окно - программа работает дальше, иконка в трее. Выход - через меню этой иконки.
//
// Окно говорит с программой командами (get_state, save_config, ...), а программа сообщает окну
// события: status (связь с платой), key (нажатия - подсветить кнопку), log (журнал), plugin_state и plugin_runtime;
// режим разработчика плагинов (dev.rs) - plugins, dev, plugin_log, show_plugin.
// Тот же файл программы с флагом --plugin-host - процесс плагина (host/): main() отдаёт его туда до Tauri.
// Второй запуск с --dev-link/--dev-reload <папка> (deckling dev) отдаёт папку разработки первой копии и выходит.
// Двойной щелчок по файлу .deckling (0.17.0) открывает окно установки: macOS присылает файл событием Opened, Windows -
// аргументом запуска (второй запуск - через single-instance); файлы ждут окна в OPENED (opened_files).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")] // без чёрного окна консоли на Windows

mod actions;
#[cfg(windows)]
mod autostart_win;
mod boardlog;
mod catalog;
mod claude;
mod config;
mod deck;
mod dev;
mod diag;
mod flash;
#[cfg(windows)]
mod glass_win;
mod host;
mod hotkey;
mod lang;
mod music;
mod net;
mod oauth;
mod plugin_host;
mod plugins;
#[cfg(windows)]
mod port_win;
mod protocol;
mod raycast;
mod secrets;
mod session;
mod shipped;
mod shot;
mod snip;
mod sound;
mod state;
mod thumb;
#[cfg(windows)]
mod window_win;

use actions::{At, Hold, Job, MainThread, Reply, Trigger};
use config::{Action, Config};
use deck::{DeckMsg, PortInfo};
use plugin_host::Hosts;
use session::Fill;
use serde::Serialize;
use serde_json::{Map, Value};
use ts_rs::TS;
use state::{Hub, Level, LogLine, Status, Ui, UiEvent};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::thread;
use std::time::Duration;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt};
use tauri_plugin_clipboard_manager::ClipboardExt;
use tauri_plugin_dialog::DialogExt;

struct App {
    hub: Hub,
    deck: Sender<DeckMsg>,
    jobs: Sender<Job>,
    hosts: Hosts, // процессы плагинов с кодом (plugin_host.rs)
    dev: Arc<dev::Dev>, // режим разработчика плагинов: папки разработки (dev.json)
    catalog: Arc<catalog::Catalog>, // каталог плагинов (catalog.rs)
    config_path: PathBuf,
    shot_folder: PathBuf, // папка скриншотов, если в настройках не задана
    log_dir: PathBuf,     // папка журналов: технический журнал (diag.rs) и сохранённые журналы платы
    capture: AtomicU64,   // номер записи сочетания в окне - для страховки ниже
}

const CAPTURE_MAX: Duration = Duration::from_secs(15); // дольше системные сочетания выключенными не держим

// ================================================ // КОМАНДЫ ОКНА
#[derive(TS, Serialize)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
struct Snapshot {
    config: Config,
    status: Status,
    log: Vec<LogLine>,
    config_path: String,
    shot_folder: String,
    log_dir: String,
    version: &'static str,
    firmware: Option<flash::Bundled>, // прошивка платы, вложенная в программу (None - сборка без неё)
    glass: &'static str, // "native" - окно прозрачное, шапка и панели стеклом; "off" - прозрачность выключена в Windows; "" - сплошные
    titlebar: &'static str, // "overlay" - кнопки окна macOS лежат поверх страницы; "windows" - кнопки окна рисует страница; "" - шапка системы
    plugins: Vec<plugins::PluginInfo>, // установленные плагины (plugins.rs)
    plugin_states: Vec<plugin_host::PluginStateNote>, // состояния экземпляров на кнопках (подпись, картинка)
    plugin_runtime: Vec<plugin_host::PluginRuntime>,  // процессы плагинов: работают, на паузе
    dev: dev::DevMode,                                // режим разработчика плагинов: включён ли, какие папки
    catalog: catalog::CatalogState,                   // каталог плагинов: что можно поставить и обновить
    keep: String, // что страница сохранила, когда окно закрывали (Windows: там окно уничтожается, window_win.rs)
}

fn main_window(app: &AppHandle) -> Option<&tauri::utils::config::WindowConfig> {
    app.config().app.windows.iter().find(|w| w.label == "main")
}

// Прозрачно ли окно: в tauri.conf.json у него transparent - тогда сквозь шапку и панели видно, что за окном (обои,
// другие окна), размытое: силу размытия ставит окно командой set_blur. Берётся из настроек окна, чтобы окно и страница
// не разошлись. Windows 11 - слоем glass_win.rs; "off" - там выключены «Эффекты прозрачности», тогда панели сплошные
fn glass(app: &AppHandle) -> &'static str {
    #[cfg(windows)]
    return window_win::glass(app);
    #[cfg(not(windows))]
    {
        let on = main_window(app).is_some_and(|w| w.transparent);
        if cfg!(target_os = "macos") && on { "native" } else { "" }
    }
}

// Кнопки окна macOS поверх страницы (titleBarStyle: Overlay): тогда окно кладёт боковую панель во всю высоту, а кнопки
// окна - на неё, как в программах Apple. На Windows системной шапки нет (window_win.rs): кнопки окна рисует страница
fn titlebar(app: &AppHandle) -> &'static str {
    if cfg!(windows) {
        return "windows";
    }
    let on = main_window(app).is_some_and(|w| w.decorations && w.title_bar_style == tauri::TitleBarStyle::Overlay);
    if cfg!(target_os = "macos") && on { "overlay" } else { "" }
}

// Сила размытия того, что за прозрачным окном, px (ползунок «Размытие»: «Настройки» → «Оформление»). Штатные windowEffects
// macOS силу менять не дают, поэтому - закрытая функция WindowServer, как у iTerm2 и kitty. Ищется во время работы, а не
// связывается жёстко: пропадёт в новой macOS - программа всё равно запустится. Тогда окно размывает системным эффектом
// sidebar (как до 0.12.0), а окно получает ошибку и выключает ползунок. С закрытой функцией в App Store не пустят.
// Без async: окно macOS трогают только с главного потока
#[tauri::command]
fn set_blur(window: tauri::WebviewWindow, radius: u32) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let err = blur_behind(&window, radius.min(100) as i32);
        if err.is_err() {
            use tauri::window::{Effect, EffectState, EffectsBuilder};
            let _ = window.set_effects(EffectsBuilder::new().effect(Effect::Sidebar).state(EffectState::FollowsWindowActiveState).build());
        }
        err
    }
    #[cfg(windows)]
    {
        let _ = window;
        glass_win::set_blur(radius.min(100)).map_err(|e| {
            diag::warn("app", format!("window blur failed: {e}"));
            format!("Windows не дала размыть окно: {}", e.message())
        })
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let _ = (window, radius);
        Err("Размытие окна есть только на macOS и Windows".into())
    }
}

// Стекло с первого кадра: на macOS фон окна - почти прозрачный, размытие - стандартное, пока страница не прислала своё
// (set_blur из applyBlur). backgroundColor из tauri.conf.json нужен Windows, а на macOS без windowEffects он закрасил бы
// всё, что за окном: NSWindow заливает им себя целиком.
// Альфа фона 1/255, а не 0: окно с совсем прозрачным фоном macOS считает «без формы» и рисует ему старые углы 16 pt
// с жёсткой тёмной рамкой. С едва заметным фоном углы и обводка - как у обычных окон.
// Проверено снимками окна на macOS 27 (app/CLAUDE.md, «Стекло»)
#[cfg(target_os = "macos")]
fn glass_setup(app: &AppHandle) {
    const BLUR_START: i32 = 30; // как BLUR_DEF в src/state/glass.ts
    if glass(app) != "native" {
        return;
    }
    let Some(w) = app.get_webview_window("main") else { return };
    let _ = w.set_background_color(Some(tauri::window::Color(0, 0, 0, 1)));
    let _ = blur_behind(&w, BLUR_START);
}

// «Открыть настройки Windows» в «Оформлении»: Персонализация → Цвета, там «Эффекты прозрачности»
#[tauri::command]
fn open_transparency_settings(app: State<'_, App>) {
    let actions = vec![Action::Open { target: "ms-settings:colors".into() }];
    let at = At { key: 0, page: app.hosts.page() + 1, trigger: Trigger::Tap }; // не с кнопки: номера кнопок - 1..6
    let _ = app.jobs.send(Job { actions, what: "Настройки прозрачности".into(), hold: Hold::No, at, reply: Reply::default() });
}

#[cfg(target_os = "macos")]
fn blur_behind(window: &tauri::WebviewWindow, radius: i32) -> Result<(), String> {
    use std::ffi::{c_char, c_void};
    extern "C" {
        fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    }
    const RTLD_DEFAULT: *mut c_void = -2isize as *mut c_void;
    unsafe {
        let conn = dlsym(RTLD_DEFAULT, c"CGSMainConnectionID".as_ptr());
        let set = dlsym(RTLD_DEFAULT, c"CGSSetWindowBackgroundBlurRadius".as_ptr());
        if conn.is_null() || set.is_null() {
            diag::warn("app", "CGSSetWindowBackgroundBlurRadius not found: blur falls back to the system sidebar effect");
            return Err("Эта macOS не даёт менять размытие: за панелями размывает сама система".into());
        }
        let conn: unsafe extern "C" fn() -> i32 = std::mem::transmute(conn);
        let set: unsafe extern "C" fn(i32, isize, i32) -> i32 = std::mem::transmute(set);
        let ns = window.ns_window().map_err(|e| e.to_string())? as *const objc2::runtime::AnyObject;
        let num: isize = objc2::msg_send![&*ns, windowNumber];
        match set(conn(), num, radius) {
            0 => Ok(()),
            err => {
                diag::warn("app", format!("CGSSetWindowBackgroundBlurRadius({radius}) failed: {err}"));
                Err(format!("macOS не дала размыть окно (ошибка {err})"))
            }
        }
    }
}

#[tauri::command]
fn get_state(handle: AppHandle, app: State<'_, App>) -> Snapshot {
    Snapshot {
        config: (*app.hub.config()).clone(),
        status: app.hub.status(),
        log: app.hub.log_lines(),
        config_path: app.config_path.display().to_string(),
        shot_folder: app.shot_folder.display().to_string(),
        log_dir: app.log_dir.display().to_string(),
        version: env!("CARGO_PKG_VERSION"),
        firmware: flash::bundled(),
        glass: glass(&handle),
        titlebar: titlebar(&handle),
        plugins: plugins::list(),
        plugin_states: app.hosts.states(),
        plugin_runtime: app.hosts.runtime(),
        dev: app.dev.get(),
        catalog: app.catalog.state(),
        #[cfg(windows)]
        keep: window_win::kept(),
        #[cfg(not(windows))]
        keep: String::new(),
    }
}

// Windows: страница нарисована - окно можно показать (window_win.rs)
#[tauri::command]
async fn window_ready(app: AppHandle) {
    #[cfg(windows)]
    {
        window_win::ready(&app);
        show_plugin(&app.state::<App>());
    }
    #[cfg(not(windows))]
    let _ = app;
}

// Windows: окно закрыли, и страница дослала всё несохранённое (событие closing)
#[tauri::command]
async fn close_window(app: AppHandle, keep: String) {
    #[cfg(windows)]
    window_win::finish(&app, keep);
    #[cfg(not(windows))]
    let _ = (app, keep);
}

// Мониторы для действия «Скриншот», слева направо. Без async: на macOS названия мониторов даёт только главный поток
#[tauri::command]
fn list_monitors() -> Result<Vec<shot::Monitor>, String> {
    shot::monitors()
}

// Выбор папки и звука - системным окном. async: окно ждёт ответа человека не на главном потоке.
// title - заголовок окна выбора (папка скриншотов, папка для Claude Code)
#[tauri::command]
async fn pick_folder(app: AppHandle, title: Option<String>) -> Option<String> {
    let title = title.unwrap_or_else(|| "Папка для скриншотов".into());
    app.dialog().file().set_title(title).blocking_pick_folder().map(|p| p.to_string())
}

#[tauri::command]
async fn pick_sound(app: AppHandle) -> Option<String> {
    app.dialog().file().set_title("Звук скриншота").add_filter("Звук", &["wav", "mp3"]).blocking_pick_file().map(|p| p.to_string())
}

// Выбрать файл системным окном: плагин .deckling, файл для поля плагина. extensions - без точки ("deckling"), пусто - любой
#[tauri::command]
async fn pick_file(app: AppHandle, title: String, extensions: Vec<String>, kind: Option<String>) -> Option<String> {
    let mut d = app.dialog().file().set_title(title);
    if !extensions.is_empty() {
        let ext: Vec<&str> = extensions.iter().map(String::as_str).collect();
        d = d.add_filter(kind.unwrap_or_else(|| ext.join(", ")), &ext);
    }
    d.blocking_pick_file().map(|p| p.to_string())
}

// ================================================ // ПЛАГИНЫ (plugins.rs)
// Установленные: список для окна (и в get_state), поставить из файла (сначала read_plugin - что в нём и какие
// разрешения он просит, окно показывает это человеку; потом install_plugin), удалить. Включён ли плагин - в настройках
// (config.plugins), их правит окно. Файлы и распаковка - async: не на главном потоке
#[tauri::command]
fn list_plugins() -> Vec<plugins::PluginInfo> {
    plugins::list()
}

#[tauri::command]
async fn read_plugin(path: String) -> Result<plugins::PluginPreview, String> {
    plugins::preview(std::path::Path::new(&path)).inspect_err(|e| diag::warn("plugin", format!("{path} refused: {e}")))
}

#[tauri::command]
async fn install_plugin(app: State<'_, App>, path: String) -> Result<plugins::PluginInfo, String> {
    match plugins::install(std::path::Path::new(&path)) {
        Ok((p, old)) => {
            diag::info("plugin", format!("{} {} installed from {path}", p.id, p.version));
            app.hosts.plugin_changed(&p.id); // старый процесс плагина - остановить
            let what = match old {
                Some(v) => format!("обновлён с {v} до {}", p.version),
                None => format!("{} установлен", p.version),
            };
            app.hub.log(Level::Info, format!("Плагин {} {what}", p.name));
            app.catalog.changed(); // в каталоге он теперь «установлен» (или обновлять больше нечего)
            Ok(p)
        }
        Err(e) => {
            diag::warn("plugin", format!("{path} not installed: {e}"));
            app.hub.log(Level::Error, format!("Плагин не установлен: {e}"));
            Err(e)
        }
    }
}

#[tauri::command]
async fn remove_plugin(app: State<'_, App>, id: String) -> Result<(), String> {
    let name = plugins::remove(&id).inspect_err(|e| app.hub.log(Level::Error, e.clone()))?;
    app.hosts.plugin_changed(&id);
    app.catalog.changed();
    diag::info("plugin", format!("{id} removed"));
    app.hub.log(Level::Info, format!("Плагин {name} удалён. Кнопки с его действиями остались: они заработают, если поставить его снова"));
    Ok(())
}

// Список для поля select { list } в форме действия: его строит код плагина (до 10 с). settings - форма как сейчас
#[tauri::command]
async fn plugin_list(app: State<'_, App>, plugin: String, list: String, action: Option<String>, settings: Map<String, Value>) -> Result<Vec<plugin_host::ListItem>, String> {
    let hosts = app.hosts.clone();
    let r = tauri::async_runtime::spawn_blocking(move || hosts.list(&plugin, &list, action.as_deref(), &settings)).await;
    r.map_err(|e| e.to_string())?
}

/// Что у плагина в Связке ключей: какие секреты заполнены и в какие входы вошли. Сами значения окну не уходят
#[derive(TS, Serialize)]
#[ts(export)]
struct PluginSecrets {
    secrets: Vec<String>,  // ключи полей secret, у которых есть значение
    accounts: Vec<String>, // ключи полей oauth, в которые вошли
}

/// Поле настроек плагина этого типа: иначе ключ не принимаем (окно не может писать в Связку ключей что попало)
fn settings_field(id: &str, key: &str, kind: &str) -> Result<(), String> {
    let p = plugins::get(id).ok_or("плагин не установлен")?;
    match p.manifest.settings.iter().any(|f| f.key == key && f.kind == kind) {
        true => Ok(()),
        false => Err(format!("у плагина нет поля {key}")),
    }
}

#[tauri::command]
async fn plugin_secrets(id: String) -> Result<PluginSecrets, String> {
    let p = plugins::get(&id).ok_or("плагин не установлен")?;
    let keys = |kind: &str| p.manifest.settings.iter().filter(|f| f.kind == kind).map(|f| f.key.clone()).collect::<Vec<_>>();
    let secrets = keys("secret").into_iter().filter(|k| secrets::has(&id, k)).collect();
    let accounts = keys("oauth").into_iter().filter(|k| oauth::signed_in(&id, k)).collect();
    Ok(PluginSecrets { secrets, accounts })
}

// Поле secret на карточке плагина: «Сохранить» (value) или «Удалить» (None или пусто). Хранится в Связке ключей
#[tauri::command]
async fn set_plugin_secret(app: State<'_, App>, id: String, key: String, value: Option<String>) -> Result<(), String> {
    settings_field(&id, &key, "secret")?;
    let r = match value.filter(|v| !v.is_empty()) {
        Some(v) => secrets::set(&id, &key, &v),
        None => secrets::delete(&id, &key),
    };
    r.inspect_err(|e| app.hub.log(Level::Error, format!("Плагин {}: {e}", plugins::name(&id))))
}

// «Войти» на карточке плагина: браузер со страницей входа сервиса, ответ - когда человек вошёл (или не вышло).
// Настройки плагина (Client ID) окно сохраняет до этого
#[tauri::command]
async fn plugin_sign_in(app: State<'_, App>, id: String, key: String) -> Result<(), String> {
    settings_field(&id, &key, "oauth")?;
    let p = plugins::get(&id).ok_or("плагин не установлен")?;
    let saved = app.hub.config().plugins.get(&id).map(|c| c.settings.clone()).unwrap_or_default();
    let (pid, k) = (id.clone(), key.clone());
    let r = tauri::async_runtime::spawn_blocking(move || oauth::sign_in(&pid, &p.manifest, &k, &saved, &open_url)).await.map_err(|e| e.to_string())?;
    match &r {
        Ok(()) => app.hub.log(Level::Info, format!("Плагин {}: вход выполнен", plugins::name(&id))),
        Err(e) => {
            diag::warn("oauth", format!("{id}: sign-in «{key}» failed: {e}"));
            app.hub.log(Level::Warn, format!("Плагин {}: не удалось войти — {e}", plugins::name(&id)));
        }
    }
    r
}

#[tauri::command]
async fn plugin_sign_out(app: State<'_, App>, id: String, key: String) -> Result<(), String> {
    settings_field(&id, &key, "oauth")?;
    oauth::sign_out(&id, &key)?;
    app.hub.log(Level::Info, format!("Плагин {}: выход из аккаунта", plugins::name(&id)));
    Ok(())
}

// «Перезапустить» на карточке плагина: снять паузу после падений и запустить его процесс заново
#[tauri::command]
fn restart_plugin(app: State<'_, App>, id: String) {
    diag::info("plugin", format!("{id}: restart from the window"));
    app.hosts.restart(&id);
}

// ================================================ // КАТАЛОГ ПЛАГИНОВ (catalog.rs)
// Сам каталог программа берёт по расписанию; окно - «Проверить» и «Установить»/«Обновить»: скачать файл (с проверкой
// размера и SHA-256), дальше - как из файла (read_plugin → окно установки → install_plugin)

#[tauri::command]
async fn catalog_check(app: State<'_, App>) -> Result<catalog::CatalogState, String> {
    let c = app.catalog.clone();
    tauri::async_runtime::spawn_blocking(move || c.check()).await.map_err(|e| e.to_string())??;
    Ok(app.catalog.state())
}

/// Скачать плагин из каталога: ответ - путь к файлу .deckling для read_plugin и install_plugin
#[tauri::command]
async fn catalog_download(app: State<'_, App>, id: String) -> Result<String, String> {
    let c = app.catalog.clone();
    let r = tauri::async_runtime::spawn_blocking(move || c.download(&id)).await.map_err(|e| e.to_string())?;
    r.map(|p| p.display().to_string()).inspect_err(|e| app.hub.log(Level::Error, e.clone()))
}

// ================================================ // ДВОЙНОЙ ЩЕЛЧОК ПО .deckling
// Файлы ждут здесь, пока окно их не заберёт (opened_files): при запуске двойным щелчком окно ещё не загрузилось,
// а событие opened, посланное раньше, оно бы пропустило. Окно забирает их при старте и по событию
static OPENED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// Открыли файлы программой (двойной щелчок, «Открыть с помощью»): плагины - окну, остальное - мимо
fn open_files(handle: &AppHandle, files: Vec<PathBuf>) {
    let plugins: Vec<String> = files
        .into_iter()
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("deckling")) && p.is_file())
        .map(|p| p.display().to_string())
        .collect();
    if plugins.is_empty() {
        return;
    }
    diag::info("plugin", format!("opened from the system: {}", plugins.join(", ")));
    OPENED.lock().unwrap_or_else(|e| e.into_inner()).extend(plugins);
    show_window(handle);
    let _ = handle.emit("opened", ());
}

/// Файлы .deckling среди аргументов запуска (Windows: двойной щелчок запускает программу с путём)
fn deckling_args(args: &[String]) -> Vec<PathBuf> {
    args.iter().skip(1).filter(|a| a.to_ascii_lowercase().ends_with(".deckling")).map(PathBuf::from).collect()
}

#[tauri::command]
fn opened_files() -> Vec<String> {
    std::mem::take(&mut *OPENED.lock().unwrap_or_else(|e| e.into_inner()))
}

// ================================================ // РЕЖИМ РАЗРАБОТЧИКА ПЛАГИНОВ (dev.rs)
// Плагины из папок разработки без установки. Включить, подключить и отключить папку, «Обновить» (перечитать папку
// и перезапустить код) - из окна; подключить и перечитать - ещё и deckling dev вторым запуском программы (dev_arg).
// После любой перемены окно получает список плагинов (plugins) и режим (dev): перемена могла прийти не от него

/// Папки разработки в памяти - по dev.json (режим выключен - никаких); процессы затронутых плагинов - перезапустить
fn dev_apply(app: &App) {
    let (changed, notes) = plugins::set_dev(&app.dev.active());
    dev_after(app, changed, notes);
}

fn dev_after(app: &App, changed: std::collections::BTreeSet<String>, notes: Vec<String>) {
    for n in notes {
        if n.contains(" is broken") { diag::warn("plugin", n) } else { diag::info("plugin", n) }
    }
    for id in &changed {
        app.hosts.plugin_changed(id);
    }
    app.hub.send(UiEvent::Plugins(plugins::list()));
    app.hub.send(UiEvent::Dev(app.dev.get()));
}

/// Перечитать папку разработки (её собрали): ещё не подключена - подключить
fn dev_reload_folder(app: &App, folder: &std::path::Path) -> Result<(), String> {
    if !app.dev.linked(folder) {
        app.dev.link(folder)?;
        dev_apply(app);
        return Ok(());
    }
    let (changed, note) = plugins::reload_dev(folder);
    match note {
        Some(n) => dev_after(app, changed, vec![n]),
        None => dev_apply(app), // режим выключен или папки ещё нет в памяти
    }
    Ok(())
}

/// id плагина, который читается из папки (для окна: открыть его карточку)
fn dev_plugin_id(folder: &std::path::Path) -> String {
    let f = folder.display().to_string();
    plugins::list().into_iter().find(|p| p.dev.as_deref() == Some(f.as_str())).map_or_else(|| plugins::dev_key(folder), |p| p.id)
}

/// Какой плагин показать окну: на Windows окна может ещё не быть, и событие, посланное сразу, пропало бы
static SHOW_PLUGIN: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

fn show_plugin(app: &App) {
    if let Some(id) = SHOW_PLUGIN.lock().unwrap_or_else(|e| e.into_inner()).take() {
        app.hub.send(UiEvent::ShowPlugin(id));
    }
}

/// Второй запуск программы (deckling dev) или первый с такими аргументами: подключить или перечитать папку
fn dev_arg(handle: &AppHandle, arg: dev::DevArg) {
    let Some(app) = handle.try_state::<App>() else { return }; // программа ещё запускается
    match arg {
        dev::DevArg::Link(folder) => {
            diag::info("plugin", format!("deckling dev links {}", folder.display()));
            match app.dev.link(&folder) {
                Ok(_) => {
                    dev_apply(&app);
                    if !app.dev.get().on {
                        app.hub.log(Level::Warn, format!("Папка плагина {} подключена, но режим разработчика выключен — включи его на вкладке «Плагины»", folder.display()));
                    }
                    show_window(handle);
                    *SHOW_PLUGIN.lock().unwrap_or_else(|e| e.into_inner()) = Some(dev_plugin_id(&folder));
                    #[cfg(windows)]
                    if !window_win::loaded(handle) {
                        return; // окно только создаётся: страница услышит, когда загрузится (window_ready)
                    }
                    show_plugin(&app);
                }
                Err(e) => app.hub.log(Level::Error, format!("Папка плагина не подключилась: {e}")),
            }
        }
        dev::DevArg::Reload(folder) => {
            diag::debug("plugin", format!("deckling dev reloads {}", folder.display()));
            if let Err(e) = dev_reload_folder(&app, &folder) {
                app.hub.log(Level::Error, format!("Папка плагина не перечиталась: {e}"));
            }
        }
    }
}

// Переключатель «Режим разработчика» на вкладке «Плагины»
#[tauri::command]
async fn dev_set(app: State<'_, App>, on: bool) -> Result<(), String> {
    app.dev.set_on(on)?;
    diag::info("plugin", format!("developer mode {}", if on { "on" } else { "off" }));
    dev_apply(&app);
    Ok(())
}

// «Подключить папку…»: путь из системного окна выбора папки
#[tauri::command]
async fn dev_link(app: State<'_, App>, folder: String) -> Result<String, String> {
    let folder = PathBuf::from(folder);
    app.dev.link(&folder)?;
    diag::info("plugin", format!("folder {} linked from the window", folder.display()));
    dev_apply(&app);
    Ok(dev_plugin_id(&folder))
}

// «Отключить папку»: плагин из неё пропадает (установленный с тем же id - снова на месте); кнопки остаются как были
#[tauri::command]
async fn dev_unlink(app: State<'_, App>, folder: String) -> Result<(), String> {
    app.dev.unlink(&folder)?;
    dev_apply(&app);
    Ok(())
}

// «Обновить» на карточке плагина из папки: прочитать папку заново и перезапустить его код
#[tauri::command]
async fn dev_reload(app: State<'_, App>, folder: String) -> Result<(), String> {
    dev_reload_folder(&app, std::path::Path::new(&folder))
}

// Журнал плагина на его карточке (режим разработчика): последние строки из памяти, новые придут событием plugin_log
#[tauri::command]
fn plugin_log(id: String) -> Vec<diag::PluginLogLine> {
    diag::plugin_lines(&id, 300)
}

/// Открыть адрес в браузере (вход OAuth)
fn open_url(url: &str) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    let mut c = std::process::Command::new("open");
    #[cfg(windows)]
    let mut c = {
        // rundll32 берёт адрес одним аргументом: cmd /C start резал бы его по &
        let mut c = std::process::Command::new("rundll32");
        c.arg("url.dll,FileProtocolHandler");
        c
    };
    #[cfg(not(any(target_os = "macos", windows)))]
    let mut c = std::process::Command::new("xdg-open");
    c.arg(url).spawn().map(drop).map_err(|e| format!("браузер не открылся: {e}"))
}

// Кнопка «▶» у звука скриншота
#[tauri::command]
fn play_sound(path: String) -> Result<(), String> {
    sound::play(&path)
}

// Окно присылает настройки целиком после каждой правки
#[tauri::command]
fn save_config(app: State<'_, App>, config: Config) -> Result<(), String> {
    let mut config = config.normalized();
    config.autostart = app.hub.config().autostart; // его меняет только программа, а копия настроек у окна могла устареть
    config::save(&app.config_path, &config).map_err(|e| format!("Не удалось сохранить настройки: {e}"))?;
    app.hub.set_config(config);
    let _ = app.deck.send(DeckMsg::ConfigChanged);
    app.hosts.config_changed(); // экземпляры, настройки и выбранные папки плагинов
    Ok(())
}

// Кнопка «Проверить» в окне. hold - проверка удержания: подержать кнопку полторы секунды и отпустить.
// С голосовым вводом Claude Code - 6 секунд: за полторы Claude не успеет запуститься, и запись не проверить
#[tauri::command]
fn test_actions(app: State<'_, App>, actions: Vec<Action>, what: String, hold: Option<bool>) {
    const TEST_KEY: u8 = 0; // у настоящих кнопок номера 1..6
    let page = app.hosts.page() + 1;
    let job = |actions, hold, trigger| Job { actions, what: what.clone(), hold, at: At { key: TEST_KEY, page, trigger }, reply: Reply::default() };
    if hold != Some(true) {
        let _ = app.jobs.send(job(actions, Hold::No, Trigger::Tap));
        return;
    }
    // голосовой ввод Claude Code - встроенный или плагином (его шаблон с шагом claude, 0.17.0): держать дольше
    let plugin_voice = |plugin: &str, action: &str, settings: &Map<String, Value>| {
        settings.get("voice") != Some(&Value::Bool(false))
            && plugins::get(plugin).is_some_and(|p| p.info.actions.iter().any(|a| a.id == action && a.voice))
    };
    let dictation = actions.iter().any(|a| match a {
        Action::Claude { voice, .. } => *voice,
        Action::Plugin { plugin, action, settings, .. } => plugin_voice(plugin, action, settings),
        _ => false,
    });
    let wait = vec![Action::Delay { ms: if dictation { 6000 } else { 1500 } }];
    let _ = app.jobs.send(job(actions, Hold::Start(TEST_KEY), Trigger::Hold));
    let _ = app.jobs.send(job(wait, Hold::No, Trigger::Hold));
    let _ = app.jobs.send(job(vec![], Hold::End(TEST_KEY), Trigger::Release));
}

// Включённые в системе языки ввода - для действия «Язык ввода». Без async: выполняется на главном потоке,
// а функции языков macOS работают только там
#[tauri::command]
fn list_input_sources() -> Vec<lang::Source> {
    lang::sources()
}

// Выбрали страницу в окне - она же включается на плате
#[tauri::command]
fn set_page(app: State<'_, App>, page: u8) {
    let _ = app.deck.send(DeckMsg::Page((page as u16 + 1).to_string()));
    app.hosts.window_page(page); // без платы текущая страница для плагинов - эта
}

// Окно записывает сочетание: на это время выключить системные сочетания macOS, иначе ⌘⇧5 и т.п. выполнятся,
// а не запишутся. Вернёт false, если выключить не вышло - окно подскажет выбрать из списка
#[tauri::command]
fn capture_hotkeys(app: AppHandle, state: State<'_, App>, on: bool) -> bool {
    let n = state.capture.fetch_add(1, Ordering::SeqCst) + 1;
    let ok = actions::system_hotkeys(!on);
    if on && ok {
        // страховка: окно не сказало «хватит» (закрыли, зависло) - включить обратно самим
        thread::spawn(move || {
            thread::sleep(CAPTURE_MAX);
            if app.state::<App>().capture.load(Ordering::SeqCst) == n {
                let _ = app.run_on_main_thread(|| {
                    actions::system_hotkeys(true);
                });
            }
        });
    }
    ok
}

// Кнопка «Показать» у эффекта нажатия: плата покажет его, как будто нажали кнопку
#[tauri::command]
fn preview_press_fx(app: State<'_, App>) {
    let _ = app.deck.send(DeckMsg::PressFx);
}

// «Залить ленту белым» (баланс белого) / «Показать палитру» (выравнивание цветов): off, white, palette
#[tauri::command]
fn set_fill(app: State<'_, App>, fill: Fill) {
    let _ = app.deck.send(DeckMsg::Fill(fill));
}

// «Прошить плату»: вложенной в программу прошивкой, не закрывая программу. Ответ - когда закончится (секунды),
// ход - в status.flash, ошибка - и в журнале
#[tauri::command]
async fn flash_firmware(app: State<'_, App>) -> Result<(), String> {
    let (tx, rx) = std::sync::mpsc::channel();
    let fail = |e: String| {
        app.hub.log(Level::Error, format!("Не удалось прошить плату: {e}"));
        e
    };
    app.deck.send(DeckMsg::Flash(tx)).map_err(|_| fail("поток платы не работает, перезапусти программу".into()))?;
    let answer = tauri::async_runtime::spawn_blocking(move || rx.recv()).await;
    answer.map_err(|e| fail(e.to_string()))?.map_err(|_| fail("прошивка прервалась".into()))? // ошибку прошивки поток платы уже записал
}

// «Усыпить плату»: сон до нажатия любой кнопки - лента гаснет, Bluetooth и USB выключаются.
// Ответ - команда ушла плате, или почему нет (плата не на связи, прошивка не умеет)
#[tauri::command]
async fn sleep_board(app: State<'_, App>) -> Result<(), String> {
    let (tx, rx) = std::sync::mpsc::channel();
    app.deck.send(DeckMsg::Sleep(tx)).map_err(|_| "поток платы не работает, перезапусти программу".to_string())?;
    let answer = tauri::async_runtime::spawn_blocking(move || rx.recv_timeout(Duration::from_secs(5))).await;
    answer.map_err(|e| e.to_string())?.map_err(|_| "поток платы не ответил".to_string())?
}

// «Сохранить журнал платы»: забрать журнал у платы (boardlog.rs) и записать в файл вместе с техническим журналом
// программы (diag.rs) - в папку журналов (macOS: ~/Library/Logs/local.streamdeck.host). Ответ - путь к файлу.
// Таких файлов хранится BOARD_LOGS последних: старые удаляются
const BOARD_LOGS: usize = 20;
#[tauri::command]
async fn save_board_log(app: State<'_, App>, handle: AppHandle) -> Result<String, String> {
    diag::info("app", "board log requested");
    let fail = |e: String| {
        app.hub.log(Level::Error, format!("Журнал платы не сохранён: {e}"));
        e
    };
    let log = fetch_board_log(&app).await.map_err(fail)?;

    let clock = boardlog::Clock::local();
    let at = now_ms();
    let device = app.hub.status().device;
    let about = format!(
        "App StreamDeck {}; board {}",
        env!("CARGO_PKG_VERSION"),
        device.map_or("-".into(), |d| format!("\"{}\" {}, firmware {}, protocol {}", d.name, d.id, d.fw.as_deref().unwrap_or("?"), d.proto))
    );
    let text = boardlog::render(&log, at, clock, &about, &diag::lines());
    let dir = handle.path().app_log_dir().map_err(|e| fail(format!("нет папки журналов: {e}")))?;
    std::fs::create_dir_all(&dir).map_err(|e| fail(format!("не создать папку {}: {e}", dir.display())))?;
    let name = format!("board-log {}.txt", clock.date_time(at).replace(':', "-"));
    let path = dir.join(name);
    std::fs::write(&path, text).map_err(|e| fail(format!("не записать {}: {e}", path.display())))?;
    diag::prune(&dir, "board-log ", BOARD_LOGS);
    diag::info("app", format!("board log saved: {} entries, {}", log.entries.len(), path.display()));
    let path = path.display().to_string();
    app.hub.log(Level::Info, format!("Журнал платы сохранён ({} записей): {path}", log.entries.len()));
    Ok(path)
}

// Журнал платы в окне (вкладка «Журнал» → «Журнал платы»): забрать у платы и отдать строками, старое сверху.
// Ошибку окно показывает само - в журнал окна она не пишется
#[tauri::command]
async fn read_board_log(app: State<'_, App>) -> Result<String, String> {
    diag::info("app", "board log shown in the window");
    let log = fetch_board_log(&app).await?;
    Ok(boardlog::window_lines(&log, now_ms(), boardlog::Clock::local()))
}

/// Забрать журнал у платы: поток платы просит его кусками (boardlog::Dump), ответ - когда заберётся весь
async fn fetch_board_log(app: &App) -> Result<boardlog::BoardLog, String> {
    let (tx, rx) = std::sync::mpsc::channel();
    app.deck.send(DeckMsg::BoardLog(tx)).map_err(|_| "поток платы не работает, перезапусти программу".to_string())?;
    let answer = tauri::async_runtime::spawn_blocking(move || rx.recv_timeout(Duration::from_secs(30))).await;
    answer.map_err(|e| e.to_string())?.map_err(|_| "плата не отдала журнал".to_string())?
}

// «Сохранить» на вкладке «Журнал программы»: окно присылает свой журнал текстом (как показывает: по-русски, старое
// сверху), программа кладёт его файлом в папку журналов. Таких файлов хранится PROGRAM_LOGS последних
const PROGRAM_LOGS: usize = 20;
#[tauri::command]
fn save_program_log(app: State<'_, App>, text: String) -> Result<String, String> {
    let fail = |e: String| {
        app.hub.log(Level::Error, format!("Журнал программы не сохранён: {e}"));
        e
    };
    let clock = boardlog::Clock::local();
    let at = now_ms();
    let dir = &app.log_dir;
    std::fs::create_dir_all(dir).map_err(|e| fail(format!("не создать папку {}: {e}", dir.display())))?;
    let path = dir.join(format!("program-log {}.txt", clock.date_time(at).replace(':', "-")));
    let head = format!("StreamDeck {}: журнал программы, сохранён {}\n\n", env!("CARGO_PKG_VERSION"), clock.date_time(at));
    std::fs::write(&path, head + &text).map_err(|e| fail(format!("не записать {}: {e}", path.display())))?;
    diag::prune(dir, "program-log ", PROGRAM_LOGS);
    diag::info("app", format!("program log saved: {}", path.display()));
    let path = path.display().to_string();
    app.hub.log(Level::Info, format!("Журнал программы сохранён: {path}"));
    Ok(path)
}

/// Сейчас, мс с 1970
fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

// Окно спрашивает, когда возвращается в фокус: вдруг разрешение на клавиши только что выдали
#[tauri::command]
fn check_keyboard(app: State<'_, App>) -> bool {
    let ok = actions::keyboard_allowed();
    app.hub.update_status(|s| s.keyboard = ok);
    ok
}

#[tauri::command]
fn open_keyboard_settings() {
    actions::open_keyboard_settings();
}

// async - не на главном потоке: перебор портов через IOKit занимает время, а окно зовёт его при каждом открытии
// вкладки «Настройки» - главный поток в это время не пропускал бы к окну щелчки и прокрутку
#[tauri::command]
async fn list_ports() -> Vec<PortInfo> {
    deck::list_ports()
}

// Команды Raycast для окна: установленные расширения (их package.json) со значками. async: файлы и уменьшение значков

#[tauri::command]
fn get_autostart(app: AppHandle) -> bool {
    app.autolaunch().is_enabled().unwrap_or(false)
}

#[tauri::command]
fn set_autostart(app: AppHandle, on: bool) -> Result<(), String> {
    let a = app.autolaunch();
    if on { a.enable() } else { a.disable() }.map_err(|e| format!("Не удалось изменить автозапуск: {e}"))?;
    #[cfg(windows)]
    autostart_win::remember(&app, on);
    Ok(())
}


// ================================================ // APP NAP
// macOS «усыпляет» фоновую программу (App Nap), когда окно закрыто: её таймеры срабатывают с опозданием на секунды.
// Тогда пинг уходит позже, чем через 3 с, плата считает программу отключённой, и лента вспыхивает волной ожидания.
// Программа объявляет, что работает для человека, - App Nap её не трогает (уснуть сам Mac при этом может)
#[cfg(target_os = "macos")]
fn no_app_nap() {
    use std::ffi::{c_char, c_void};
    type Id = *mut c_void;
    #[link(name = "objc")]
    extern "C" {
        fn objc_getClass(name: *const c_char) -> Id;
        fn sel_registerName(name: *const c_char) -> Id;
        fn objc_msgSend();
    }
    #[link(name = "Foundation", kind = "framework")]
    extern "C" {}
    const USER_INITIATED_ALLOWING_IDLE_SYSTEM_SLEEP: u64 = 0x00FF_FFFF & !(1 << 20); // NSActivity...
    unsafe {
        let send = objc_msgSend as unsafe extern "C" fn();
        let msg: unsafe extern "C" fn(Id, Id) -> Id = std::mem::transmute(send);
        let msg_str: unsafe extern "C" fn(Id, Id, *const c_char) -> Id = std::mem::transmute(send);
        let begin: unsafe extern "C" fn(Id, Id, u64, Id) -> Id = std::mem::transmute(send);
        let info = msg(objc_getClass(c"NSProcessInfo".as_ptr()), sel_registerName(c"processInfo".as_ptr()));
        let reason = msg_str(objc_getClass(c"NSString".as_ptr()), sel_registerName(c"stringWithUTF8String:".as_ptr()), c"StreamDeck: связь с платой".as_ptr());
        if info.is_null() || reason.is_null() {
            return;
        }
        let activity = begin(info, sel_registerName(c"beginActivityWithOptions:reason:".as_ptr()), USER_INITIATED_ALLOWING_IDLE_SYSTEM_SLEEP, reason);
        if !activity.is_null() {
            msg(activity, sel_registerName(c"retain".as_ptr())); // действует, пока объект жив: держим до выхода
        }
    }
}


// ================================================ // ОКНО И ТРЕЙ
fn show_window(app: &AppHandle) {
    #[cfg(windows)]
    window_win::open(app);
    #[cfg(not(windows))]
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
    // окно открыто - действия плагинов на его странице видны, даже без платы
    if let Some(a) = app.try_state::<App>() {
        a.hosts.window(true);
    }
}

fn tray(app: &tauri::App) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Открыть StreamDeck", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Выход", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &quit])?;
    let mut tray = TrayIconBuilder::with_id("main").tooltip("StreamDeck").menu(&menu).on_menu_event(|app, e| {
        match e.id().as_ref() {
            "open" => show_window(app),
            "quit" => app.exit(0),
            _ => {}
        }
    });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    #[cfg(windows)]
    {
        tray = tray.on_tray_icon_event(|tray, event| {
            // не только Enter: мышь проскочила по значку быстро - следующее наведение придёт уже как Move
            if !matches!(event, tauri::tray::TrayIconEvent::Leave { .. }) {
                window_win::warm(tray.app_handle());
            }
        });
    }
    tray.build(app)?;
    Ok(())
}


fn main() {
    // процесс плагина (host/): до Tauri, иначе single-instance принял бы его за второй запуск программы и показал окно
    let args: Vec<std::ffi::OsString> = std::env::args_os().collect();
    if args.get(1).is_some_and(|a| a == "--plugin-host") {
        let dir = args.get(2).map(PathBuf::from).unwrap_or_default();
        std::process::exit(host::main(&dir));
    }
    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut context = tauri::generate_context!();
    // Windows: окно создаётся, когда его открывают (window_win.rs), а не при запуске
    #[cfg(windows)]
    context.config_mut().app.windows.iter_mut().for_each(|w| w.create = false);
    tauri::Builder::default()
        // второй запуск (например, ещё раз из Launchpad) не дерётся за порт, а показывает окно первого
        // deckling dev запускает программу ещё раз с папкой разработки: её - первой копии, окно не показывать
        // Windows: двойной щелчок по .deckling при запущенной программе - второй запуск с путём к файлу
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| match dev::parse_args(&args) {
            Some(arg) => dev_arg(app, arg),
            None if !deckling_args(&args).is_empty() => open_files(app, deckling_args(&args)),
            None => show_window(app),
        }))
        // при входе в систему запускается с --hidden: сразу в трей, без окна
        .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, Some(vec!["--hidden"])))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .setup(|app| {
            // технический журнал - первым: в нём всё, что дальше (diag.rs)
            let log_dir = app.path().app_log_dir()?;
            diag::init(&log_dir);
            let config_path = app.path().app_config_dir()?.join("config.json");
            diag::info("app", format!("StreamDeck {} started (pid {}), config {}", env!("CARGO_PKG_VERSION"), std::process::id(), config_path.display()));
            let (mut config, note) = config::load(&config_path);
            #[cfg(windows)]
            let config_ok = note.is_none();
            // плагины - до потока действий: он берёт их шаблоны (папка plugins рядом с config.json)
            for n in plugins::init(config_path.with_file_name("plugins")) {
                if n.contains(" is broken") { diag::warn("plugin", n) } else { diag::info("plugin", n) }
            }
            // и плагины из папок разработки, если режим разработчика включён (dev.rs)
            let dev = Arc::new(dev::Dev::load(config_path.with_file_name("dev.json")));
            for n in plugins::set_dev(&dev.active()).1 {
                if n.contains(" is broken") { diag::warn("plugin", n) } else { diag::info("plugin", n) }
            }
            // Claude Code и Raycast - вшитые плагины (0.17.0): поставить или обновить, кнопки со встроенными - перенести
            for (warn, n) in shipped::install(&config_path.with_file_name("shipped.json"), &config) {
                if warn { diag::warn("plugin", n) } else { diag::info("plugin", n) }
            }
            let moved = shipped::migrate(&mut config);
            if moved > 0 {
                diag::info("plugin", format!("{moved} built-in Claude Code / Raycast actions moved to their plugins"));
            }
            let split = config.split_shots();
            if split > 0 {
                diag::info("app", format!("{split} button(s): monitor screenshot moved from press to tap, the hold takes an area"));
            }
            if moved + split > 0 {
                if let Err(e) = config::save(&config_path, &config) {
                    diag::warn("plugin", format!("config with moved actions not saved: {e}"));
                }
            }

            let handle = app.handle().clone();
            let ui: Ui = Arc::new(move |ev| {
                let _ = match ev {
                    UiEvent::Status(s) => handle.emit("status", s),
                    UiEvent::Key(k) => handle.emit("key", k),
                    UiEvent::Log(l) => handle.emit("log", l),
                    UiEvent::PluginState(n) => handle.emit("plugin_state", n),
                    UiEvent::PluginRuntime(r) => handle.emit("plugin_runtime", r),
                    UiEvent::Plugins(list) => handle.emit("plugins", list),
                    UiEvent::Dev(m) => handle.emit("dev", m),
                    UiEvent::PluginLog(l) => handle.emit("plugin_log", l),
                    UiEvent::ShowPlugin(id) => handle.emit("show_plugin", id),
                    UiEvent::Catalog(c) => handle.emit("catalog", c),
                    UiEvent::Music(c) => handle.emit("music", c),
                };
            });
            let hub = Hub::new(config, ui);
            // журнал плагинов - окну, пока включён режим разработчика (карточка плагина показывает его журнал)
            let (tap_hub, tap_dev) = (hub.clone(), dev.clone());
            diag::set_tap(move |l| {
                if tap_dev.is_on() {
                    if let Some(p) = l.for_plugin() {
                        tap_hub.send(UiEvent::PluginLog(p));
                    }
                }
            });
            hub.log(Level::Info, format!("StreamDeck {} запущен. Настройки: {}", env!("CARGO_PKG_VERSION"), config_path.display()));
            if let Some(note) = note {
                hub.log(Level::Warn, note);
            }
            if moved > 0 {
                hub.log(Level::Info, format!("Claude Code и Raycast теперь плагины: действия на кнопках ({moved}) перенесены в них с теми же настройками"));
            }
            // каталог плагинов: прошлый - сразу окну, свежий - через минуту и дальше раз в сутки
            let cat_hub = hub.clone();
            let catalog = catalog::Catalog::new(
                catalog::Source::configured(),
                config_path.with_file_name("catalog.json"),
                Box::new(move |c| cat_hub.send(UiEvent::Catalog(c))),
            );
            catalog.spawn();
            let keyboard = actions::keyboard_allowed(); // без системного запроса: он будет при первом нажатии
            hub.update_status(|s| s.keyboard = keyboard);
            if !keyboard {
                hub.log(Level::Warn, "Нет разрешения нажимать клавиши (Универсальный доступ): сочетания, текст и медиаклавиши не сработают");
            }

            #[cfg(target_os = "macos")]
            no_app_nap();

            let main_handle = app.handle().clone();
            let main: MainThread = Arc::new(move |f| main_handle.run_on_main_thread(f).is_ok());
            // скриншоты по умолчанию - в «Изображения/Screenshots», туда же кладёт и Win+PrintScreen
            let shot_folder = app.path().picture_dir().unwrap_or_else(|_| config_path.with_file_name("")).join("Screenshots");
            let clip_handle = app.handle().clone();
            let shots = shot::Env {
                default_folder: shot_folder.clone(),
                clipboard: Arc::new(move |f: shot::Frame| {
                    clip_handle.clipboard().write_image(&tauri::image::Image::new_owned(f.rgba, f.width, f.height)).map_err(|e| e.to_string())
                }),
            };
            let (deck_tx, deck_rx) = deck::channel();
            // процессы плагинов: их данные - в plugin-data рядом с config.json
            let hosts = Hosts::new(
                hub.clone(),
                deck_tx.clone(),
                config_path.with_file_name("plugin-data"),
                Arc::new(plugin_host::spawn_process),
                Arc::new(plugins::get),
            );
            let jobs = actions::spawn(hub.clone(), deck_tx.clone(), main, shots, hosts.clone());
            hosts.set_jobs(jobs.clone());
            let view = hosts.clone();
            deck::spawn(hub.clone(), jobs.clone(), deck_tx.clone(), deck_rx, Box::new(move |page| view.board(page)));
            music::spawn(hub.clone(), deck_tx.clone());
            app.manage(App { hub, deck: deck_tx, jobs, hosts, dev, catalog, config_path, shot_folder, log_dir, capture: AtomicU64::new(0) });

            #[cfg(windows)]
            if config_ok {
                autostart_win::restore(app.handle()); // до окна: оно покажет уже возвращённый
            }

            tray(app)?;
            #[cfg(target_os = "macos")]
            glass_setup(app.handle());
            if !std::env::args().any(|a| a == "--hidden") {
                show_window(app.handle());
            }
            // запущена deckling dev (не была запущена - он открыл её с папкой)
            if let Some(arg) = dev::parse_args(&std::env::args().collect::<Vec<_>>()) {
                dev_arg(app.handle(), arg);
            }
            // Windows: запущена двойным щелчком по .deckling
            open_files(app.handle(), deckling_args(&std::env::args().collect::<Vec<_>>()));
            Ok(())
        })
        .on_window_event(|window, event| {
            #[cfg(windows)]
            match event {
                WindowEvent::ScaleFactorChanged { .. } => glass_win::rescale(),
                WindowEvent::Destroyed => window_win::destroyed(window.app_handle()),
                _ => {}
            }
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close(); // окно прячется, а программа продолжает слушать плату
                #[cfg(windows)]
                window_win::closing(window); // а потом и уничтожается
                #[cfg(not(windows))]
                let _ = window.hide();
                window.app_handle().state::<App>().hosts.window(false);
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_state,
            save_config,
            set_blur,
            window_ready,
            close_window,
            open_transparency_settings,
            test_actions,
            set_page,
            set_fill,
            preview_press_fx,
            flash_firmware,
            sleep_board,
            save_board_log,
            read_board_log,
            save_program_log,
            capture_hotkeys,
            check_keyboard,
            open_keyboard_settings,
            list_ports,
            list_input_sources,
            get_autostart,
            set_autostart,
            list_monitors,
            pick_folder,
            pick_sound,
            pick_file,
            play_sound,
            list_plugins,
            read_plugin,
            install_plugin,
            remove_plugin,
            plugin_list,
            plugin_secrets,
            set_plugin_secret,
            plugin_sign_in,
            plugin_sign_out,
            restart_plugin,
            dev_set,
            dev_link,
            dev_unlink,
            dev_reload,
            plugin_log,
            catalog_check,
            catalog_download,
            opened_files
        ])
        .build(context)
        .expect("не удалось запустить программу")
        .run(|app, event| {
            // macOS: щелчок по иконке в Dock, когда окно спрятано
            #[cfg(target_os = "macos")]
            match event {
                tauri::RunEvent::Reopen { .. } => show_window(app),
                // двойной щелчок по .deckling и «Открыть с помощью»: и когда программа запущена, и когда этим её запустили
                tauri::RunEvent::Opened { urls } => open_files(app, urls.iter().filter_map(|u| u.to_file_path().ok()).collect()),
                _ => {}
            }
            // Windows: окна нет, а программа работает дальше. С кодом (code) приходит «Выход» из трея - его не держим
            #[cfg(windows)]
            if let tauri::RunEvent::ExitRequested { api, code: None, .. } = &event {
                api.prevent_exit();
            }
            #[cfg(not(target_os = "macos"))]
            let _ = (app, event);
        });
}
