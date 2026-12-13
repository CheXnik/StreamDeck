// ================================================ // ДЕЙСТВИЯ
// Выполняются по очереди в своём потоке: пауза в макросе или зависшая программа не задерживают
// связь с платой (пинг) и окно. Команды и ссылки запускаются и не ждутся - ждёт их отдельный поток,
// только чтобы сказать в журнал, если команда завершилась с ошибкой.
//
// Удержание действует, пока кнопку держат: сочетания клавиш зажаты, светодиоды горят. Отпустили кнопку -
// клавиши отпускаются, светодиоды гаснут (лента возвращается как была). Остальное (текст, ссылки, команды,
// медиа, язык) выполняется один раз, когда началось удержание.
use crate::config::{color, Action, KeyMode, LedMode, Media, ShotTo};
use crate::deck::DeckMsg;
use crate::hotkey::{self, Combo, KeyName, Mod};
use crate::lang;
use crate::session::Look;
use crate::state::{Hub, Level};
use crate::{shot, sound};
use enigo::{Direction, Enigo, Key, Keyboard, NewConError, Settings};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Sender};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

const MAX_DELAY_MS: u32 = 10_000; // пауза в макросе - не дольше

#[derive(Debug, Clone, PartialEq)]
pub struct Job {
    pub actions: Vec<Action>,
    pub what: String, // откуда (для журнала): "Кнопка 2 · Медиа: нажатие"
    pub hold: Hold,
}

/// Удержание кнопки k (1..6; 0 - «Проверить» в окне)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Hold {
    #[default]
    No,        // обычные действия: выполнить, и всё
    Start(u8), // удержание началось: сочетания зажать, светодиоды зажечь - до End с той же кнопкой
    End(u8),   // кнопку отпустили: отпустить и погасить то, что включило удержание
}

/// Выполнить на главном потоке программы. Некоторые функции macOS работают только там (язык ввода).
/// false - программа закрывается
pub type MainThread = Arc<dyn Fn(Box<dyn FnOnce() + Send>) -> bool + Send + Sync>;

pub fn spawn(hub: Hub, deck: Sender<DeckMsg>, main: MainThread, shots: shot::Env) -> Sender<Job> {
    let (tx, rx) = mpsc::channel::<Job>();
    thread::Builder::new()
        .name("actions".into())
        .spawn(move || {
            let mut r = Runner { keyboard: KeyboardSlot::default(), hub, deck, main, shots, held: vec![] };
            for job in rx {
                let hold = match job.hold {
                    Hold::End(k) => {
                        r.end_hold(k);
                        continue;
                    }
                    Hold::Start(k) => Some(k),
                    Hold::No => None,
                };
                for a in &job.actions {
                    if let Err(e) = r.run(a, hold) {
                        r.hub.log(Level::Error, format!("{} — {}: {e}", job.what, a.describe()));
                        break; // макрос дальше не выполняем: следующие шаги могли зависеть от этого
                    }
                }
            }
        })
        .expect("не удалось запустить поток действий");
    tx
}

struct Runner {
    keyboard: KeyboardSlot,
    hub: Hub,
    deck: Sender<DeckMsg>,
    main: MainThread,
    shots: shot::Env,
    held: Vec<(u8, Combo)>, // сочетания, зажатые удержанием: кнопка и сочетание
}

