// ================================================ // ДЕЙСТВИЯ
// Выполняются по очереди в своём потоке: пауза в макросе или зависшая программа не задерживают
// связь с платой (пинг) и окно. Команды и ссылки запускаются и не ждутся - ждёт их отдельный поток,
// только чтобы сказать в журнал, если команда завершилась с ошибкой.
//
// Удержание действует, пока кнопку держат: сочетания клавиш зажаты, светодиоды горят. Отпустили кнопку -
// клавиши отпускаются, светодиоды гаснут (лента возвращается как была). Остальное (текст, ссылки, команды,
// медиа, язык) выполняется один раз, когда началось удержание.
use crate::config::{color, Action, KeyMode, LedMode, Media};
use crate::deck::DeckMsg;
use crate::hotkey::{self, Combo, KeyName, Mod};
use crate::lang;
use crate::session::Look;
use crate::state::{Hub, Level};
use enigo::{Direction, Enigo, Key, Keyboard, NewConError, Settings};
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

pub fn spawn(hub: Hub, deck: Sender<DeckMsg>, main: MainThread) -> Sender<Job> {
    let (tx, rx) = mpsc::channel::<Job>();
    thread::Builder::new()
        .name("actions".into())
        .spawn(move || {
            let mut r = Runner { keyboard: KeyboardSlot::default(), hub, deck, main, held: vec![] };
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
            Action::Open { target } => start(open_command(straight_quotes(target).trim())?, &self.hub, a.describe()),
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
        }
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
                e.key(k, Direction::Click).map_err(err)?;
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
fn open_command(target: &str) -> Result<Command, String> {
    if target.is_empty() {
        return Err("не задано, что открыть".into());
    }
    let path = expand_home(target);
    #[cfg(target_os = "macos")]
    {
        let mut c = Command::new("open");
        if target.contains("://") || target.starts_with('/') || target.starts_with('~') {
            c.arg(path);
        } else {
            c.arg("-a").arg(target);
        }
        Ok(c)
    }
    #[cfg(target_os = "windows")]
    {
        let mut c = Command::new("cmd");
        c.args(["/C", "start", ""]).arg(path);
        Ok(c)
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let mut c = Command::new("xdg-open");
        c.arg(path);
        Ok(c)
    }
}

fn expand_home(s: &str) -> String {
    match (s.strip_prefix("~/"), std::env::var("HOME")) {
        (Some(rest), Ok(home)) => format!("{home}/{rest}"),
        _ => s.to_string(),
    }
}

// Через оболочку входа (-l): программа, запущенная не из терминала, иначе не видит PATH из ~/.zprofile (brew и т.п.)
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
    #[cfg(windows)]
    {
        let mut c = Command::new("cmd");
        c.arg("/C").arg(command);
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

    // команда с кавычками, которые подставила macOS, теперь выполняется
    #[cfg(unix)]
    #[test]
    fn smart_quoted_command_runs() {
        let out = shell(&straight_quotes("echo “привет\"")).output().expect("оболочка");
        assert!(out.status.success());
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "привет");
    }
}
