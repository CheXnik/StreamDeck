// ================================================ // ЧТО ПРОЦЕСС ПЛАГИНА ДЕЛАЕТ С СИСТЕМОЙ
// Вызовы sd (../../../sdk/PLUGINS.md, «The sd object»), которые хост выполняет сам: файлы, сеть, AppleScript, команды,
// хранилище, секреты, токены, - и проверка разрешений для них и для sd.do. Здесь нет QuickJS: на вход - аргументы
// JSON, на выход - ответ или ошибка SdError (код и текст для человека). Медленное (сеть, команды, Связка ключей)
// mod.rs выполняет в своих потоках, ответ приходит в главный цикл.
use crate::config::Action;
use crate::net;
use crate::plugin_host::Grant;
use crate::plugins::{self, Manifest, Os, Roots, Step};
use serde_json::{json, Map, Value};
use std::fs;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant, UNIX_EPOCH};
use url::Url;

// пределы (PLUGINS.md, «Limits»)
const FETCH_WAIT: u64 = 10_000;
const FETCH_MAX_WAIT: u64 = 30_000;
const FETCH_MAX: u64 = 10 << 20;
const SHELL_WAIT: u64 = 10_000;
const SHELL_MAX_WAIT: u64 = 60_000;
const SHELL_MAX: usize = 1 << 20;
const STORAGE_MAX: usize = 1 << 20;
const READ_MAX: u64 = 20 << 20; // файл больше в память процесса (64 МБ) не читаем

/// Почему вызов sd не удался: code - как SdErrorCode в api.ts, message - для человека
#[derive(Debug, Clone, PartialEq)]
pub struct SdErr {
    pub code: &'static str,
    pub message: String,
}

impl SdErr {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        SdErr { code, message: message.into() }
    }
    pub fn permission(m: impl Into<String>) -> Self {
        SdErr::new("permission", m)
    }
    pub fn failed(m: impl Into<String>) -> Self {
        SdErr::new("failed", m)
    }
}

pub type Res<T> = Result<T, SdErr>;

/// Ответ вызова: JSON, байты (readBytes) или ответ сервера (fetch: заголовки и байты тела)
#[derive(Debug)]
pub enum OpOut {
    Json(Value),
    Bytes(Vec<u8>),
    Fetch(net::Reply),
}

// ================================================ // РАЗРЕШЕНИЯ
/// Что плагину можно: манифест, выбранные человеком папки и файлы (grants), свои папки
#[derive(Debug, Clone)]
pub struct Access {
    pub manifest: Manifest,
    pub grants: Vec<Grant>,
    pub roots: Roots,
    pub data: PathBuf,   // sd.paths.data: читать и писать
    pub plugin: PathBuf, // sd.paths.plugin: только читать
    pub os: Os,
}

/// Настоящий путь: ссылки раскрыты. Файла ещё нет - раскрывается ближайшая существующая папка, остальное дописывается.
/// None - путь не абсолютный или в нём есть «..»
pub fn real(p: &Path) -> Option<PathBuf> {
    if !p.is_absolute() || p.components().any(|c| matches!(c, Component::ParentDir)) {
        return None;
    }
    let mut rest = vec![];
    let mut cur = p.to_path_buf();
    loop {
        if let Ok(mut c) = fs::canonicalize(&cur) {
            for r in rest.iter().rev() {
                c.push(r);
            }
            return Some(c);
        }
        rest.push(cur.file_name()?.to_owned());
        if !cur.pop() {
            return None;
        }
    }
}

fn under(path: &Path, base: &Path) -> bool {
    real(base).is_some_and(|b| path.starts_with(b))
}

impl Access {
    fn fs_perms(&self, write: bool) -> Vec<PathBuf> {
        self.manifest
            .permissions
            .iter()
            .filter_map(|p| plugins::fs_permission(p))
            .filter(|(w, ..)| *w || !write)
            .map(|(_, root, parts)| self.roots.path(root, &parts))
            .collect()
    }

    /// Можно ли читать (write - и писать) по этому пути. Ответ - настоящий путь
    pub fn path(&self, p: &str, write: bool) -> Res<PathBuf> {
        let raw = PathBuf::from(p);
        let path = real(&raw).ok_or_else(|| SdErr::permission(format!("путь должен быть полным, без «..»: {p}")))?;
        let mut bases = vec![self.data.clone()];
        if !write {
            bases.push(self.plugin.clone());
        }
        bases.extend(self.grants.iter().filter(|g| g.write || !write).map(|g| PathBuf::from(&g.path)));
        bases.extend(self.fs_perms(write));
        if bases.iter().any(|b| under(&path, b)) {
            Ok(path)
        } else {
            let what = if write { "менять" } else { "читать" };
            Err(SdErr::permission(format!("плагину не разрешено {what} {p}")))
        }
    }