impl Runner {
    /// hold: Some(кнопка) - действие из удержания этой кнопки
    fn run(&mut self, a: &Action, hold: Option<u8>) -> Result<(), String> {
        match a {
            Action::Hotkey { keys, mode } => {
                let combo = hotkey::parse(&straight_quotes(keys))?;
                let e = self.keyboard.get(&self.hub)?;
                match (hold, mode) {
                    // удержание: зажать, отпустит end_hold
                    (Some(k), KeyMode::Tap | KeyMode::Down) => {
                        press(e, &combo, KeyMode::Down)?;
                        self.held.push((k, combo));
                        Ok(())
                    }
                    _ => press(e, &combo, *mode),
                }
            }
            Action::Text { text } => self.keyboard.get(&self.hub)?.text(text).map_err(|e| format!("не удалось напечатать: {e}")),
            Action::Media { key } => {
                self.keyboard.get(&self.hub)?.key(media_key(*key), Direction::Click).map_err(|e| format!("не удалось нажать: {e}"))
            }
            Action::Open { target } => {
                let target = straight_quotes(target);
                if target.trim().is_empty() {
                    return Err("не задано, что открыть".into());
                }
                open(target.trim(), &self.hub, a.describe())
            }
            Action::Run { command } => {
                let command = straight_quotes(command);
                if command.trim().is_empty() {
                    return Err("команда не задана".into());
                }
                start(shell(&command), &self.hub, a.describe())
            }
            Action::Page { to } => {
                let _ = self.deck.send(DeckMsg::Page(to.clone()));
                Ok(())
            }
            Action::Led { led, mode, color: c1, color2, pattern, ms } => {
                let look = Look { c1: color(c1), c2: color(color2), pat: *pattern as u8, ms: (*ms).clamp(50, 10_000) };
                let msg = match hold {
                    // удержание: горит, пока держат кнопку («Погасить» - тёмный, пока держат)
                    Some(key) => DeckMsg::HoldLed { key, led: *led, look: if *mode == LedMode::Off { Look::solid(0) } else { look } },
                    None => DeckMsg::Led { led: *led, look, mode: *mode },
                };
                let _ = self.deck.send(msg);
                Ok(())
            }
            Action::LedsAuto => {
                let _ = self.deck.send(DeckMsg::ClearIndicators);
                Ok(())
            }
            Action::Lang { to } => {
                let name = self.on_main({
                    let to = to.trim().to_string();
                    move || lang::select(&to)
                })??;
                self.hub.log(Level::Info, format!("Язык ввода: {name}"));
                Ok(())
            }
            Action::Delay { ms } => {
                thread::sleep(Duration::from_millis((*ms).min(MAX_DELAY_MS) as u64));
                Ok(())
            }
            Action::Screenshot { monitor, to } => self.screenshot(monitor, *to),
        }
    }

    /// Снять монитор здесь (это быстро), щёлкнуть звуком, а PNG и буфер обмена - в своём потоке
    fn screenshot(&self, monitor: &str, to: ShotTo) -> Result<(), String> {
        let at = shot::now();
        let (m, frame) = shot::capture(monitor)?;
        let cfg = self.hub.config().screenshots.clone();
        if !cfg.sound.trim().is_empty() {
            if let Err(e) = sound::play(&expand_home(cfg.sound.trim())) {
                self.hub.log(Level::Warn, format!("Звук скриншота: {e}"));
            }
        }
        let dir = match cfg.folder.trim() {
            "" => self.shots.default_folder.clone(),
            f => PathBuf::from(expand_home(f)),
        };
        let (hub, env) = (self.hub.clone(), self.shots.clone());
        thread::spawn(move || match shot::deliver(&m, frame, to, &cfg, &dir, &env, at) {
            Ok(done) => hub.log(Level::Info, format!("Скриншот: {} → {done}", m.title())),
            Err(e) => hub.log(Level::Error, format!("Скриншот: {} — {e}", m.title())),
        });
        Ok(())
    }

    /// Кнопку k отпустили: отпустить её сочетания (в обратном порядке) и погасить её светодиоды
    fn end_hold(&mut self, k: u8) {
        let (mine, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut self.held).into_iter().partition(|(key, _)| *key == k);
        self.held = rest;
        if !mine.is_empty() {
            let released = self.keyboard.get(&self.hub).and_then(|e| mine.iter().rev().try_for_each(|(_, c)| press(e, c, KeyMode::Up)));
            if let Err(e) = released {
                self.hub.log(Level::Error, format!("Кнопка {k}: не удалось отпустить клавиши удержания: {e}"));
            }
        }
        let _ = self.deck.send(DeckMsg::HoldEnd(k));
    }

