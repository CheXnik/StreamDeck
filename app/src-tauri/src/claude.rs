// ================================================ // CLAUDE CODE
// Действие «Claude Code»: новое окно терминала в выбранной папке, и в нём сразу запускается `claude`.
// В удержании - ещё и голосовой ввод: как только Claude готов, поток действий зажимает его клавишу диктовки
// (по умолчанию Space) с автоповтором, пока держат кнопку. Claude Code в режиме hold пишет голос, пока видит повторы,
// и останавливает запись, когда их нет. Ключа «начать запись при запуске» у Claude Code нет - только клавишей.
//
// Когда Claude готов, видно по его файлу сессии: при запуске он пишет ~/.claude/sessions/<pid>.json с папкой (cwd),
// временем запуска (startedAt, мс) и состоянием (status). Проверено на 2.1.346: файл появляется через ~1.3 с после
// запуска, когда окно ввода уже рисуется, «idle» - ещё через ~0.1 с. В папке, которой Claude ещё не доверяет, он сначала
// спрашивает о доверии и файл не пишет, пока не ответят. Пробел в этот вопрос не уйдёт (там по умолчанию «Нет, выйти»).
use crate::config::TermApp;
use crate::state::Hub;
use serde::Deserialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Что запустить в терминале
const COMMAND: &str = "claude";
/// Сколько ждать запуска Claude Code, пока держат кнопку
pub const WAIT: Duration = Duration::from_secs(30);
/// Файл сессии нашёлся - ещё немного подождать: окно ввода дорисовывается и начинает слушать клавиши
pub const SETTLE: Duration = Duration::from_millis(400);
/// Как часто заглядывать в файлы сессий
const POLL_EVERY: Duration = Duration::from_millis(100);

// ================================================ // ЖДЁМ ЗАПУСКА
/// Ждём, когда запустится Claude Code, открытый кнопкой
#[derive(Debug)]
pub struct Waiter {
    dir: PathBuf,          // папка так, как её видит Claude: без ссылок (/tmp -> /private/tmp)
    since_ms: u64,         // когда открыли терминал: сессии, запущенные раньше, - не наши
    started: Instant,
    seen: Option<Instant>, // когда нашёлся файл сессии
}

#[derive(Debug, PartialEq, Eq)]
pub enum Poll {
    Wait,
    Ready,
    TimedOut,
}

impl Waiter {
    pub fn new(dir: &Path, since_ms: u64, now: Instant) -> Self {
        Waiter { dir: real(dir), since_ms, started: now, seen: None }
    }

    /// found(папка, since_ms) - есть ли уже наша сессия. Зовётся, только пока она не нашлась
    pub fn poll(&mut self, now: Instant, found: impl FnOnce(&Path, u64) -> bool) -> Poll {
        let seen = match self.seen {
            Some(t) => t,
            None if found(&self.dir, self.since_ms) => *self.seen.insert(now),
            None if now.duration_since(self.started) >= WAIT => return Poll::TimedOut,
            None => return Poll::Wait,
        };
        if now.duration_since(seen) >= SETTLE {
            Poll::Ready
        } else {
            Poll::Wait
        }
    }

    /// Сколько ждать до следующей проверки
    pub fn wait(&self, now: Instant) -> Duration {
        match self.seen {
            Some(t) => (t + SETTLE).saturating_duration_since(now),
            None => POLL_EVERY,
        }
    }
}

/// Файл сессии Claude Code (~/.claude/sessions/<pid>.json) - только то, что нужно
#[derive(Deserialize, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
struct Session {
    cwd: PathBuf,
    started_at: u64, // мс с 1970
    status: String,  // "idle", "busy"
    kind: String,    // "interactive" - запущен в терминале
}

impl Session {
    /// Это тот Claude, что открыли мы: в той же папке, запущен не раньше терминала, ждёт ввода
    fn is_ours(&self, dir: &Path, since_ms: u64) -> bool {
        self.started_at >= since_ms
            && (self.kind.is_empty() || self.kind == "interactive")
            && self.status != "busy"
            && real(&self.cwd) == dir
    }
}

/// Запустился ли Claude Code в папке dir (уже без ссылок) не раньше since_ms
pub fn started(dir: &Path, since_ms: u64) -> bool {
    sessions_dir().is_some_and(|s| started_in(&s, dir, since_ms))
}

fn started_in(sessions: &Path, dir: &Path, since_ms: u64) -> bool {
    let Ok(list) = fs::read_dir(sessions) else { return false };
    list.flatten().any(|e| {
        let p = e.path();
        p.extension().is_some_and(|x| x == "json")
            // старые файлы не читаем: наш точно записан после того, как открыли терминал
            && e.metadata().and_then(|m| m.modified()).is_ok_and(|t| ms(t) + 1000 >= since_ms)
            && fs::read_to_string(&p)
                .ok()
                .and_then(|t| serde_json::from_str::<Session>(&t).ok())
                .is_some_and(|s| s.is_ours(dir, since_ms))
    })
}