    /// sd.fetch: https к хостам из net:, http - только localhost и 127.0.0.1. net:хост:порт - только этот порт
    pub fn net(&self, u: &Url) -> Result<(), String> {
        let host = u.host_str().unwrap_or("").trim_start_matches('[').trim_end_matches(']').to_lowercase();
        let local = host == "localhost" || host == "127.0.0.1";
        if !(u.scheme() == "https" || u.scheme() == "http" && local) {
            return Err(format!("плагину можно только https (http — только к localhost): {u}"));
        }
        let port = u.port();
        let ok = self.manifest.permissions.iter().filter_map(|p| p.strip_prefix("net:")).any(|p| match p.rsplit_once(':') {
            Some((h, pp)) => pp.parse::<u16>().ok() == u.port_or_known_default() && plugins::net_covers(h, &host),
            None => port.is_none() && plugins::net_covers(p, &host),
        });
        if ok { Ok(()) } else { Err(format!("плагину не разрешено обращаться к {}", u.host_str().unwrap_or("?"))) }
    }

    /// sd.do: встроенное действие по разрешениям, как шаг шаблона. Действия только для macOS на Windows - unsupported
    pub fn action(&self, a: &Action) -> Res<()> {
        if self.os == Os::Windows && matches!(a, Action::Lang { .. } | Action::Raycast { .. }) {
            return Err(SdErr::new("unsupported", format!("«{}» есть только на macOS", a.describe())));
        }
        let picked: Vec<PathBuf> = self.grants.iter().map(|g| PathBuf::from(&g.path)).collect();
        plugins::allowed(&Step::Builtin(a.clone()), &self.manifest, &picked, &self.roots).map_err(SdErr::permission)
    }

    /// sd.applescript: программа из разрешения applescript:, в скрипте нет запретных слов. Ответ - имя программы
    pub fn applescript(&self, app: &str, script: &str) -> Res<String> {
        if self.os != Os::Mac {
            return Err(SdErr::new("unsupported", "AppleScript есть только на macOS"));
        }
        let program = self.manifest.program(app);
        if !self.manifest.permissions.iter().any(|p| p == &format!("applescript:{app}")) {
            return Err(SdErr::permission(format!("плагину не разрешено управлять {program} (нет разрешения applescript:{app})")));
        }
        if let Some(p) = plugins::applescript_problem(script) {
            return Err(SdErr::permission(format!("AppleScript не выполнен: {p}")));
        }
        Ok(program)
    }

    pub fn shell(&self) -> Res<()> {
        if self.manifest.permissions.iter().any(|p| p == "shell") {
            Ok(())
        } else {
            Err(SdErr::permission("плагину не разрешено выполнять команды (нет разрешения shell)"))
        }
    }
}

// ================================================ // ФАЙЛЫ
fn io_err(p: &str, e: std::io::Error) -> SdErr {
    match e.kind() {
        std::io::ErrorKind::NotFound => SdErr::new("not-found", format!("нет такого файла: {p}")),
        std::io::ErrorKind::PermissionDenied => SdErr::permission(format!("система не даёт доступа к {p}")),
        _ => SdErr::failed(format!("{p}: {e}")),
    }
}

fn read_limited(p: &str, path: &Path) -> Res<Vec<u8>> {
    let f = fs::File::open(path).map_err(|e| io_err(p, e))?;
    let mut data = vec![];
    f.take(READ_MAX + 1).read_to_end(&mut data).map_err(|e| io_err(p, e))?;
    if data.len() as u64 > READ_MAX {
        return Err(SdErr::failed(format!("{p}: файл больше {} МБ", READ_MAX >> 20)));
    }
    Ok(data)
}

/// Записать файл целиком: сначала рядом, потом заменить - половины файла не бывает
pub fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let name = path.file_name().map_or("file".into(), |n| n.to_string_lossy().into_owned());
    let tmp = path.with_file_name(format!(".{name}.{}.tmp", std::process::id()));
    fs::write(&tmp, data)?;
    fs::rename(&tmp, path).inspect_err(|_| drop(fs::remove_file(&tmp)))
}