    fn on_main<T: Send + 'static>(&self, f: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
        let (tx, rx) = mpsc::channel();
        if !(self.main)(Box::new(move || {
            let _ = tx.send(f());
        })) {
            return Err("программа закрывается".into());
        }
        rx.recv_timeout(Duration::from_secs(3)).map_err(|_| "macOS не ответила".to_string())
    }
}

/// macOS сама меняет "кавычки" на «типографские» при вводе. Оболочке нужны прямые: `say “привет"` - ошибка
pub fn straight_quotes(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '“' | '”' | '„' | '«' | '»' => '"',
            '‘' | '’' | '‚' => '\'',
            c => c,
        })
        .collect()
}


// ================================================ // КЛАВИАТУРА
// Разрешение macOS «Универсальный доступ». Системный запрос показывается не чаще раза за запуск:
// раньше он всплывал на каждое нажатие. Дали разрешение - следующее нажатие уже сработает, без перезапуска
#[derive(Default)]
struct KeyboardSlot {
    enigo: Option<Enigo>,
    asked: bool, // системный запрос уже показывали
}

impl KeyboardSlot {
    fn get(&mut self, hub: &Hub) -> Result<&mut Enigo, String> {
        if self.enigo.is_none() {
            let settings = Settings { open_prompt_to_get_permissions: !self.asked, ..Default::default() };
            self.asked = true;
            match Enigo::new(&settings) {
                Ok(e) => self.enigo = Some(e),
                Err(NewConError::NoPermission) => {
                    hub.update_status(|s| s.keyboard = false);
                    return Err(NO_PERMISSION.into());
                }
                Err(e) => return Err(format!("нет доступа к клавиатуре: {e}")),
            }
            hub.update_status(|s| s.keyboard = true);
        }
        Ok(self.enigo.as_mut().expect("только что создан"))
    }
}

const NO_PERMISSION: &str = "нет разрешения нажимать клавиши. Системные настройки → Конфиденциальность и безопасность → \
    Универсальный доступ: включи StreamDeck (при запуске из терминала - сам терминал)";

/// Есть ли разрешение нажимать клавиши - без системного запроса
#[cfg(target_os = "macos")]
pub fn keyboard_allowed() -> bool {
    #[link(name = "ApplicationServices", kind = "framework")]
    extern "C" {
        fn AXIsProcessTrusted() -> u8; // Boolean
    }
    unsafe { AXIsProcessTrusted() != 0 }
}

#[cfg(not(target_os = "macos"))]
pub fn keyboard_allowed() -> bool {
    true
}

/// Системные сочетания macOS (⌘⇧5, ⌘⇧4, ⌘Space...) WindowServer выполняет сам, и окно их просто не видит.
/// Пока в окне записывают сочетание, они выключены - так делают все программы, которые записывают сочетания.
/// Функция закрытая: ищем её во время работы, а не связываемся жёстко - не найдётся, программа всё равно запустится.
/// Действует только пока программа на переднем плане и пока она жива. Вернёт false, если выключить не вышло
#[cfg(target_os = "macos")]
pub fn system_hotkeys(enabled: bool) -> bool {
    use std::ffi::{c_char, c_void};
    extern "C" {
        fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    }
    const RTLD_DEFAULT: *mut c_void = -2isize as *mut c_void;
    const ENABLE: i32 = 0; // kCGSGlobalHotKeyEnable
    const DISABLE: i32 = 1; // kCGSGlobalHotKeyDisable
    unsafe {
        let conn = dlsym(RTLD_DEFAULT, c"CGSMainConnectionID".as_ptr());
        let set = dlsym(RTLD_DEFAULT, c"CGSSetGlobalHotKeyOperatingMode".as_ptr());
        if conn.is_null() || set.is_null() {
            return false;
        }
        let conn: unsafe extern "C" fn() -> i32 = std::mem::transmute(conn);
        let set: unsafe extern "C" fn(i32, i32) -> i32 = std::mem::transmute(set);
        set(conn(), if enabled { ENABLE } else { DISABLE }) == 0
    }
}

