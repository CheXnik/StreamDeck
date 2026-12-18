// ================================================ // RAYCAST
// Действие «Raycast»: запустить команду Raycast его же ссылкой (deeplink) - той, что Raycast копирует по ⇧⌘C
// («Copy Deeplink» в меню ⌘K у любой команды):
//   raycast://extensions/<автор>/<расширение>/<команда>?arguments={"имя":"значение"}&launchType=background
// У встроенных команд автор - raycast, расширение - его заголовок строчными через дефис (system-actions,
// window-management). Свои скрипты, квиклинки, AI-команды - тоже ссылками из «Copy Deeplink».
//
// Другого входа в Raycast нет (проверено на 2.18, macOS): ни порта, ни словаря AppleScript, ни команды в терминале,
// а его базы зашифрованы. Поэтому:
// - ссылку открываем через `open -g`: Raycast не выходит вперёд, фокус остаётся у окна, с которым работает команда
//   (Left Half, вставить из буфера); своё окно, если команде оно нужно, Raycast показывает сам;
// - что Raycast ссылку не выполнил, видно только в его журнале (~/Library/Logs/com.raycast.macos/*.log): несколько
//   секунд после запуска читаем, что в нём прибавилось (watch), и показываем ошибку в окне программы;
// - список команд для окна с 0.17.0 строит плагин deckling.raycast (../../plugins/raycast): Raycast стал плагином,
//   а этот шаг raycast остался встроенным - плагин запускает команды им (так же через open -g и с журналом).
// Каждую команду, запущенную извне, Raycast в первый раз подтверждает своим окном «Request to run …»: ответ
// «Always Run Command» он запоминает, дальше без вопроса. Обходить не нужно: это его защита от чужих ссылок.
use crate::diag;
use crate::state::{Hub, Level};
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

/// Сколько следить за журналом Raycast после запуска. Если Raycast не был запущен, он сначала стартует (2-3 с)
const WATCH: Duration = Duration::from_secs(8);
const WATCH_EVERY: Duration = Duration::from_millis(500);
/// Больше этого из журнала за раз не читаем: нужны только строки после запуска
const WATCH_MAX: u64 = 512 * 1024;
fn home() -> Option<PathBuf> {
    let var = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    std::env::var_os(var).filter(|h| !h.is_empty()).map(PathBuf::from)
}

// ================================================ // ССЫЛКА
/// Ссылка из настроек: без пробелов по краям. Не ссылка Raycast - понятная ошибка
pub fn link(s: &str) -> Result<String, String> {
    let s = s.trim();
    if s.is_empty() {
        return Err("не выбрана команда Raycast".into());
    }
    // схемы, которые Raycast регистрирует в системе (Info.plist); «Copy Deeplink» даёт raycast://
    let scheme = s.split_once("://").map(|(a, _)| a.to_ascii_lowercase());
    if !matches!(scheme.as_deref(), Some("raycast" | "raycast-x" | "com.raycast" | "com.raycast-x")) {
        return Err(format!("это не ссылка Raycast, нужна raycast://…: {}", short(s, 60)));
    }
    Ok(s.to_string())
}

/// Как Raycast пишет ссылку в свой журнал (`URL: /raycast/x/y`): путь без схемы, хоста и параметров
fn logged_path(link: &str) -> &str {
    let rest = link.split_once("://").map_or(link, |(_, r)| r);
    let rest = rest.split(['?', '#']).next().unwrap_or(rest);
    rest.find('/').map_or("", |i| &rest[i..])
}

fn short(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    s.chars().take(max - 1).chain(std::iter::once('…')).collect()
}

// ================================================ // ЖУРНАЛ RAYCAST
// Ошибки ссылок в журнале Raycast 2.18 (сняты с настоящего журнала, см. тесты):
//   [warning 00:02:14.029] 💻 macos-app Failed to handle deeplink request
//   	URL: /raycast/no-such-ext/no-such-cmd
//   	Underlying: [
//   		Description: Command not found: no-such-cmd in no-such-ext
// и разбор ссылки, который ничего не запустил: `[error …] 🔌 macos-node [handler::system] Unknown deeplink action {`.
// Формат журнала не документирован: сменится - ошибки просто не будут видны (запуск от этого не зависит).