/// sd.fs.*: {fn, path, text?}
pub fn fs_op(a: &Access, args: &Value) -> Res<OpOut> {
    let f = args["fn"].as_str().unwrap_or("");
    let p = args["path"].as_str().unwrap_or("");
    let write = matches!(f, "writeText" | "appendText" | "mkdir");
    let path = a.path(p, write)?;
    let text = || args["text"].as_str().unwrap_or("").to_string();
    Ok(match f {
        "readText" => OpOut::Json(Value::String(String::from_utf8_lossy(&read_limited(p, &path)?).into_owned())),
        "readBytes" => OpOut::Bytes(read_limited(p, &path)?),
        "writeText" => {
            write_atomic(&path, text().as_bytes()).map_err(|e| io_err(p, e))?;
            OpOut::Json(Value::Null)
        }
        "appendText" => {
            if let Some(dir) = path.parent() {
                fs::create_dir_all(dir).map_err(|e| io_err(p, e))?;
            }
            let mut file = fs::OpenOptions::new().create(true).append(true).open(&path).map_err(|e| io_err(p, e))?;
            file.write_all(text().as_bytes()).map_err(|e| io_err(p, e))?;
            OpOut::Json(Value::Null)
        }
        "list" => {
            let mut out = vec![];
            for e in fs::read_dir(&path).map_err(|e| io_err(p, e))?.flatten() {
                let kind = match fs::metadata(e.path()) {
                    Ok(m) if m.is_dir() => "dir",
                    Ok(_) => "file",
                    Err(_) => continue,
                };
                out.push(json!({"name": e.file_name().to_string_lossy(), "kind": kind}));
            }
            out.sort_by(|x, y| x["name"].as_str().cmp(&y["name"].as_str()));
            OpOut::Json(Value::Array(out))
        }
        "stat" => match fs::metadata(&path) {
            Ok(m) => {
                let modified = m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as u64);
                OpOut::Json(json!({"kind": if m.is_dir() { "dir" } else { "file" }, "size": m.len(), "modified": modified}))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => OpOut::Json(Value::Null),
            Err(e) => return Err(io_err(p, e)),
        },
        "mkdir" => {
            fs::create_dir_all(&path).map_err(|e| io_err(p, e))?;
            OpOut::Json(Value::Null)
        }
        _ => return Err(SdErr::failed(format!("нет такого sd.fs.{f}"))),
    })
}

// ================================================ // СЕТЬ
/// sd.fetch: {url, method?, headers?, body?, timeout?} и тело байтами (Uint8Array)
pub fn fetch(a: &Access, args: &Value, bytes: Option<Vec<u8>>) -> Res<OpOut> {
    let raw = args["url"].as_str().unwrap_or("");
    let url = Url::parse(raw).map_err(|e| SdErr::failed(format!("неверный адрес {raw}: {e}")))?;
    a.net(&url).map_err(SdErr::permission)?;
    let method = args["method"].as_str().unwrap_or("GET");
    let headers: Vec<(String, String)> = args["headers"]
        .as_object()
        .map(|h| h.iter().map(|(k, v)| (k.clone(), v.as_str().map_or_else(|| v.to_string(), str::to_string))).collect())
        .unwrap_or_default();
    let body = bytes.or_else(|| args["body"].as_str().map(|s| s.as_bytes().to_vec()));
    let wait = args["timeout"].as_u64().unwrap_or(FETCH_WAIT).clamp(1, FETCH_MAX_WAIT);
    let allowed = |u: &Url| a.net(u);
    net::request(method, &url, &headers, body, Duration::from_millis(wait), FETCH_MAX, &allowed).map(OpOut::Fetch).map_err(|e| match e {
        net::Fail::Timeout => SdErr::new("timeout", format!("{} не ответил за {} с", url.host_str().unwrap_or("сервер"), wait / 1000)),
        net::Fail::Network(_) => SdErr::new("network", e.text()),
        net::Fail::Refused(m) => SdErr::permission(m),
        e => SdErr::failed(e.text()),
    })
}

