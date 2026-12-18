// ================================================ // ТЕХНИЧЕСКИЙ ЖУРНАЛ
// Подробный журнал для разбора проблем - по-английски и с уровнями, как у всех программ:
//   2026-12-15 06:15:15.630 WARN  [deck  ] board lost (/dev/cu.usbmodem1101): write failed: Broken pipe
// Уровни: DEBUG - всё подряд (строки обмена с платой, каждое действие), INFO - что происходит, WARN - подозрительно,
// ERROR - сломалось. Пишется в файл streamdeck.log в папке журналов (macOS: ~/Library/Logs/local.streamdeck.host/).
// Файл не растёт бесконечно: дорос до MAX_FILE - становится streamdeck.1.log (тот - .2 и так далее), самый старый
// (.KEEP) удаляется. Последние RING строк - ещё и в памяти: «Сохранить журнал платы» кладёт их рядом с событиями платы.
// Журнал в окне - другое: коротко и по-русски, для человека. Его строки сюда тоже попадают (цель ui).
use crate::boardlog::Clock;
use std::borrow::Cow;
use std::collections::VecDeque;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};
use ts_rs::TS;

const RING: usize = 5000; // строк в памяти
const MAX_FILE: u64 = 2 * 1024 * 1024; // один файл - не больше 2 МБ
const KEEP: usize = 4; // старых файлов: streamdeck.1.log .. streamdeck.4.log - всего не больше 10 МБ
const WIRE_TEXT: usize = 300; // строка обмена длиннее (state) - обрезается

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Lvl {
    Debug,
    Info,
    Warn,
    Error,
}

impl Lvl {
    pub fn name(self) -> &'static str {
        match self {
            Lvl::Debug => "DEBUG",
            Lvl::Info => "INFO ",
            Lvl::Warn => "WARN ",
            Lvl::Error => "ERROR",
        }
    }
}

