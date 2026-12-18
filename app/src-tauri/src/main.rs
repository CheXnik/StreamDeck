// ================================================ // ПРОГРАММА STREAMDECK
// Окно настроек (src/, Preact) и работа в фоне: связь с платой (deck.rs) и выполнение биндов (actions.rs).
// Закрыл окно - программа работает дальше, иконка в трее. Выход - через меню этой иконки.
//
// Окно говорит с программой командами (get_state, save_config, ...), а программа сообщает окну
// события: status (связь с платой), key (нажатия - подсветить кнопку), log (журнал).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")] // без чёрного окна консоли на Windows

mod actions;
mod boardlog;
mod claude;
mod config;
mod deck;
mod diag;
mod flash;
mod hotkey;
mod lang;
mod plugins;
mod protocol;
mod raycast;
mod session;
mod shot;
mod sound;
mod state;

use actions::{Hold, Job, MainThread};
use config::{Action, Config};
use deck::{DeckMsg, PortInfo};
use session::Fill;
use serde::Serialize;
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
    glass: &'static str,              // "native" - окно прозрачное, шапка и панели стеклом; "" - сплошные
    titlebar: &'static str,           // "overlay" - кнопки окна macOS лежат поверх страницы; "" - обычная шапка системы
    plugins: Vec<plugins::PluginInfo>, // установленные плагины (plugins.rs)
}

fn main_window(app: &AppHandle) -> Option<&tauri::utils::config::WindowConfig> {
    app.config().app.windows.iter().find(|w| w.label == "main")
}

// Прозрачно ли окно: в tauri.conf.json у него transparent - тогда сквозь шапку и панели видно, что за окном (обои,
// другие окна), размытое: силу размытия ставит окно командой set_blur. Берётся из настроек окна, чтобы окно и страница
// не разошлись. Только macOS: на Windows прозрачное окно не проверено - там панели сплошные
fn glass(app: &AppHandle) -> &'static str {
    let on = main_window(app).is_some_and(|w| w.transparent);
    if cfg!(target_os = "macos") && on { "native" } else { "" }
}

// Кнопки окна macOS поверх страницы (titleBarStyle: Overlay): тогда окно кладёт боковую панель во всю высоту, а кнопки
// окна - на неё, как в программах Apple. На Windows стиль шапки ни на что не влияет - там шапка системы, как была
fn titlebar(app: &AppHandle) -> &'static str {
    let on = main_window(app).is_some_and(|w| w.decorations && w.title_bar_style == tauri::TitleBarStyle::Overlay);
    if cfg!(target_os = "macos") && on { "overlay" } else { "" }
}

// Сила размытия того, что за прозрачным окном, px (ползунок «Размытие»: «Плата» → «Оформление»). Штатные windowEffects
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
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (window, radius);
        Err("Размытие окна есть только на macOS".into())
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
    }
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
            let what = match old {
                Some(v) => format!("обновлён с {v} до {}", p.version),
                None => format!("{} установлен", p.version),
            };
            app.hub.log(Level::Info, format!("Плагин {} {what}", p.name));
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
    diag::info("plugin", format!("{id} removed"));
    app.hub.log(Level::Info, format!("Плагин {name} удалён. Кнопки с его действиями остались: они заработают, если поставить его снова"));
    Ok(())
}

// Кнопка «▶» у звука скриншота
#[tauri::command]
fn play_sound(path: String) -> Result<(), String> {
    sound::play(&path)
}

// Окно присылает настройки целиком после каждой правки
#[tauri::command]
fn save_config(app: State<'_, App>, config: Config) -> Result<(), String> {
    let config = config.normalized();
    config::save(&app.config_path, &config).map_err(|e| format!("Не удалось сохранить настройки: {e}"))?;
    app.hub.set_config(config);
    let _ = app.deck.send(DeckMsg::ConfigChanged);
    Ok(())
}