// ================================================ // КОМАНДЫ
/// sd.shell: {command, timeout?} -> {code, stdout, stderr}. Вывод - до 1 МБ каждого
pub fn shell(command: &str, timeout: Option<u64>) -> Res<OpOut> {
    let wait = Duration::from_millis(timeout.unwrap_or(SHELL_WAIT).clamp(1, SHELL_MAX_WAIT));
    let mut c = crate::actions::shell(&crate::actions::straight_quotes(command));
    c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = c.spawn().map_err(|e| SdErr::failed(format!("команда не запустилась: {e}")))?;
    let grab = |r: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut out = vec![];
            if let Some(r) = r {
                let _ = r.take(SHELL_MAX as u64).read_to_end(&mut out);
            }
            String::from_utf8_lossy(&out).into_owned()
        })
    };
    let out = grab(child.stdout.take().map(|s| Box::new(s) as Box<dyn Read + Send>));
    let err = grab(child.stderr.take().map(|s| Box::new(s) as Box<dyn Read + Send>));
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if start.elapsed() < wait => std::thread::sleep(Duration::from_millis(10)),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(SdErr::new("timeout", format!("команда не закончилась за {} с", wait.as_secs())));
            }
            Err(e) => return Err(SdErr::failed(format!("команда: {e}"))),
        }
    };
    Ok(OpOut::Json(json!({
        "code": status.code().unwrap_or(-1),
        "stdout": out.join().unwrap_or_default(),
        "stderr": err.join().unwrap_or_default(),
    })))
}

// ================================================ // ХРАНИЛИЩЕ
/// sd.storage: JSON-файл storage.json в папке данных плагина, до 1 МБ. Читается при первом вызове
pub struct Storage {
    path: PathBuf,
    map: Option<Map<String, Value>>,
}

impl Storage {
    pub fn new(data: &Path) -> Self {
        Storage { path: data.join("storage.json"), map: None }
    }

    fn map(&mut self) -> &mut Map<String, Value> {
        let path = &self.path;
        self.map.get_or_insert_with(|| fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default())
    }

    /// {fn: get|set|delete|keys, key, value}
    pub fn op(&mut self, args: &Value) -> Res<Value> {
        let key = args["key"].as_str().unwrap_or("").to_string();
        match args["fn"].as_str().unwrap_or("") {
            "get" => Ok(self.map().get(&key).cloned().unwrap_or(Value::Null)),
            "keys" => Ok(Value::Array(self.map().keys().cloned().map(Value::String).collect())),
            f @ ("set" | "delete") => {
                let mut next = self.map().clone();
                if f == "set" {
                    next.insert(key, args.get("value").cloned().unwrap_or(Value::Null));
                } else if next.remove(&key).is_none() {
                    return Ok(Value::Null);
                }
                let bytes = serde_json::to_vec(&next).map_err(|e| SdErr::failed(e.to_string()))?;
                if bytes.len() > STORAGE_MAX {
                    return Err(SdErr::failed(format!("хранилище плагина больше {} МБ", STORAGE_MAX >> 20)));
                }
                write_atomic(&self.path, &bytes).map_err(|e| SdErr::failed(format!("хранилище не записалось: {e}")))?;
                self.map = Some(next);
                Ok(Value::Null)
            }
            f => Err(SdErr::failed(format!("нет такого sd.storage.{f}"))),
        }
    }
}

// ================================================ // КАРТИНКИ СОСТОЯНИЯ
pub const IMAGE_MAX: usize = 256 << 10;