#[cfg(not(target_os = "macos"))]
pub fn system_hotkeys(_enabled: bool) -> bool {
    false
}

/// Открыть в Системных настройках список «Универсальный доступ»
pub fn open_keyboard_settings() {
    #[cfg(target_os = "macos")]
    let _ = Command::new("open").arg("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility").spawn();
}

/// Сколько держится клавиша в режиме «Нажать». Мгновенное нажатие-отпускание (одной пачкой) замечают не все:
/// Windows Terminal проверяет Alt/Ctrl, когда уже обрабатывает букву, - а их к тому времени отпустили, и Alt+K
/// доходил до Claude Code просто буквой. OBS опрашивает клавиши раз в 25 мс. Человек держит клавишу дольше
const TAP_HOLD: Duration = Duration::from_millis(40);

fn press(e: &mut Enigo, c: &Combo, mode: KeyMode) -> Result<(), String> {
    let mods: Vec<Key> = c.mods.iter().map(|m| mod_key(*m)).collect();
    let key = c.key.map(key_of).transpose()?;
    let err = |e: enigo::InputError| format!("не удалось нажать: {e}");
    match mode {
        KeyMode::Tap => {
            for m in &mods {
                e.key(*m, Direction::Press).map_err(err)?;
            }
            if let Some(k) = key {
                e.key(k, Direction::Press).map_err(err)?;
            }
            thread::sleep(TAP_HOLD);
            if let Some(k) = key {
                e.key(k, Direction::Release).map_err(err)?;
            }
            for m in mods.iter().rev() {
                e.key(*m, Direction::Release).map_err(err)?;
            }
        }
        KeyMode::Down => {
            for m in &mods {
                e.key(*m, Direction::Press).map_err(err)?;
            }
            if let Some(k) = key {
                e.key(k, Direction::Press).map_err(err)?;
            }
        }
        KeyMode::Up => {
            if let Some(k) = key {
                e.key(k, Direction::Release).map_err(err)?;
            }
            for m in mods.iter().rev() {
                e.key(*m, Direction::Release).map_err(err)?;
            }
        }
    }
    Ok(())
}

// Windows: левые модификаторы, как у настоящей клавиатуры. Windows Terminal смотрит именно левый или правый
// Alt/Ctrl, а «общий» VK_MENU/VK_CONTROL от SendInput может не увидеть
#[cfg(windows)]
fn mod_key(m: Mod) -> Key {
    match m {
        Mod::Cmd => Key::LWin,
        Mod::Ctrl => Key::LControl,
        Mod::Alt => Key::LMenu,
        Mod::Shift => Key::LShift,
    }
}

#[cfg(not(windows))]
fn mod_key(m: Mod) -> Key {
    match m {
        Mod::Cmd => Key::Meta,
        Mod::Ctrl => Key::Control,
        Mod::Alt => Key::Alt,
        Mod::Shift => Key::Shift,
    }
}

// macOS: всё по физическому коду клавиши - не зависит от раскладки (см. hotkey.rs)
#[cfg(target_os = "macos")]
fn key_of(k: KeyName) -> Result<Key, String> {
    hotkey::mac_keycode(k).map(|c| Key::Other(c as u32)).ok_or_else(|| format!("нет кода для клавиши {k:?}"))
}