// Кнопка «Проверить» в окне. hold - проверка удержания: подержать кнопку полторы секунды и отпустить.
// С голосовым вводом Claude Code - 6 секунд: за полторы Claude не успеет запуститься, и запись не проверить
#[tauri::command]
fn test_actions(app: State<'_, App>, actions: Vec<Action>, what: String, hold: Option<bool>) {
    if hold != Some(true) {
        let _ = app.jobs.send(Job { actions, what, hold: Hold::No });
        return;
    }
    const TEST_KEY: u8 = 0; // у настоящих кнопок номера 1..6
    let dictation = actions.iter().any(|a| matches!(a, Action::Claude { voice: true, .. }));
    let wait = vec![Action::Delay { ms: if dictation { 6000 } else { 1500 } }];
    let _ = app.jobs.send(Job { actions, what: what.clone(), hold: Hold::Start(TEST_KEY) });
    let _ = app.jobs.send(Job { actions: wait, what: what.clone(), hold: Hold::No });
    let _ = app.jobs.send(Job { actions: vec![], what, hold: Hold::End(TEST_KEY) });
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
// вкладки «Плата» - главный поток в это время не пропускал бы к окну щелчки и прокрутку
#[tauri::command]
async fn list_ports() -> Vec<PortInfo> {
    deck::list_ports()
}

// Команды Raycast для окна: установленные расширения (их package.json) со значками. async: файлы и уменьшение значков
#[tauri::command]
async fn list_raycast() -> raycast::Catalog {
    raycast::catalog()
}

#[tauri::command]
fn get_autostart(app: AppHandle) -> bool {
    app.autolaunch().is_enabled().unwrap_or(false)
}

#[tauri::command]
fn set_autostart(app: AppHandle, on: bool) -> Result<(), String> {
    let a = app.autolaunch();
    if on { a.enable() } else { a.disable() }.map_err(|e| format!("Не удалось изменить автозапуск: {e}"))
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
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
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
    tray.build(app)?;
    Ok(())
}


fn main() {
    tauri::Builder::default()
        // второй запуск (например, ещё раз из Launchpad) не дерётся за порт, а показывает окно первого
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| show_window(app)))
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
            let (config, note) = config::load(&config_path);
            // плагины - до потока действий: он берёт их шаблоны (папка plugins рядом с config.json)
            for n in plugins::init(config_path.with_file_name("plugins")) {
                if n.contains(" is broken") { diag::warn("plugin", n) } else { diag::info("plugin", n) }
            }

            let handle = app.handle().clone();
            let ui: Ui = Arc::new(move |ev| {
                let _ = match ev {
                    UiEvent::Status(s) => handle.emit("status", s),
                    UiEvent::Key(k) => handle.emit("key", k),
                    UiEvent::Log(l) => handle.emit("log", l),
                };
            });
            let hub = Hub::new(config, ui);
            hub.log(Level::Info, format!("StreamDeck {} запущен. Настройки: {}", env!("CARGO_PKG_VERSION"), config_path.display()));
            if let Some(note) = note {
                hub.log(Level::Warn, note);
            }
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
            let jobs = actions::spawn(hub.clone(), deck_tx.clone(), main, shots);
            deck::spawn(hub.clone(), jobs.clone(), deck_tx.clone(), deck_rx);
            app.manage(App { hub, deck: deck_tx, jobs, config_path, shot_folder, log_dir, capture: AtomicU64::new(0) });

            tray(app)?;
            #[cfg(target_os = "macos")]
            glass_setup(app.handle());
            if !std::env::args().any(|a| a == "--hidden") {
                show_window(app.handle());
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close(); // окно прячется, а программа продолжает слушать плату
                let _ = window.hide();
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_state,
            save_config,
            set_blur,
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
            list_raycast,
            pick_folder,
            pick_sound,
            pick_file,
            play_sound,
            list_plugins,
            read_plugin,
            install_plugin,
            remove_plugin
        ])
        .build(tauri::generate_context!())
        .expect("не удалось запустить программу")
        .run(|app, event| {
            // macOS: щелчок по иконке в Dock, когда окно спрятано
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = event {
                show_window(app);
            }
            #[cfg(not(target_os = "macos"))]
            let _ = (app, event);
        });
}