/// image в setState: data: URL (PNG, JPEG, SVG) до 256 КБ или путь в пакете - тогда он становится data: URL
pub fn state_image(plugin_dir: &Path, image: &str) -> Result<String, String> {
    if let Some(rest) = image.strip_prefix("data:") {
        let ok = ["image/png;base64,", "image/jpeg;base64,", "image/svg+xml;base64,", "image/svg+xml,", "image/svg+xml;utf8,"];
        if !ok.iter().any(|p| rest.starts_with(p)) {
            return Err("картинка — только PNG, JPEG или SVG".into());
        }
        if image.len() > IMAGE_MAX * 4 / 3 + 64 {
            return Err(format!("картинка больше {} КБ", IMAGE_MAX >> 10));
        }
        return Ok(image.to_string());
    }
    if !plugins::archive_path_ok(image) {
        return Err(format!("картинка: нет такого файла в пакете ({image})"));
    }
    let kind = match image.rsplit('.').next().map(str::to_lowercase).as_deref() {
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("svg") => "image/svg+xml",
        _ => return Err("картинка — только .png, .jpg или .svg".into()),
    };
    let bytes = fs::read(plugin_dir.join(image)).map_err(|_| format!("картинка: нет такого файла в пакете ({image})"))?;
    if bytes.len() > IMAGE_MAX {
        return Err(format!("картинка больше {} КБ", IMAGE_MAX >> 10));
    }
    Ok(format!("data:{kind};base64,{}", plugins::base64(&bytes)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn access(dir: &Path, perms: Value, grants: Vec<Grant>) -> Access {
        let m = json!({"id": "x.y", "name": "X", "version": "1.0.0", "api": 1, "os": ["mac", "windows"], "icon": "i.svg",
            "app": {"name": "Spotify", "bundleId": "com.spotify.client"}, "permissions": perms,
            "actions": [{"id": "a", "name": "A", "run": [{"type": "ledsAuto"}]}]});
        Access {
            manifest: serde_json::from_value(m).unwrap(),
            grants,
            roots: Roots { home: dir.join("home"), app_data: dir.join("appdata"), documents: dir.join("docs") },
            data: dir.join("data"),
            plugin: dir.join("plugin"),
            os: Os::Mac,
        }
    }

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("streamdeck-sys-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        fs::canonicalize(d).unwrap()
    }

    #[test]
    fn files_only_where_allowed() {
        let d = tmp("files");
        for p in ["data", "plugin", "vault", "appdata/obsidian", "other"] {
            fs::create_dir_all(d.join(p)).unwrap();
        }
        fs::write(d.join("appdata/obsidian/obsidian.json"), "{}").unwrap();
        fs::write(d.join("plugin/x.txt"), "x").unwrap();
        let a = access(&d, json!(["fs.read:{appData}/obsidian/obsidian.json"]), vec![Grant { path: d.join("vault").display().to_string(), write: true }]);
        let s = |p: &Path| p.display().to_string();
        let call = |f: &str, p: &Path, text: &str| fs_op(&a, &json!({"fn": f, "path": s(p), "text": text}));
        // своя папка, выбранная человеком папка - писать можно
        assert!(call("appendText", &d.join("data/n/1.md"), "a").is_ok());
        assert!(call("appendText", &d.join("vault/Daily/2026-12-18.md"), "- x\n").is_ok());
        assert!(call("appendText", &d.join("vault/Daily/2026-12-18.md"), "- y\n").is_ok());
        assert!(matches!(call("readText", &d.join("vault/Daily/2026-12-18.md"), ""), Ok(OpOut::Json(Value::String(t))) if t == "- x\n- y\n"));
        // пакет и fs.read: - только читать
        assert!(call("readText", &d.join("plugin/x.txt"), "").is_ok());
        assert_eq!(call("writeText", &d.join("plugin/x.txt"), "y").unwrap_err().code, "permission");
        assert!(call("readText", &d.join("appdata/obsidian/obsidian.json"), "").is_ok());
        assert_eq!(call("readText", &d.join("appdata/obsidian/other.json"), "").unwrap_err().code, "permission");
        // чужое и «..» - нельзя, ссылка наружу - тоже
        assert_eq!(call("readText", &d.join("other/x"), "").unwrap_err().code, "permission");
        assert_eq!(call("readText", &d.join("vault/../other/x"), "").unwrap_err().code, "permission");
        assert_eq!(fs_op(&a, &json!({"fn": "readText", "path": "vault/x"})).unwrap_err().code, "permission");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(d.join("other"), d.join("vault/out")).unwrap();
            assert_eq!(call("writeText", &d.join("vault/out/x"), "y").unwrap_err().code, "permission");
        }
        // Windows: вместо ссылки - junction, его делает любой пользователь (mklink не понимает \\?\ в начале пути)
        #[cfg(windows)]
        {
            let plain = |p: PathBuf| s(&p).trim_start_matches(r"\\?\").to_string();
            let made = std::process::Command::new("cmd").args(["/C", "mklink", "/J"]).args([plain(d.join("vault").join("out")), plain(d.join("other"))]).output().unwrap();
            assert!(made.status.success(), "{made:?}");
            assert_eq!(call("writeText", &d.join("vault/out/x"), "y").unwrap_err().code, "permission");
        }
        // нет файла - not-found, stat - null
        assert_eq!(call("readText", &d.join("vault/none.md"), "").unwrap_err().code, "not-found");
        assert!(matches!(call("stat", &d.join("vault/none.md"), ""), Ok(OpOut::Json(Value::Null))));
        assert!(matches!(call("list", &d.join("vault"), ""), Ok(OpOut::Json(Value::Array(l))) if l.len() == 2));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn net_permissions() {
        let d = tmp("net");
        let a = access(&d, json!(["net:api.spotify.com", "net:*.scdn.co", "net:localhost:8080"]), vec![]);
        let ok = |u: &str| a.net(&Url::parse(u).unwrap()).is_ok();
        assert!(ok("https://api.spotify.com/v1/me"));
        assert!(!ok("http://api.spotify.com/v1/me"));
        assert!(!ok("https://api.spotify.com:8443/v1/me"));
        assert!(ok("https://i.scdn.co/image/x"));
        assert!(!ok("https://scdn.co/x"));
        assert!(!ok("https://evil.com/?api.spotify.com"));
        assert!(ok("http://localhost:8080/x"));
        assert!(!ok("http://localhost:9090/x"));
    }

    #[test]
    fn do_and_applescript_permissions() {
        let d = tmp("do");
        let a = access(&d, json!(["applescript:com.spotify.client", "open:spotify"]), vec![]);
        let act = |v: Value| serde_json::from_value::<Action>(v).unwrap();
        assert!(a.action(&act(json!({"type": "media", "key": "next"}))).is_ok());
        assert!(a.action(&act(json!({"type": "open", "target": "spotify:track:x"}))).is_ok());
        assert_eq!(a.action(&act(json!({"type": "hotkey", "keys": "cmd+q"}))).unwrap_err().code, "permission");
        assert_eq!(a.action(&act(json!({"type": "run", "command": "ls"}))).unwrap_err().code, "permission");
        assert_eq!(a.action(&act(json!({"type": "open", "target": "Safari"}))).unwrap_err().code, "permission");
        assert_eq!(a.applescript("com.spotify.client", "name of current track").unwrap(), "Spotify");
        assert_eq!(a.applescript("com.apple.Terminal", "do script \"ls\"").unwrap_err().code, "permission");
        assert_eq!(a.applescript("com.spotify.client", "do shell script \"ls\"").unwrap_err().code, "permission");
        assert_eq!(a.shell().unwrap_err().code, "permission");
        let win = Access { os: Os::Windows, ..a };
        assert_eq!(win.action(&act(json!({"type": "lang", "to": "next"}))).unwrap_err().code, "unsupported");
        assert_eq!(win.applescript("com.spotify.client", "playpause").unwrap_err().code, "unsupported");
    }

    #[test]
    fn storage_keeps_json() {
        let d = tmp("storage");
        let mut s = Storage::new(&d);
        assert_eq!(s.op(&json!({"fn": "get", "key": "a"})).unwrap(), Value::Null);
        s.op(&json!({"fn": "set", "key": "a", "value": {"n": 1}})).unwrap();
        s.op(&json!({"fn": "set", "key": "b", "value": [1, 2]})).unwrap();
        s.op(&json!({"fn": "delete", "key": "b"})).unwrap();
        let mut again = Storage::new(&d);
        assert_eq!(again.op(&json!({"fn": "get", "key": "a"})).unwrap(), json!({"n": 1}));
        assert_eq!(again.op(&json!({"fn": "keys"})).unwrap(), json!(["a"]));
        let big = "x".repeat(STORAGE_MAX);
        assert!(again.op(&json!({"fn": "set", "key": "c", "value": big})).unwrap_err().message.contains("больше 1 МБ"));
    }

    #[test]
    fn shell_output_and_timeout() {
        let r = shell("echo hi", None).unwrap();
        let OpOut::Json(v) = r else { panic!() };
        assert_eq!((v["code"].as_i64(), v["stdout"].as_str().map(str::trim)), (Some(0), Some("hi")));
        #[cfg(unix)]
        assert_eq!(shell("sleep 5", Some(200)).unwrap_err().code, "timeout");
    }

    #[test]
    fn state_images() {
        let d = tmp("img");
        fs::create_dir_all(d.join("images")).unwrap();
        fs::write(d.join("images/on.svg"), "<svg/>").unwrap();
        assert_eq!(state_image(&d, "images/on.svg").unwrap(), "data:image/svg+xml;base64,PHN2Zy8+");
        assert!(state_image(&d, "../x.svg").is_err());
        assert!(state_image(&d, "data:text/html,x").is_err());
        assert!(state_image(&d, "data:image/png;base64,AAAA").is_ok());
        assert!(state_image(&d, &format!("data:image/png;base64,{}", "A".repeat(IMAGE_MAX * 2))).is_err());
    }
}