#[cfg(not(target_os = "macos"))]
fn key_of(k: KeyName) -> Result<Key, String> {
    use KeyName::*;
    Ok(match k {
        // Windows: по виртуальному коду клавиши (см. hotkey.rs). По символу enigo ищет 'c' в текущей раскладке,
        // в русской его нет - и вместо Ctrl+C он печатал «c» текстом
        #[cfg(target_os = "windows")]
        Char(c) => Key::Other(hotkey::win_vk(c).ok_or_else(|| format!("нет кода для клавиши «{c}»"))?.into()),
        #[cfg(not(target_os = "windows"))]
        Char(c) => Key::Unicode(c),
        F(n) => [
            Key::F1, Key::F2, Key::F3, Key::F4, Key::F5, Key::F6, Key::F7, Key::F8, Key::F9, Key::F10,
            Key::F11, Key::F12, Key::F13, Key::F14, Key::F15, Key::F16, Key::F17, Key::F18, Key::F19, Key::F20,
        ]
        .get((n as usize).wrapping_sub(1))
        .copied()
        .ok_or_else(|| format!("нет клавиши F{n}"))?,
        Enter => Key::Return,
        Tab => Key::Tab,
        Space => Key::Space,
        Escape => Key::Escape,
        Backspace => Key::Backspace,
        Delete => Key::Delete,
        Up => Key::UpArrow,
        Down => Key::DownArrow,
        Left => Key::LeftArrow,
        Right => Key::RightArrow,
        Home => Key::Home,
        End => Key::End,
        PageUp => Key::PageUp,
        PageDown => Key::PageDown,
    })
}

fn media_key(m: Media) -> Key {
    match m {
        Media::PlayPause => Key::MediaPlayPause,
        Media::Next => Key::MediaNextTrack,
        Media::Prev => Key::MediaPrevTrack,
        Media::VolumeUp => Key::VolumeUp,
        Media::VolumeDown => Key::VolumeDown,
        Media::Mute => Key::VolumeMute,
    }
}


// ================================================ // ПРОГРАММЫ, ССЫЛКИ, КОМАНДЫ
// Ссылка (https://...), путь (/... или ~/...) - открыть; иначе на macOS - программа по имени ("Safari")
#[cfg(not(windows))]
fn open(target: &str, hub: &Hub, what: String) -> Result<(), String> {
    let path = expand_home(target);
    #[cfg(target_os = "macos")]
    let c = {
        let mut c = Command::new("open");
        if target.contains("://") || target.starts_with('/') || target.starts_with('~') {
            c.arg(path);
        } else {
            c.arg("-a").arg(target);
        }
        c
    };
    #[cfg(not(target_os = "macos"))]
    let c = {
        let mut c = Command::new("xdg-open");
        c.arg(path);
        c
    };
    start(c, hub, what)
}