/// Ошибка ссылки в куске журнала Raycast (описание как в журнале). Чужая ссылка (другой путь) пропускается.
/// link - что запускали мы
pub fn find_error(text: &str, link: &str) -> Option<String> {
    let ours = logged_path(link);
    let lines: Vec<&str> = text.lines().collect();
    // подробности под строкой ошибки: с отступом (табуляция у macos-app, пробелы у macos-node)
    let details = |i: usize| -> Vec<&str> {
        lines[i + 1..].iter().take_while(|l| l.starts_with('\t') || l.starts_with(' ')).map(|l| l.trim()).collect()
    };
    let mine = |url: &str| url.is_empty() || ours.is_empty() || url.eq_ignore_ascii_case(ours) || link.contains(url);
    for (i, line) in lines.iter().enumerate() {
        if line.contains("Failed to handle deeplink request") {
            let d = details(i);
            let url = d.iter().find_map(|l| l.strip_prefix("URL:")).map_or("", str::trim);
            if !mine(url) {
                continue;
            }
            let what = d.iter().find_map(|l| l.strip_prefix("Description:")).map_or("", str::trim);
            return Some(if what.is_empty() { "Failed to handle deeplink request".into() } else { what.to_string() });
        }
        if line.starts_with("[error") && line.contains("[handler::system]") && line.to_ascii_lowercase().contains("deeplink") {
            // здесь в подробностях вся ссылка: наша - та же или с тем же путём
            let url = details(i).iter().find_map(|l| l.strip_prefix("url:")).map_or("", |u| u.trim().trim_matches(['"', ',']));
            let same = url.is_empty() || url.eq_ignore_ascii_case(link) || (!ours.is_empty() && logged_path(url).eq_ignore_ascii_case(ours));
            if !same {
                continue;
            }
            let msg = line.split("[handler::system]").nth(1).unwrap_or("").trim().trim_end_matches('{').trim();
            return Some(msg.to_string());
        }
    }
    None
}

/// Что сказать человеку по описанию ошибки Raycast
pub fn explain(desc: &str) -> String {
    let ru = if desc.starts_with("Command not found") {
        "в Raycast нет такой команды: расширение удалено или в ссылке опечатка"
    } else if desc.starts_with("No enabled command") || desc.contains("is disabled") {
        "команда выключена в настройках Raycast"
    } else if desc.contains("Invalid JSON in deeplink arguments") {
        "Raycast не понял аргументы в ссылке"
    } else if desc.starts_with("Unknown deeplink") || desc.starts_with("Invalid") {
        "Raycast не понял ссылку"
    } else {
        return desc.to_string();
    };
    format!("{ru} ({desc})")
}

/// Где кончался журнал Raycast перед запуском: потом читаем только то, что прибавилось
#[derive(Debug, Clone, Default)]
pub struct Mark {
    file: Option<PathBuf>,
    len: u64,
}

fn logs_dir() -> Option<PathBuf> {
    if cfg!(target_os = "macos") { home().map(|h| h.join("Library/Logs/com.raycast.macos")) } else { None }
}

/// Журнал, в который Raycast пишет сейчас: новый файл на каждый запуск Raycast - берём самый свежий
fn newest_log(dir: &Path) -> Option<PathBuf> {
    fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "log"))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .max()
        .map(|(_, p)| p)
}

impl Mark {
    pub fn now() -> Mark {
        let file = logs_dir().and_then(|d| newest_log(&d));
        let len = file.as_ref().and_then(|f| fs::metadata(f).ok()).map_or(0, |m| m.len());
        Mark { file, len }
    }

    /// Что прибавилось в журнале с отметки. Raycast перезапустился (новый файл) - этот файл с начала
    fn added(&self) -> String {
        let Some(f) = logs_dir().and_then(|d| newest_log(&d)) else { return String::new() };
        let from = if self.file.as_ref() == Some(&f) { self.len } else { 0 };
        read_from(&f, from)
    }
}

fn read_from(path: &Path, from: u64) -> String {
    let Ok(mut f) = fs::File::open(path) else { return String::new() };
    let len = f.metadata().map_or(0, |m| m.len());
    if len <= from {
        return String::new();
    }
    let start = from.max(len.saturating_sub(WATCH_MAX));
    let mut buf = Vec::new();
    if f.seek(SeekFrom::Start(start)).is_err() || f.take(WATCH_MAX).read_to_end(&mut buf).is_err() {
        return String::new();
    }
    String::from_utf8_lossy(&buf).into_owned()
}