/// Папка с файлами сессий: ~/.claude/sessions или $CLAUDE_CONFIG_DIR/sessions
fn sessions_dir() -> Option<PathBuf> {
    let base = match std::env::var_os("CLAUDE_CONFIG_DIR").filter(|v| !v.is_empty()) {
        Some(d) => PathBuf::from(d),
        None => PathBuf::from(std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })?).join(".claude"),
    };
    Some(base.join("sessions"))
}

/// Путь без ссылок, как его видит запущенная в папке программа. Не вышло (папки нет) - как есть
fn real(p: &Path) -> PathBuf {
    fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}

fn ms(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// Сейчас, мс с 1970 - как startedAt у Claude Code
pub fn now_ms() -> u64 {
    ms(SystemTime::now())
}

// ================================================ // ОКНО ТЕРМИНАЛА
// macOS: через AppleScript. Первый раз macOS спросит, можно ли StreamDeck управлять Ghostty (Терминалом):
// для этого вопроса в Info.plist есть NSAppleEventsUsageDescription, а в подписи - право automation.apple-events

/// Ghostty 1.3+: новое окно сразу в папке. `claude` и Enter он передаёт оболочке как набранные руками,
/// а не запускает командой окна: так видны PATH и настройки из ~/.zshrc, и после выхода из Claude окно
/// остаётся обычным терминалом в этой папке.
/// Ghostty не запущен - при запуске он сам открывает окно: Claude запускается в нём (cd и claude набираются там),
/// иначе окон было бы два. Запущен - сначала окно, потом activate: activate без окон мог бы открыть ещё одно
#[cfg(target_os = "macos")]
const GHOSTTY: &str = r#"on run argv
	set dir to item 1 of argv
	set cmd to item 2 of argv
	set typed to "cd " & quoted form of dir & " && " & cmd
	if application "Ghostty" is running then
		tell application "Ghostty"
			set w to new window with configuration {initial working directory:dir, initial input:cmd & return}
			activate
			activate window w
		end tell
		return
	end if
	tell application "Ghostty"
		activate
		repeat 50 times
			if (count of windows) > 0 then exit repeat
			delay 0.1
		end repeat
		if (count of windows) = 0 then
			set w to new window with configuration {initial working directory:dir, initial input:cmd & return}
			activate window w
		else
			set t to focused terminal of selected tab of window 1
			input text typed to t
			send key "enter" to t
		end if
	end tell
end run"#;

/// Терминал macOS: do script открывает новое окно с оболочкой и выполняет в нём команду.
/// Не запущен - при запуске он сам открывает окно: команда выполняется в нём, а не во втором
#[cfg(target_os = "macos")]
const TERMINAL: &str = r#"on run argv
	set dir to item 1 of argv
	set cmd to item 2 of argv
	set typed to "cd " & quoted form of dir & " && " & cmd
	if application "Terminal" is running then
		tell application "Terminal"
			do script typed
			activate
		end tell
		return
	end if
	tell application "Terminal"
		activate
		repeat 50 times
			if (count of windows) > 0 then exit repeat
			delay 0.1
		end repeat
		if (count of windows) = 0 then
			do script typed
		else
			do script typed in window 1
		end if
	end tell
end run"#;

/// Открыть новое окно терминала в папке и запустить в нём Claude Code. Не ждёт: что не вышло, скажет журнал
#[cfg(target_os = "macos")]
pub fn launch(dir: &Path, term: TermApp, hub: &Hub) -> Result<(), String> {
    use crate::state::Level;
    use std::process::{Command, Stdio};
    let ghostty = match term {
        TermApp::Auto => ghostty_installed(),
        TermApp::Ghostty if ghostty_installed() => true,
        TermApp::Ghostty => return Err("Ghostty не найден в «Программах»: поставь его или выбери «Терминал»".into()),
        TermApp::Terminal => false,
    };
    let (script, name) = if ghostty { (GHOSTTY, "Ghostty") } else { (TERMINAL, "Терминал") };
    let child = Command::new("osascript")
        .arg("-e")
        .arg(script)
        .arg(dir)
        .arg(COMMAND)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("не запустился osascript: {e}"))?;
    // первый раз osascript ждёт, пока человек ответит macOS на вопрос о разрешении, - поток действий не держим
    let hub = hub.clone();
    std::thread::spawn(move || {
        if let Ok(out) = child.wait_with_output() {
            if !out.status.success() {
                let stderr = String::from_utf8_lossy(&out.stderr);
                crate::diag::error("claude", format!("osascript for {name} failed: {}", stderr.trim()));
                hub.log(Level::Error, format!("Claude Code: {}", osa_error(name, &stderr)));
            }
        }
    });
    Ok(())
}

/// Ghostty: в «Программах» системы или пользователя (туда же его ставит brew)
#[cfg(target_os = "macos")]
fn ghostty_installed() -> bool {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    [Some(PathBuf::from("/Applications")), home.map(|h| h.join("Applications"))]
        .into_iter()
        .flatten()
        .any(|d| d.join("Ghostty.app").is_dir())
}