/// Windows: как двойной щелчок в Проводнике (ShellExecuteEx) - ссылка, файл, папка или программа по имени (notepad, chrome).
/// Не через `cmd /C start`: cmd режет ссылку по & (…watch?v=x&t=10 открывалась без &t=10) и мелькает окном консоли
#[cfg(windows)]
fn open(target: &str, _hub: &Hub, _what: String) -> Result<(), String> {
    use std::ffi::{c_void, OsStr};
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::{null, null_mut};

    #[repr(C)]
    struct ShellExecuteInfoW {
        cb_size: u32,
        f_mask: u32,
        hwnd: *mut c_void,
        verb: *const u16,
        file: *const u16,
        parameters: *const u16,
        directory: *const u16,
        show: i32,
        inst_app: *mut c_void,
        id_list: *mut c_void,
        class: *const u16,
        hkey_class: *mut c_void,
        hot_key: u32,
        icon_or_monitor: *mut c_void,
        process: *mut c_void,
    }
    #[link(name = "shell32")]
    extern "system" {
        fn ShellExecuteExW(info: *mut ShellExecuteInfoW) -> i32;
    }
    #[link(name = "ole32")]
    extern "system" {
        fn CoInitializeEx(reserved: *const c_void, coinit: u32) -> i32;
    }
    const COINIT_APARTMENTTHREADED: u32 = 0x2;
    const COINIT_DISABLE_OLE1DDE: u32 = 0x4;
    const SEE_MASK_NOASYNC: u32 = 0x100;
    const SEE_MASK_FLAG_NO_UI: u32 = 0x400; // без окон с ошибками: ошибка уйдёт в журнал, как у остальных действий
    const SW_SHOWNORMAL: i32 = 1;

    // ShellExecuteEx может отдать работу расширениям Проводника, им нужен COM в этом потоке (так советует Microsoft).
    // Поток действий живёт до выхода из программы: включаем COM один раз и не выключаем
    thread_local!(static COM: () = unsafe {
        CoInitializeEx(null(), COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
    });
    COM.with(|_| ());

    let wide = |s: &str| OsStr::new(s).encode_wide().chain(Some(0)).collect::<Vec<u16>>();
    let (verb, file) = (wide("open"), wide(&expand_home(target)));
    let mut info = ShellExecuteInfoW {
        cb_size: std::mem::size_of::<ShellExecuteInfoW>() as u32,
        f_mask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        hwnd: null_mut(),
        verb: verb.as_ptr(),
        file: file.as_ptr(),
        parameters: null(),
        directory: null(),
        show: SW_SHOWNORMAL,
        inst_app: null_mut(),
        id_list: null_mut(),
        class: null(),
        hkey_class: null_mut(),
        hot_key: 0,
        icon_or_monitor: null_mut(),
        process: null_mut(),
    };
    if unsafe { ShellExecuteExW(&mut info) } != 0 {
        return Ok(());
    }
    let e = std::io::Error::last_os_error();
    Err(match e.raw_os_error() {
        Some(2 | 3) => "не найдено: нет такого файла, папки или программы".into(),
        Some(5) => "нет доступа".into(),
        Some(1155) => "нет программы, которая открывает такие файлы".into(), // ERROR_NO_ASSOCIATION
        Some(1223) => "отменено".into(),                                   // отказались в окне UAC
        _ => format!("Windows не открыла: {e}"),
    })
}

/// "~/Documents" -> папка пользователя/Documents. На Windows переменной HOME обычно нет, там USERPROFILE
fn expand_home(s: &str) -> String {
    let var = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    home_path(s, std::env::var(var).ok().as_deref())
}

fn home_path(s: &str, home: Option<&str>) -> String {
    let Some(home) = home.filter(|h| !h.is_empty()) else { return s.to_string() };
    let home = home.trim_end_matches(['/', '\\']);
    if s == "~" {
        return home.to_string();
    }
    let rest = s.strip_prefix("~/").or_else(|| if cfg!(windows) { s.strip_prefix("~\\") } else { None });
    match rest {
        // на Windows путь целиком с обратными косыми: не все программы понимают смешанные
        Some(rest) if cfg!(windows) => format!("{home}\\{}", rest.replace('/', "\\")),
        Some(rest) => format!("{home}/{rest}"),
        None => s.to_string(),
    }
}

// macOS и Linux: через оболочку входа (-l), иначе запущенная не из терминала программа не видит PATH из ~/.zprofile (brew и т.п.)
fn shell(command: &str) -> Command {
    #[cfg(unix)]
    {
        // запущенной из Finder программе SHELL могут не передать; на macOS оболочка по умолчанию - zsh
        let fallback = if cfg!(target_os = "macos") { "/bin/zsh" } else { "/bin/sh" };
        let sh = std::env::var("SHELL").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| fallback.into());
        let mut c = Command::new(sh);
        c.arg("-lc").arg(command);
        c
    }
    // Windows: команда уходит в cmd как есть. Обычное экранирование Rust (\") cmd не понимает - ломались кавычки:
    // `"C:\Program Files\…"` не запускался. С /S cmd снимает только первую и последнюю кавычку вокруг команды.
    // Без окна консоли - иначе на каждую команду мелькает чёрное окно (своё окно - через `start`)
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let mut c = Command::new("cmd");
        c.raw_arg(format!("/S /C \"{command}\"")).creation_flags(CREATE_NO_WINDOW);
        c
    }
}

