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
    let mut d = diag();
    if let Some(f) = d.file.as_mut() {
        f.write(&(line.format(Clock::local(), true) + "\n"));
    }
    if d.ring.len() >= RING {
        d.ring.pop_front();
    }
    d.ring.push_back(line);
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
    let noise = ["{\"t\":\"ping\"", "{\"t\":\"pong\"", "{\"t\":\"log\""];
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