impl From<crate::state::Level> for Lvl {
    fn from(l: crate::state::Level) -> Self {
        match l {
            crate::state::Level::Info => Lvl::Info,
            crate::state::Level::Warn => Lvl::Warn,
            crate::state::Level::Error => Lvl::Error,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub at: u64, // мс с 1970
    pub lvl: Lvl,
    pub target: Cow<'static, str>, // кто пишет: app, deck, wire, key, job, action, hold, claude, ui, plugin:<id>...
    pub text: String,
}

impl Line {
    /// 06:15:15.630 WARN  [deck  ] text (with_date - с датой, для файла)
    pub fn format(&self, clock: Clock, with_date: bool) -> String {
        let when = if with_date { clock.date_time_ms(self.at) } else { clock.time(self.at) };
        format!("{when} {} [{:<6}] {}", self.lvl.name(), self.target, self.text)
    }
}

struct Diag {
    ring: VecDeque<Line>,
    file: Option<Rolling>,
}

fn diag() -> MutexGuard<'static, Diag> {
    static D: OnceLock<Mutex<Diag>> = OnceLock::new();
    D.get_or_init(|| Mutex::new(Diag { ring: VecDeque::new(), file: None }))
        .lock()
        .unwrap_or_else(|e| e.into_inner()) // упавший поток не должен остановить журнал
}

/// Писать ещё и в файл: dir/streamdeck.log (с переходом на следующий, когда дорастёт)
pub fn init(dir: &Path) {
    let _ = fs::create_dir_all(dir);
    diag().file = Some(Rolling::new(dir.join("streamdeck.log"), MAX_FILE, KEEP));
}

pub fn log(lvl: Lvl, target: impl Into<Cow<'static, str>>, text: impl Into<String>) {
    let at = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    let line = Line { at, lvl, target: target.into(), text: text.into() };
    let tap = TAP.get().filter(|_| plugin_of(&line).is_some()).map(|_| line.clone());
    {
        let mut d = diag();
        if let Some(f) = d.file.as_mut() {
            f.write(&(line.format(Clock::local(), true) + "\n"));
        }
        if d.ring.len() >= RING {
            d.ring.pop_front();
        }
        d.ring.push_back(line);
    }
    // уже без замка журнала: тот, кто слушает, может и сам что-то записать
    if let (Some(f), Some(l)) = (TAP.get(), tap) {
        f(&l);
    }
}

// ================================================ // ЖУРНАЛ ПЛАГИНА В ОКНЕ
// Режим разработчика показывает на карточке плагина его журнал: строки с целью plugin:<id> (sd.log, console, stderr его
// процесса) и записи программы о нём (цель plugin: запущен, упал…). Старые - из памяти (plugin_lines), новые - сразу
// окну: их отдаёт set_tap

type Tap = Box<dyn Fn(&Line) + Send + Sync>;
static TAP: OnceLock<Tap> = OnceLock::new();

/// Звать f с каждой новой строкой журнала, которая касается плагина (один раз за запуск)
pub fn set_tap(f: impl Fn(&Line) + Send + Sync + 'static) {
    let _ = TAP.set(Box::new(f));
}

/// Строка журнала плагина для окна
#[derive(TS, serde::Serialize, Clone, Debug, PartialEq)]
#[ts(export)]
pub struct PluginLogLine {
    #[ts(type = "number")] // в JSON - обычное число, не bigint
    pub at: u64, // мс с 1970
    pub level: String, // debug, info, warn, error
    pub plugin: String,
    pub app: bool, // запись программы о плагине (цель plugin), а не самого плагина
    pub text: String,
}

/// Какого плагина строка: цель plugin:<id> - его собственная; цель plugin - о нём, если текст начинается с его id
/// («com.example.counter: ready», «plugin com.example.counter 0.1.0 loaded…»)
pub fn plugin_of(l: &Line) -> Option<&str> {
    if let Some(id) = l.target.strip_prefix("plugin:") {
        return Some(id);
    }
    if l.target != "plugin" {
        return None;
    }
    let t = l.text.strip_prefix("plugin ").unwrap_or(&l.text);
    let id = t.split([' ', ':']).next()?;
    let ok = id.contains('.') && id.starts_with(|c: char| c.is_ascii_lowercase()) && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.' || c == '-');
    ok.then_some(id)
}

impl Line {
    pub fn for_plugin(&self) -> Option<PluginLogLine> {
        let plugin = plugin_of(self)?.to_string();
        let level = match self.lvl {
            Lvl::Debug => "debug",
            Lvl::Info => "info",
            Lvl::Warn => "warn",
            Lvl::Error => "error",
        };
        Some(PluginLogLine { at: self.at, level: level.into(), app: !self.target.starts_with("plugin:"), plugin, text: self.text.clone() })
    }
}

/// Последние строки журнала плагина id из памяти (не больше max)
pub fn plugin_lines(id: &str, max: usize) -> Vec<PluginLogLine> {
    let d = diag();
    let mut out: Vec<PluginLogLine> = d.ring.iter().rev().filter(|l| plugin_of(l) == Some(id)).take(max).filter_map(Line::for_plugin).collect();
    out.reverse();
    out
}

pub fn debug(target: impl Into<Cow<'static, str>>, text: impl Into<String>) {
    log(Lvl::Debug, target, text)
}
pub fn info(target: impl Into<Cow<'static, str>>, text: impl Into<String>) {
    log(Lvl::Info, target, text)
}
pub fn warn(target: impl Into<Cow<'static, str>>, text: impl Into<String>) {
    log(Lvl::Warn, target, text)
}
pub fn error(target: impl Into<Cow<'static, str>>, text: impl Into<String>) {
    log(Lvl::Error, target, text)
}

/// Строка обмена с платой: "> " - ушла плате, "< " - пришла от неё. Пинги и куски журнала не пишутся:
/// их много, а смысла в них нет. Не JSON (текст загрузчика чипа) пишется: значит, плата перезагрузилась
pub fn wire(out: bool, line: &str) {
    let line = line.trim_end();
    // кадры светомузыки (leds) идут 40 раз в секунду: когда она начинается и кончается, пишет поток платы
    let noise = ["{\"t\":\"ping\"", "{\"t\":\"pong\"", "{\"t\":\"log\"", "{\"t\":\"leds\""];
    if line.is_empty() || noise.iter().any(|p| line.starts_with(p)) {
        return;
    }
    let text = match line.char_indices().nth(WIRE_TEXT) {
        Some((i, _)) => format!("{}…", &line[..i]),
        None => line.to_string(),
    };
    debug("wire", format!("{} {text}", if out { ">" } else { "<" }));
}

/// Последние строки из памяти - для журнала платы
pub fn lines() -> Vec<Line> {
    diag().ring.iter().cloned().collect()
}

/// Оставить в папке dir не больше keep файлов, чьё имя начинается с prefix: самые старые - удалить
pub fn prune(dir: &Path, prefix: &str, keep: usize) {
    let Ok(list) = fs::read_dir(dir) else { return };
    let mut files: Vec<(SystemTime, PathBuf)> = list
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with(prefix))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    files.sort();
    let extra = files.len().saturating_sub(keep);
    for (_, p) in files.into_iter().take(extra) {
        let _ = fs::remove_file(p);
    }
}

// ================================================ // ФАЙЛ С ПЕРЕХОДОМ НА СЛЕДУЮЩИЙ
struct Rolling {
    path: PathBuf, // streamdeck.log
    file: Option<File>,
    size: u64,
    max: u64,
    keep: usize,
}

impl Rolling {
    fn new(path: PathBuf, max: u64, keep: usize) -> Self {
        Rolling { path, file: None, size: 0, max, keep }
    }

    /// streamdeck.log -> streamdeck.3.log
    fn numbered(&self, i: usize) -> PathBuf {
        let stem = self.path.file_stem().map_or("log".into(), |s| s.to_string_lossy().into_owned());
        self.path.with_file_name(format!("{stem}.{i}.log"))
    }

    fn open(&mut self) {
        self.file = OpenOptions::new().create(true).append(true).open(&self.path).ok();
        self.size = fs::metadata(&self.path).map_or(0, |m| m.len());
    }