fn start(mut c: Command, hub: &Hub, what: String) -> Result<(), String> {
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    let child = c.spawn().map_err(|e| format!("не запустилось: {e}"))?;
    let hub = hub.clone();
    thread::spawn(move || {
        if let Ok(out) = child.wait_with_output() {
            if !out.status.success() {
                // уровень Error - окно покажет это всплывающим сообщением, а не только в журнале
                let err = String::from_utf8_lossy(&out.stderr);
                let err = err.trim().lines().last().unwrap_or("").to_string();
                let code = out.status.code().map(|c| format!("код {c}")).unwrap_or_else(|| "прервано".into());
                hub.log(Level::Error, format!("{what} не выполнилась ({code}): {err}"));
            }
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_become_straight() {
        assert_eq!(straight_quotes("say “привет\""), "say \"привет\"");
        assert_eq!(straight_quotes("say «привет» и ‘да’"), "say \"привет\" и 'да'");
        assert_eq!(straight_quotes("open -a Safari"), "open -a Safari");
    }

    // системные сочетания выключаются на время записи и включаются обратно
    #[cfg(target_os = "macos")]
    #[test]
    fn system_hotkeys_off_and_on() {
        use std::ffi::{c_char, c_void};
        extern "C" {
            fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
        }
        let mode = || unsafe {
            let conn: unsafe extern "C" fn() -> i32 = std::mem::transmute(dlsym(-2isize as *mut c_void, c"CGSMainConnectionID".as_ptr()));
            let get: unsafe extern "C" fn(i32, *mut i32) -> i32 =
                std::mem::transmute(dlsym(-2isize as *mut c_void, c"CGSGetGlobalHotKeyOperatingMode".as_ptr()));
            let mut m = -1;
            get(conn(), &mut m);
            m
        };
        assert!(system_hotkeys(false));
        assert_eq!(mode(), 1);
        assert!(system_hotkeys(true));
        assert_eq!(mode(), 0);
    }

    #[test]
    fn home_in_paths() {
        let sep = std::path::MAIN_SEPARATOR;
        assert_eq!(home_path("~/Docs/a", Some("H")), format!("H{sep}Docs{sep}a"));
        assert_eq!(home_path("~", Some("H/")), "H");
        assert_eq!(home_path("~/a", None), "~/a"); // папка пользователя неизвестна - как есть
        assert_eq!(home_path("~user/a", Some("H")), "~user/a");
        assert_eq!(home_path("https://x.com/~/a", Some("H")), "https://x.com/~/a");
    }

    // ShellExecuteEx отвечает понятной ошибкой и не показывает окон (заодно проверка описания структуры для Windows)
    #[cfg(windows)]
    #[test]
    fn open_missing_file_is_error_on_windows() {
        let hub = Hub::new(crate::config::Config::default(), Arc::new(|_| {}));
        let err = open(r"C:\нет-такой-папки-streamdeck\файл.txt", &hub, String::new()).unwrap_err();
        assert!(err.starts_with("не найдено"), "{err}");
    }

    // кавычки внутри команды доходят до cmd как есть: обычное экранирование Rust (\") cmd не понимает
    #[cfg(windows)]
    #[test]
    fn quoted_command_runs_on_windows() {
        let out = shell(r#"if "a b"=="a b" echo ok"#).output().expect("cmd");
        assert!(out.status.success());
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "ok");
        let out = shell(&straight_quotes("echo “x y”")).output().expect("cmd");
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "\"x y\"");
    }

    // команда с кавычками, которые подставила macOS, теперь выполняется
    #[cfg(unix)]
    #[test]
    fn smart_quoted_command_runs() {
        let out = shell(&straight_quotes("echo “привет\"")).output().expect("оболочка");
        assert!(out.status.success());
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "привет");
    }
}
