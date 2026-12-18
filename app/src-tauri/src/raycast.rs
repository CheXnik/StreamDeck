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
// - список команд для окна - из package.json установленных расширений (~/.config/raycast/extensions/<id>/),
//   встроенные окно знает само (RAYCAST в src/lib/raycast.ts).
// Каждую команду, запущенную извне, Raycast в первый раз подтверждает своим окном «Request to run …»: ответ
// «Always Run Command» он запоминает, дальше без вопроса. Обходить не нужно: это его защита от чужих ссылок.
use crate::diag;
use crate::state::{Hub, Level};
use serde::Serialize;
use ts_rs::TS;
use serde_json::Value;
use std::fs;
use std::io::{Cursor, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

/// Сколько следить за журналом Raycast после запуска. Если Raycast не был запущен, он сначала стартует (2-3 с)
const WATCH: Duration = Duration::from_secs(8);
const WATCH_EVERY: Duration = Duration::from_millis(500);
/// Больше этого из журнала за раз не читаем: нужны только строки после запуска
const WATCH_MAX: u64 = 512 * 1024;
/// Значок расширения в окне: сторона в пикселях (в списке он 20 px, на Retina - 40) и самый большой файл
const ICON_PX: u32 = 64;
const ICON_MAX_FILE: u64 = 4 * 1024 * 1024;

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

// ================================================ // СПИСОК КОМАНД ДЛЯ ОКНА
#[derive(TS, Serialize, Debug, PartialEq)]
#[ts(export, rename = "RaycastCatalog")]
#[serde(rename_all = "camelCase")]
pub struct Catalog {
    pub installed: bool,             // есть ли Raycast на этом компьютере
    pub extensions: Vec<Extension>,  // установленные из магазина, по названию
}

#[derive(TS, Serialize, Debug, PartialEq)]
#[ts(export, rename = "RaycastExtension")]
#[serde(rename_all = "camelCase")]
pub struct Extension {
    pub owner: String, // автор в ссылке: owner (организация), иначе author - как у самого Raycast
    pub name: String,
    pub title: String,
    pub icon: Option<String>, // data:image/png;base64,… 64×64
    pub commands: Vec<Cmd>,
}

#[derive(TS, Serialize, Debug, PartialEq)]
#[ts(export, rename = "RaycastCommand")]
#[serde(rename_all = "camelCase")]
pub struct Cmd {
    pub name: String,
    pub title: String,
    pub subtitle: String,
    pub description: String,
    pub mode: String, // view, no-view, menu-bar: в фоне (launchType=background) можно только no-view и menu-bar
    pub args: Vec<Arg>,
}

#[derive(TS, Serialize, Debug, PartialEq)]
#[ts(export, rename = "RaycastArg")]
#[serde(rename_all = "camelCase")]
pub struct Arg {
    pub name: String,
    pub placeholder: String,
    #[serde(rename = "type")]
    pub kind: String, // text, password, dropdown
    pub required: bool,
    pub options: Vec<(String, String)>, // dropdown: [название, значение]
}

/// Установленные расширения Raycast. async-команда окна: читает файлы и уменьшает значки
pub fn catalog() -> Catalog {
    let mut extensions = Vec::new();
    let dir = home().map(|h| h.join(".config/raycast/extensions"));
    for entry in dir.and_then(|d| fs::read_dir(d).ok()).into_iter().flatten().flatten() {
        let path = entry.path();
        let Ok(text) = fs::read_to_string(path.join("package.json")) else { continue };
        let Some(mut ext) = serde_json::from_str::<Value>(&text).ok().and_then(|v| extension(&v).map(|e| (e, v))) else {
            diag::debug("raycast", format!("no commands in {}", path.display()));
            continue;
        };
        ext.0.icon = icon(&path, &ext.1);
        extensions.push(ext.0);
    }
    extensions.sort_by_key(|e| e.title.to_lowercase());
    Catalog { installed: installed(), extensions }
}

/// Есть ли Raycast. Где его искать на Windows, не проверено - там ошибку покажет сам запуск
fn installed() -> bool {
    if !cfg!(target_os = "macos") {
        return true;
    }
    let mut places = vec![PathBuf::from("/Applications/Raycast.app")];
    places.extend(home().map(|h| h.join("Applications/Raycast.app")));
    places.iter().any(|p| p.exists())
}

fn text(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or("").trim().to_string()
}

/// Расширение из его package.json (манифест Raycast). Без команд - None
fn extension(v: &Value) -> Option<Extension> {
    let name = text(v, "name");
    let owner = Some(text(v, "owner")).filter(|o| !o.is_empty()).unwrap_or_else(|| text(v, "author"));
    if name.is_empty() || owner.is_empty() {
        return None;
    }
    let commands: Vec<Cmd> = v.get("commands")?.as_array()?.iter().filter_map(command).collect();
    if commands.is_empty() {
        return None;
    }
    let title = Some(text(v, "title")).filter(|t| !t.is_empty()).unwrap_or_else(|| name.clone());
    Some(Extension { owner, name, title, icon: None, commands })
}

fn command(c: &Value) -> Option<Cmd> {
    let name = text(c, "name");
    if name.is_empty() {
        return None;
    }
    let args = c.get("arguments").and_then(Value::as_array).map_or(Vec::new(), |a| a.iter().filter_map(argument).collect());
    Some(Cmd {
        title: Some(text(c, "title")).filter(|t| !t.is_empty()).unwrap_or_else(|| name.clone()),
        name,
        subtitle: text(c, "subtitle"),
        description: text(c, "description"),
        mode: Some(text(c, "mode")).filter(|m| !m.is_empty()).unwrap_or_else(|| "view".into()),
        args,
    })
}

fn argument(a: &Value) -> Option<Arg> {
    let name = text(a, "name");
    if name.is_empty() {
        return None;
    }
    let options = a.get("data").and_then(Value::as_array).map_or(Vec::new(), |d| {
        d.iter().map(|o| (text(o, "title"), text(o, "value"))).filter(|(_, v)| !v.is_empty()).collect()
    });
    Some(Arg {
        name,
        placeholder: text(a, "placeholder"),
        kind: Some(text(a, "type")).filter(|t| !t.is_empty()).unwrap_or_else(|| "text".into()),
        required: a.get("required").and_then(Value::as_bool).unwrap_or(false),
        options,
    })
}

/// Значок расширения (assets/<icon> из манифеста), уменьшенный до ICON_PX: оригиналы - 512×512, по 100+ КБ
fn icon(dir: &Path, v: &Value) -> Option<String> {
    let file = dir.join("assets").join(text(v, "icon"));
    if !file.is_file() || fs::metadata(&file).ok()?.len() > ICON_MAX_FILE {
        return None;
    }
    let png = thumb(&fs::read(&file).ok()?, ICON_PX)?;
    Some(format!("data:image/png;base64,{}", base64(&png)))
}

/// Уменьшить PNG, чтобы большая сторона была не больше size (меньше - как есть). Результат - PNG RGBA.
/// Усреднение по площади с яркостью, умноженной на прозрачность: иначе края на прозрачном фоне темнеют
fn thumb(bytes: &[u8], size: u32) -> Option<Vec<u8>> {
    let mut dec = png::Decoder::new(Cursor::new(bytes));
    dec.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = dec.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let (w, h) = (info.width as usize, info.height as usize);
    let ch = match info.color_type {
        png::ColorType::Grayscale => 1,
        png::ColorType::GrayscaleAlpha => 2,
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        png::ColorType::Indexed => return None, // normalize_to_color8 раскрывает палитру - сюда не попадём
    };
    if w == 0 || h == 0 {
        return None;
    }
    let rgba = |x: usize, y: usize| -> [f32; 4] {
        let p = &buf[y * info.line_size + x * ch..][..ch];
        match ch {
            1 => [p[0] as f32, p[0] as f32, p[0] as f32, 255.0],
            2 => [p[0] as f32, p[0] as f32, p[0] as f32, p[1] as f32],
            3 => [p[0] as f32, p[1] as f32, p[2] as f32, 255.0],
            _ => [p[0] as f32, p[1] as f32, p[2] as f32, p[3] as f32],
        }
    };
    let scale = (size as f64 / w.max(h) as f64).min(1.0);
    let tw = ((w as f64 * scale).round() as usize).max(1);
    let th = ((h as f64 * scale).round() as usize).max(1);
    let mut out = Vec::with_capacity(tw * th * 4);
    for ty in 0..th {
        let (y0, y1) = (ty * h / th, ((ty + 1) * h / th).max(ty * h / th + 1));
        for tx in 0..tw {
            let (x0, x1) = (tx * w / tw, ((tx + 1) * w / tw).max(tx * w / tw + 1));
            let mut s = [0f32; 4];
            for y in y0..y1 {
                for x in x0..x1 {
                    let [r, g, b, a] = rgba(x, y);
                    s[0] += r * a;
                    s[1] += g * a;
                    s[2] += b * a;
                    s[3] += a;
                }
            }
            let n = ((y1 - y0) * (x1 - x0)) as f32;
            let px = if s[3] > 0.0 { [s[0] / s[3], s[1] / s[3], s[2] / s[3], s[3] / n] } else { [0.0; 4] };
            out.extend(px.map(|v| v.round().clamp(0.0, 255.0) as u8));
        }
    }
    let mut png_out = Vec::new();
    let mut enc = png::Encoder::new(&mut png_out, tw as u32, th as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut wr = enc.write_header().ok()?;
    wr.write_image_data(&out).ok()?;
    wr.finish().ok()?;
    Some(png_out)
}

/// Base64 для data:-ссылки значка (свой крейт ради этого не тянем)
fn base64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            s.push(if i <= c.len() { T[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    s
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

    #[test]
    fn reads_extension_manifest() {
        let v: Value = serde_json::from_str(
            r#"{"name":"visual-studio-code","title":"Visual Studio Code","author":"thomas","icon":"icon.png",
                "commands":[{"name":"index","title":"Search Recent Projects","mode":"view"},
                            {"name":"open-new-window","title":"Open New Window","mode":"no-view","subtitle":"VS Code"},
                            {"title":"без имени - пропустить"},
                            {"name":"search","title":"Search","mode":"view","arguments":[
                                {"name":"query","placeholder":"Query","type":"text","required":true},
                                {"name":"kind","placeholder":"Kind","type":"dropdown","data":[{"title":"All","value":"all"},{"title":"Files","value":"files"}]}]}]}"#,
        )
        .unwrap();
        let e = extension(&v).unwrap();
        assert_eq!((e.owner.as_str(), e.name.as_str(), e.title.as_str()), ("thomas", "visual-studio-code", "Visual Studio Code"));
        assert_eq!(e.commands.len(), 3);
        assert_eq!((e.commands[1].mode.as_str(), e.commands[1].subtitle.as_str()), ("no-view", "VS Code"));
        let a = &e.commands[2].args;
        assert_eq!((a[0].name.as_str(), a[0].kind.as_str(), a[0].required), ("query", "text", true));
        assert_eq!(a[1].options, vec![("All".into(), "all".into()), ("Files".into(), "files".into())]);
        // организация в ссылке важнее автора, как у Raycast
        let v: Value = serde_json::from_str(r#"{"name":"x","author":"me","owner":"team","commands":[{"name":"c"}]}"#).unwrap();
        let e = extension(&v).unwrap();
        assert_eq!((e.owner.as_str(), e.title.as_str(), e.commands[0].title.as_str(), e.commands[0].mode.as_str()), ("team", "x", "c", "view"));
        // без команд (папка node_modules и прочее) - не расширение
        assert_eq!(extension(&serde_json::json!({"name":"x","author":"me","commands":[]})), None);
        assert_eq!(extension(&serde_json::json!({"name":"x","author":"me"})), None);
    }

    #[test]
    fn shrinks_icon() {
        // 4×2 RGB: левая половина красная, правая синяя -> 2×1 (сторона 2)
        let mut src = Vec::new();
        let mut enc = png::Encoder::new(&mut src, 4, 2);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        let mut w = enc.write_header().unwrap();
        let row = [255, 0, 0, 255, 0, 0, 0, 0, 255, 0, 0, 255];
        w.write_image_data(&[row, row].concat()).unwrap();
        w.finish().unwrap();
        let out = thumb(&src, 2).unwrap();
        let mut r = png::Decoder::new(Cursor::new(out)).read_info().unwrap();
        let mut buf = vec![0; r.output_buffer_size().unwrap()];
        let info = r.next_frame(&mut buf).unwrap();
        assert_eq!((info.width, info.height, info.color_type), (2, 1, png::ColorType::Rgba));
        assert_eq!(buf, [255, 0, 0, 255, 0, 0, 255, 255]);
        // маленький не увеличивается; не PNG - нет значка
        let same = thumb(&src, 64).unwrap();
        let r = png::Decoder::new(Cursor::new(same)).read_info().unwrap();
        assert_eq!((r.info().width, r.info().height), (4, 2));
        assert_eq!(thumb(b"not a png", 64), None);
    }

    // Настоящие расширения этого компьютера: cargo test real_raycast -- --ignored --nocapture
    #[test]
    #[ignore]
    fn real_raycast() {
        let t = Instant::now();
        let c = catalog();
        println!("Raycast установлен: {}, {} мс", c.installed, t.elapsed().as_millis());
        for e in &c.extensions {
            let icon = e.icon.as_ref().map_or(0, |i| i.len());
            println!("{} ({}/{}), значок {icon} байт", e.title, e.owner, e.name);
            for m in &e.commands {
                println!("    raycast://extensions/{}/{}/{}  {} [{}] {:?}", e.owner, e.name, m.name, m.title, m.mode,
                    m.args.iter().map(|a| a.name.as_str()).collect::<Vec<_>>());
            }
        }
        // что получит окно (list_raycast) - одной строкой
        println!("JSON {}", serde_json::to_string(&c).unwrap());
    }

    #[test]
    fn base64_like_everyone() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
        assert_eq!(base64(&[0xff, 0xfe]), "//4=");
    }
}