    /// Дорос до max: этот - в .1, .1 - в .2 ..., самый старый удаляется
    fn rotate(&mut self) {
        self.file = None;
        let _ = fs::remove_file(self.numbered(self.keep));
        for i in (1..self.keep).rev() {
            let _ = fs::rename(self.numbered(i), self.numbered(i + 1));
        }
        let _ = fs::rename(&self.path, self.numbered(1));
        self.open();
    }

    fn write(&mut self, s: &str) {
        if self.file.is_none() {
            self.open();
        }
        if self.size > 0 && self.size + s.len() as u64 > self.max {
            self.rotate();
        }
        if let Some(f) = self.file.as_mut() {
            if f.write_all(s.as_bytes()).is_ok() {
                self.size += s.len() as u64;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // файл дорос - переезжает в .1, старые сдвигаются, самый старый удаляется; файлов не больше keep + 1
    #[test]
    fn rolling_file_drops_oldest() {
        let dir = std::env::temp_dir().join(format!("streamdeck-diag-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let mut r = Rolling::new(dir.join("streamdeck.log"), 25, 2);
        for i in 0..5 {
            r.write(&format!("line {i} ........\n")); // 18 байт: в файл влезает одна строка
        }
        let read = |p: PathBuf| fs::read_to_string(p).unwrap_or_default();
        assert_eq!(read(dir.join("streamdeck.log")), "line 4 ........\n");
        assert_eq!(read(dir.join("streamdeck.1.log")), "line 3 ........\n");
        assert_eq!(read(dir.join("streamdeck.2.log")), "line 2 ........\n");
        assert!(!dir.join("streamdeck.3.log").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn prune_keeps_newest() {
        let dir = std::env::temp_dir().join(format!("streamdeck-prune-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        for i in 0..4 {
            fs::write(dir.join(format!("board-{i}.log")), "x").unwrap();
            std::thread::sleep(std::time::Duration::from_millis(15)); // разное время изменения
        }
        fs::write(dir.join("streamdeck.log"), "x").unwrap();
        prune(&dir, "board-", 2);
        let mut left: Vec<String> = fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        assert_eq!(left, vec!["board-2.log", "board-3.log", "streamdeck.log"]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn plugin_lines_by_id() {
        let line = |target: &'static str, text: &str| Line { at: 1, lvl: Lvl::Info, target: target.into(), text: text.into() };
        assert_eq!(plugin_of(&line("plugin:com.example.counter", "count 3")), Some("com.example.counter"));
        assert_eq!(plugin_of(&line("plugin", "com.example.counter 0.1.0: process started")), Some("com.example.counter"));
        assert_eq!(plugin_of(&line("plugin", "com.example.counter: ready")), Some("com.example.counter"));
        assert_eq!(plugin_of(&line("plugin", "plugin com.example.counter 0.1.0 loaded from /p (developer mode)")), Some("com.example.counter"));
        assert_eq!(plugin_of(&line("plugin", "plugin folder /p/x is broken: нет manifest.json")), None);
        assert_eq!(plugin_of(&line("plugin", "/Users/me/Downloads/x-1.0.0.deckling refused: …")), None);
        assert_eq!(plugin_of(&line("deck", "com.example.counter: x")), None);
        let p = line("plugin", "com.example.counter: ready").for_plugin().unwrap();
        assert!(p.app && p.level == "info" && p.plugin == "com.example.counter");
        assert!(!line("plugin:com.example.counter", "hi").for_plugin().unwrap().app);
        // из памяти - только строки этого плагина, по порядку
        info("plugin:com.example.ringtest", "first");
        info("plugin:com.example.other", "not mine");
        info("plugin", "com.example.ringtest: ready");
        let texts: Vec<String> = plugin_lines("com.example.ringtest", 10).into_iter().map(|l| l.text).collect();
        assert_eq!(texts, vec!["first", "com.example.ringtest: ready"]);
    }

    #[test]
    fn wire_skips_pings_and_cuts_long() {
        // журнал общий для всех тестов, а они идут параллельно: свои строки ищем по содержимому
        wire(true, "{\"t\":\"ping\",\"probe\":1}\n");
        wire(false, "{\"t\":\"pong\",\"probe\":1}");
        wire(false, "{\"t\":\"log\",\"probe\":1}");
        assert!(!lines().iter().any(|l| l.text.contains("\"probe\":1")));
        wire(false, &format!("{{\"t\":\"state\",\"probe\":2,\"x\":\"{}\"}}", "a".repeat(400)));
        let last = lines().into_iter().rev().find(|l| l.text.contains("\"probe\":2")).unwrap();
        assert_eq!((last.lvl, last.target.as_ref()), (Lvl::Debug, "wire"));
        assert!(last.text.starts_with("< {\"t\":\"state\"") && last.text.ends_with('…'));
        assert_eq!(last.text.chars().count(), 2 + WIRE_TEXT + 1);
    }
}