/// Несколько секунд после запуска следить за журналом Raycast: не выполнил ссылку - ошибка в окне программы.
/// mark - отметка, снятая до запуска; title - название команды для человека
pub fn watch(mark: Mark, link: String, title: String, hub: &Hub) {
    if logs_dir().is_none() {
        return; // журнал Raycast знаем только на macOS
    }
    let hub = hub.clone();
    let spawned = thread::Builder::new().name("raycast-watch".into()).spawn(move || {
        let started = Instant::now();
        while started.elapsed() < WATCH {
            thread::sleep(WATCH_EVERY);
            if let Some(e) = find_error(&mark.added(), &link) {
                diag::warn("raycast", format!("Raycast did not run {link}: {e}"));
                let name = if title.trim().is_empty() { short(&link, 60) } else { title };
                hub.log(Level::Error, format!("Raycast не выполнил «{name}»: {}", explain(&e)));
                return;
            }
        }
        diag::debug("raycast", format!("no deeplink errors in Raycast log for {link}"));
    });
    if let Err(e) = spawned {
        diag::warn("raycast", format!("cannot watch Raycast log: {e}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Кусок настоящего журнала Raycast 2.18: ссылка на несуществующую команду (00:02:14) и чужие строки вокруг
    const LOG: &str = "[info 00:01:55.335] 🔌 macos-node [ai-runtime] Recovery supervisor woke {\n  source: \"network\",\n  parked: 0\n}\n\
[error 00:02:14.014] 🔌 macos-node [server::stdio] Failed to handle request Command not found: no-such-cmd in no-such-ext {\n  method: \"system.handleDeeplink\"\n}\n\
[warning 00:02:14.029] 💻 macos-app Failed to handle deeplink request\n\tURL: /raycast/no-such-ext/no-such-cmd\n\tUnderlying: [\n\
\t\tDomain: RaycastIPC.UnderlyingError<RaycastIPC.IPCErrorReason>\n\t\tDescription: Command not found: no-such-cmd in no-such-ext\n\t\tCode: 1\n\t]\n\
[info 00:02:21.990] 🔌 macos-node [tasks] Running task \"Sync org quicklinks and snippets\"... {\n  reason: \"trigger\"\n}\n";

    #[test]
    fn finds_deeplink_error_in_raycast_log() {
        let link = "raycast://extensions/raycast/no-such-ext/no-such-cmd";
        let e = find_error(LOG, link).unwrap();
        assert_eq!(e, "Command not found: no-such-cmd in no-such-ext");
        assert_eq!(explain(&e), "в Raycast нет такой команды: расширение удалено или в ссылке опечатка (Command not found: no-such-cmd in no-such-ext)");
        // та же ошибка с параметрами в ссылке - всё равно наша
        assert!(find_error(LOG, &format!("{link}?arguments=%7B%7D&launchType=background")).is_some());
        // другая команда упала в это же время - не наша ошибка
        assert_eq!(find_error(LOG, "raycast://extensions/raycast/window-management/left-half"), None);
        // в журнале ничего такого - нет ошибки
        assert_eq!(find_error("[info 00:00:01.003] 🔌 macos-node [tasks] Running task\n", link), None);
    }

    #[test]
    fn finds_bad_deeplink_without_launch() {
        let log = "[error 10:00:00.000] 🔌 macos-node [handler::system] Unknown deeplink action {\n  url: \"raycast://nope\"\n}\n";
        assert_eq!(find_error(log, "raycast://nope").as_deref(), Some("Unknown deeplink action"));
        assert_eq!(explain("Unknown deeplink action"), "Raycast не понял ссылку (Unknown deeplink action)");
        assert_eq!(find_error(log, "raycast://extensions/raycast/raycast/confetti"), None); // чужая ссылка
        // без url в подробностях - тоже наша: другой в эти секунды ссылок не слал
        let log = "[error 10:00:00.000] 🔌 macos-node [handler::system] Invalid JSON in deeplink arguments {\n  arguments: \"{\"\n}\n";
        assert_eq!(find_error(log, "raycast://extensions/a/b/c?arguments=%7B").as_deref(), Some("Invalid JSON in deeplink arguments"));
        // предупреждения (Ignoring unsupported deeplink launch type) - не ошибка
        assert_eq!(find_error("[warning 10:00:00.000] 🔌 macos-node [handler::system] Ignoring unsupported deeplink launch type {\n", "raycast://x/y"), None);
    }

    #[test]
    fn raycast_links() {
        assert_eq!(link("  raycast://extensions/raycast/system-actions/lock-screen \n").unwrap(), "raycast://extensions/raycast/system-actions/lock-screen");
        assert_eq!(link("RAYCAST://confetti").unwrap(), "RAYCAST://confetti");
        assert!(link("").unwrap_err().contains("не выбрана"));
        assert!(link("https://raycast.com").unwrap_err().contains("не ссылка Raycast"));
        assert_eq!(logged_path("raycast://extensions/raycast/x/y?arguments=%7B%7D"), "/raycast/x/y");
        assert_eq!(logged_path("raycast://confetti"), "");
    }
}