/// Ошибка osascript - по-человечески
#[cfg(target_os = "macos")]
fn osa_error(app: &str, stderr: &str) -> String {
    if stderr.contains("-1743") {
        return format!(
            "нет разрешения управлять программой «{app}». Системные настройки → Конфиденциальность и безопасность → \
             Автоматизация → StreamDeck: включи «{app}»"
        );
    }
    let last = stderr.trim().lines().last().unwrap_or("").trim();
    format!("«{app}» не открылся: {last}")
}

/// Windows: своё окно консоли в папке; cmd /K - окно остаётся, когда из Claude выйдут
#[cfg(windows)]
pub fn launch(dir: &Path, _term: TermApp, hub: &Hub) -> Result<(), String> {
    let c = crate::actions::shell(&format!("start \"Claude Code\" /D \"{}\" cmd /K {COMMAND}", dir.display()));
    crate::actions::start(c, hub, "Claude Code".into())
}

#[cfg(not(any(target_os = "macos", windows)))]
pub fn launch(_dir: &Path, _term: TermApp, _hub: &Hub) -> Result<(), String> {
    Err("на этой системе открыть терминал пока не умею".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(json: &str) -> Session {
        serde_json::from_str(json).unwrap()
    }

    // настоящий файл сессии Claude Code 2.1.346 (лишние поля пропускаются)
    const REAL: &str = r#"{"pid":37421,"sessionId":"a10ff352","cwd":"/Users/me/Projects/A","startedAt":1797297118345,
        "version":"2.1.346","kind":"interactive","entrypoint":"cli","status":"idle","updatedAt":1797297220828}"#;

    #[test]
    fn our_session_only() {
        let dir = Path::new("/Users/me/Projects/A");
        let since = 1797297118000;
        assert!(session(REAL).is_ours(dir, since));
        assert!(!session(REAL).is_ours(dir, since + 1000)); // запущен раньше, чем открыли терминал - чужой
        assert!(!session(REAL).is_ours(Path::new("/Users/me/Projects/B"), since));
        assert!(!session(&REAL.replace("idle", "busy")).is_ours(dir, since));
        assert!(!session(&REAL.replace("interactive", "sdk")).is_ours(dir, since));
        // первые ~0.1 с поля status ещё нет - а окно ввода уже есть
        let fresh = r#"{"pid":1,"cwd":"/Users/me/Projects/A","startedAt":1797297118345}"#;
        assert!(session(fresh).is_ours(dir, since));
    }

    // ждём файл сессии, потом SETTLE; не дождались за WAIT - сдаёмся. Нашёлся - файлы больше не читаем
    #[test]
    fn waiter_timeline() {
        let t0 = Instant::now();
        let mut w = Waiter::new(Path::new("/нет-такой-папки"), 0, t0);
        assert_eq!(w.poll(t0, |_, _| false), Poll::Wait);
        assert_eq!(w.wait(t0), POLL_EVERY);
        let t1 = t0 + Duration::from_millis(1500);
        assert_eq!(w.poll(t1, |d, _| d == Path::new("/нет-такой-папки")), Poll::Wait);
        assert_eq!(w.wait(t1), SETTLE);
        assert_eq!(w.poll(t1 + SETTLE / 2, |_, _| panic!("уже нашёлся")), Poll::Wait);
        assert_eq!(w.wait(t1 + SETTLE / 2), SETTLE / 2);
        assert_eq!(w.poll(t1 + SETTLE, |_, _| panic!("уже нашёлся")), Poll::Ready);

        let mut w = Waiter::new(Path::new("/x"), 0, t0);
        assert_eq!(w.poll(t0 + WAIT - Duration::from_millis(1), |_, _| false), Poll::Wait);
        assert_eq!(w.poll(t0 + WAIT, |_, _| false), Poll::TimedOut);
    }

    // файлы сессий в папке: свой находится и через ссылку на папку, чужие и испорченные пропускаются
    #[cfg(unix)]
    #[test]
    fn finds_session_file() {
        let root = std::env::temp_dir().join(format!("streamdeck-claude-{}", std::process::id()));
        let (sessions, project) = (root.join("sessions"), root.join("project"));
        fs::create_dir_all(&sessions).unwrap();
        fs::create_dir_all(&project).unwrap();
        std::os::unix::fs::symlink(&project, root.join("link")).unwrap();
        let since = now_ms();
        let dir = Waiter::new(&root.join("link"), since, Instant::now()).dir; // как в действии: ссылка раскрыта
        assert!(!started_in(&sessions, &dir, since));

        fs::write(sessions.join("1.json"), "{не json").unwrap();
        let other = format!(r#"{{"cwd":"/","startedAt":{since},"status":"idle"}}"#);
        fs::write(sessions.join("2.json"), other).unwrap();
        assert!(!started_in(&sessions, &dir, since));

        // Claude пишет cwd без ссылок (в macOS temp_dir и сам - ссылка: /var -> /private/var)
        let cwd = fs::canonicalize(&project).unwrap();
        let ours = serde_json::json!({"cwd": cwd, "startedAt": since + 5, "status": "idle", "kind": "interactive"});
        fs::write(sessions.join("3.json"), ours.to_string()).unwrap();
        assert!(started_in(&sessions, &dir, since));
        let _ = fs::remove_dir_all(&root);
    }
}
