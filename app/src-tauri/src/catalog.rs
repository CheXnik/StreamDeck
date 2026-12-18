// ================================================ // КАТАЛОГ ПЛАГИНОВ
// Плагины, которые ставятся прямо из окна (вкладка «Плагины» → «Каталог»), - JSON-список (../../sdk/PLUGINS.md,
// «Catalog»). Живёт в этом репозитории: plugins/catalog.json, файлы .deckling - в его Releases (решение человека 0.17.0;
// собирает его `deckling catalog`, npm run catalog в корне). Пока там только свои плагины (deckling.*), формат готов и
// к чужим: у каждой записи адрес файла, его размер и SHA-256, версия API и наименьшая версия программы.
// - Программа берёт каталог сама: через минуту после запуска, потом раз в сутки и по кнопке «Проверить» (решение
//   человека 0.17.0). Окно в сеть не ходит: оно получает готовый список (get_state, событие catalog).
// - Последний полученный каталог лежит рядом с config.json (catalog.json): без сети окно показывает его.
// - Поставить или обновить: скачать файл, сверить размер и SHA-256 с каталогом - и дальше как из файла (read_plugin →
//   окно установки с разрешениями → install_plugin). Обновление без новых разрешений окно ставит без вопроса.
// - Запись с ошибкой пропускается (в журнал), остальной каталог работает. У плагина может быть несколько записей
//   (версии для разных программ): берётся самая новая, что подходит этой программе и ОС.
// - DECKLING_CATALOG - другой адрес или файл каталога (проверка, свой каталог). Относительный url записи - от него.
use crate::diag;
use crate::net;
use crate::plugins::{self, AppRef, Os, PluginPermission, Text};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::cmp::Ordering;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use ts_rs::TS;
use url::Url;

/// Каталог по умолчанию: plugins/catalog.json в ветке main этого репозитория
pub const URL: &str = "https://raw.githubusercontent.com/CheXnik/StreamDeck/main/plugins/catalog.json";
/// Версия формата каталога, которую понимает программа (поле catalog)
pub const FORMAT: u64 = 1;

const FIRST: Duration = Duration::from_secs(60); // первая проверка после запуска
const EVERY: Duration = Duration::from_secs(24 * 3600); // дальше - раз в сутки
const RETRY: Duration = Duration::from_secs(3600); // не вышло (нет сети) - ещё раз через час, не каждую минуту
const TICK: Duration = Duration::from_secs(60); // часы проверяются раз в минуту: после сна Mac проверка догонит
const MAX_CATALOG: u64 = 2 << 20;
const MAX_ICON: usize = 64 << 10; // значок записи - картинкой прямо в каталоге (окно в сеть не ходит)
const FETCH_WAIT: Duration = Duration::from_secs(20);
const DOWNLOAD_WAIT: Duration = Duration::from_secs(120);

type R<T = ()> = Result<T, String>;

// ================================================ // ФОРМАТ
/// Запись каталога - уже проверенная (entry)
#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: String,
    pub name: Text,
    #[serde(default)]
    pub description: Option<Text>,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub homepage: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub icon: Option<String>, // data: URL
    pub version: String,
    pub api: u64,
    pub os: Vec<Os>,
    pub min_app: String,
    pub url: String,
    pub sha256: String,
    pub size: u64,
    #[serde(default)]
    pub app: Option<AppRef>,
    #[serde(default)]
    pub permissions: Vec<String>,
}

/// Каталог: годные записи и что пропущено (для журнала)
#[derive(Debug, Default)]
pub struct Parsed {
    pub entries: Vec<Entry>,
    pub skipped: Vec<String>,
}

fn parse_value(v: &Value) -> R<Parsed> {
    let format = v.get("catalog").and_then(Value::as_u64).ok_or("в каталоге нет поля catalog — это не каталог плагинов")?;
    if format > FORMAT {
        return Err(format!("каталог в формате {format}, а эта программа понимает {FORMAT}: нужна StreamDeck новее"));
    }
    let list = v.get("plugins").and_then(Value::as_array).ok_or("в каталоге нет списка plugins")?;
    let mut out = Parsed::default();
    for (i, e) in list.iter().enumerate() {
        match entry(e) {
            Ok(x) => out.entries.push(x),
            Err(err) => out.skipped.push(format!("plugins[{i}] ({}): {err}", e.get("id").and_then(Value::as_str).unwrap_or("?"))),
        }
    }
    Ok(out)
}

fn entry(v: &Value) -> R<Entry> {
    let mut e: Entry = serde_json::from_value(v.clone()).map_err(|e| e.to_string())?;
    if !plugins::is_plugin_id(&e.id) {
        return Err(format!("id «{}» — не id плагина", e.id));
    }
    if !plugins::is_semver(&e.version) || !plugins::is_semver(&e.min_app) {
        return Err("version и minApp — версии вида 1.2.3".into());
    }
    if e.os.is_empty() {
        return Err("пустой os".into());
    }
    if e.sha256.len() != 64 || !e.sha256.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("sha256 — 64 шестнадцатеричных знака".into());
    }
    e.sha256 = e.sha256.to_ascii_lowercase();
    if e.size == 0 || e.size > plugins::MAX_PACKAGE {
        return Err(format!("size — от 1 до {} байт", plugins::MAX_PACKAGE));
    }
    if e.url.trim().is_empty() {
        return Err("пустой url".into());
    }
    if let Some(p) = e.permissions.iter().find(|p| !plugins::is_permission(p)) {
        return Err(format!("непонятное разрешение «{p}»"));
    }
    // значок - только небольшая картинка data:; иначе запись без значка, а не ошибка
    if e.icon.as_ref().is_some_and(|i| !i.starts_with("data:image/") || i.len() > MAX_ICON * 4 / 3) {
        e.icon = None;
    }
    Ok(e)
}

// ================================================ // ЧТО ПОДХОДИТ
/// Почему запись не годится этой программе на этой ОС; None - годится
pub fn unfit(e: &Entry, os: Os, app: &str) -> Option<String> {
    if !e.os.contains(&os) {
        let list: Vec<&str> = e.os.iter().map(|o| o.name()).collect();
        return Some(format!("Только для {}", list.join(" и ")));
    }
    let need = match plugins::api_since(e.api) {
        Some(v) if plugins::semver_cmp(v, &e.min_app) == Ordering::Greater => v.to_string(),
        _ => e.min_app.clone(),
    };
    if e.api > plugins::API || plugins::semver_cmp(&need, app) == Ordering::Greater {
        return Some(format!("Нужна StreamDeck {need} или новее"));
    }
    None
}

/// По записи на плагин: самая новая из подходящих, а если подходящих нет - самая новая с тем, почему не подходит.
/// Порядок - как в каталоге (по первой записи плагина)
pub fn choose(entries: &[Entry], os: Os, app: &str) -> Vec<(Entry, Option<String>)> {
    let mut ids: Vec<&str> = vec![];
    for e in entries {
        if !ids.contains(&e.id.as_str()) {
            ids.push(&e.id);
        }
    }
    let newest = |list: Vec<&Entry>| list.into_iter().max_by(|a, b| plugins::semver_cmp(&a.version, &b.version)).cloned();
    ids.into_iter()
        .filter_map(|id| {
            let all: Vec<&Entry> = entries.iter().filter(|e| e.id == id).collect();
            let fit: Vec<&Entry> = all.iter().copied().filter(|e| unfit(e, os, app).is_none()).collect();
            match newest(fit) {
                Some(e) => Some((e, None)),
                None => newest(all).map(|e| {
                    let why = unfit(&e, os, app);
                    (e, why)
                }),
            }
        })
        .collect()
}

// ================================================ // ЧТО ВИДИТ ОКНО
#[derive(TS, Serialize, Clone, Debug, PartialEq, Default)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct CatalogState {
    #[ts(type = "number | null")] // в JSON - обычное число, не bigint
    pub checked: Option<u64>, // когда каталог получен в последний раз, мс с 1970; None - ни разу
    pub checking: bool,
    pub error: Option<String>, // последняя проверка не удалась: почему (каталог показывается прошлый)
    pub plugins: Vec<CatalogPlugin>,
}

#[derive(TS, Serialize, Clone, Debug, PartialEq)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct CatalogPlugin {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub author: Option<String>,
    pub homepage: Option<String>,
    pub color: Option<String>,
    pub icon: Option<String>,
    pub version: String,
    pub os: Vec<Os>,
    #[ts(type = "number")]
    pub size: u64,
    pub app: Option<String>,  // программа, с которой он работает
    pub app_missing: bool,    // её нет на этом компьютере
    pub permissions: Vec<PluginPermission>,
    pub installed: Option<String>, // какая версия стоит (не из папки разработки)
    pub update: bool,              // в каталоге новее установленной, и она здесь подходит
    pub problem: Option<String>,   // не ставится сюда: «Только для macOS», «Нужна StreamDeck 0.18.0 или новее»
}

fn plugin_info(e: &Entry, problem: Option<String>, os: Os) -> CatalogPlugin {
    let installed = plugins::installed_version(&e.id);
    let update = problem.is_none() && installed.as_deref().is_some_and(|v| plugins::semver_cmp(&e.version, v) == Ordering::Greater);
    CatalogPlugin {
        id: e.id.clone(),
        name: e.name.get().to_string(),
        description: e.description.as_ref().map(|t| t.get().to_string()).filter(|s| !s.is_empty()),
        author: e.author.clone(),
        homepage: e.homepage.clone(),
        color: e.color.clone(),
        icon: e.icon.clone(),
        version: e.version.clone(),
        os: e.os.clone(),
        size: e.size,
        app: e.app.as_ref().map(|a| a.name.clone()),
        app_missing: e.app.as_ref().is_some_and(|a| !plugins::app_found(a)),
        permissions: e.permissions.iter().map(|p| plugins::permission_text(e.app.as_ref(), p, os)).collect(),
        installed,
        update,
        problem,
    }
}

// ================================================ // ОТКУДА
#[derive(Debug, Clone, PartialEq)]
pub enum Source {
    Web(Url),
    File(PathBuf),
}

impl Source {
    /// Каталог по умолчанию или из DECKLING_CATALOG (адрес или путь к файлу)
    pub fn configured() -> Source {
        match std::env::var("DECKLING_CATALOG").ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) {
            Some(s) if s.starts_with("https://") || s.starts_with("http://") => match Url::parse(&s) {
                Ok(u) => Source::Web(u),
                Err(_) => Source::Web(Url::parse(URL).expect("URL каталога")),
            },
            Some(s) => Source::File(PathBuf::from(s.strip_prefix("file://").unwrap_or(&s))),
            None => Source::Web(Url::parse(URL).expect("URL каталога")),
        }
    }

    pub fn text(&self) -> String {
        match self {
            Source::Web(u) => u.to_string(),
            Source::File(p) => p.display().to_string(),
        }
    }

    /// Адрес файла записи: абсолютный https - как есть, иначе - от самого каталога
    pub fn resolve(&self, url: &str) -> R<Source> {
        let url = url.trim();
        if url.starts_with("https://") || url.starts_with("http://") {
            let u = Url::parse(url).map_err(|e| format!("неверный адрес {url}: {e}"))?;
            return Ok(Source::Web(u));
        }
        match self {
            Source::Web(base) => base.join(url).map(Source::Web).map_err(|e| format!("неверный адрес {url}: {e}")),
            Source::File(f) => Ok(Source::File(f.parent().unwrap_or(Path::new(".")).join(url.strip_prefix("file://").unwrap_or(url)))),
        }
    }
}

/// Только https; http - только к этому компьютеру (свой каталог для проверки)
fn web_allowed(u: &Url) -> R {
    match (u.scheme(), u.host_str()) {
        ("https", Some(_)) => Ok(()),
        ("http", Some("localhost" | "127.0.0.1")) => Ok(()),
        _ => Err(format!("каталог и плагины берутся только по https: {u}")),
    }
}

/// Прочитать каталог или файл плагина, не больше limit байт
fn fetch(src: &Source, limit: u64, wait: Duration) -> R<Vec<u8>> {
    match src {
        Source::File(p) => {
            let size = fs::metadata(p).map_err(|e| format!("нет файла {}: {e}", p.display()))?.len();
            if size > limit {
                return Err(format!("{} больше {} КБ", p.display(), limit >> 10));
            }
            fs::read(p).map_err(|e| format!("не прочитать {}: {e}", p.display()))
        }
        Source::Web(u) => {
            let r = net::request("GET", u, &[], None, wait, limit, &web_allowed).map_err(|e| match e {
                net::Fail::TooBig(_) => format!("ответ больше {limit} байт"),
                e => e.text(),
            })?;
            if !(200..300).contains(&r.status) {
                return Err(format!("сервер ответил {}", r.status)); // адрес - в журнале (check), окну он ни к чему
            }
            Ok(r.body)
        }
    }
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

// ================================================ // КАТАЛОГ В ПРОГРАММЕ
struct Inner {
    entries: Vec<Entry>,
    checked: Option<u64>,
    checking: bool,
    error: Option<String>,
    next_try: u64, // когда в следующий раз проверять по расписанию, мс с 1970
}

pub struct Catalog {
    source: Source,
    cache: PathBuf, // catalog.json рядом с config.json: последний полученный
    inner: Mutex<Inner>,
    notify: Box<dyn Fn(CatalogState) + Send + Sync>, // окну: событие catalog
}

impl Catalog {
    /// Каталог с последним сохранённым (если он из того же места)
    pub fn new(source: Source, cache: PathBuf, notify: Box<dyn Fn(CatalogState) + Send + Sync>) -> Arc<Catalog> {
        let mut inner = Inner { entries: vec![], checked: None, checking: false, error: None, next_try: 0 };
        if let Some(v) = fs::read(&cache).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()) {
            if v.get("source").and_then(Value::as_str) == Some(source.text().as_str()) {
                if let Some(Ok(p)) = v.get("catalog").map(parse_value) {
                    inner.entries = p.entries;
                    inner.checked = v.get("checked").and_then(Value::as_u64);
                }
            }
        }
        Arc::new(Catalog { source, cache, inner: Mutex::new(inner), notify })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Каталог для окна: по записи на плагин, с тем, что установлено здесь (считается каждый раз: ставят и удаляют)
    pub fn state(&self) -> CatalogState {
        let (entries, checked, checking, error) = {
            let i = self.lock();
            (i.entries.clone(), i.checked, i.checking, i.error.clone())
        };
        let os = Os::here();
        let plugins = choose(&entries, os, env!("CARGO_PKG_VERSION")).into_iter().map(|(e, why)| plugin_info(&e, why, os)).collect();
        CatalogState { checked, checking, error, plugins }
    }

    /// Окну - каталог заново (после установки и удаления меняется «установлен» и «обновить»)
    pub fn changed(&self) {
        (self.notify)(self.state());
    }

    /// Получить каталог сейчас (кнопка «Проверить», расписание). Ошибка - и в ответ, и в состояние
    pub fn check(&self) -> R {
        {
            let mut i = self.lock();
            if i.checking {
                return Ok(()); // уже идёт: её ответ придёт событием
            }
            i.checking = true;
        }
        self.changed();
        let r = fetch(&self.source, MAX_CATALOG, FETCH_WAIT).and_then(|bytes| {
            let v: Value = serde_json::from_slice(&bytes).map_err(|e| format!("каталог — не JSON: {e}"))?;
            Ok((parse_value(&v)?, v))
        });
        let now = now_ms();
        let out = {
            let mut i = self.lock();
            i.checking = false;
            match r {
                Ok((p, raw)) => {
                    for s in &p.skipped {
                        diag::warn("catalog", format!("entry skipped: {s}"));
                    }
                    let updates = choose(&p.entries, Os::here(), env!("CARGO_PKG_VERSION"))
                        .iter()
                        .filter(|(e, why)| why.is_none() && plugins::installed_version(&e.id).is_some_and(|v| plugins::semver_cmp(&e.version, &v) == Ordering::Greater))
                        .map(|(e, _)| format!("{} {}", e.id, e.version))
                        .collect::<Vec<_>>();
                    diag::info("catalog", format!("{} plugins from {}{}", p.entries.len(), self.source.text(),
                        if updates.is_empty() { String::new() } else { format!(", updates: {}", updates.join(", ")) }));
                    i.entries = p.entries;
                    i.checked = Some(now);
                    i.error = None;
                    i.next_try = now + EVERY.as_millis() as u64;
                    let saved = json!({ "checked": now, "source": self.source.text(), "catalog": raw });
                    if let Err(e) = crate::host::sys::write_atomic(&self.cache, &serde_json::to_vec_pretty(&saved).unwrap_or_default()) {
                        diag::warn("catalog", format!("cannot save {}: {e}", self.cache.display()));
                    }
                    Ok(())
                }
                Err(e) => {
                    // одна и та же ошибка подряд - в журнал один раз
                    if i.error.as_deref() != Some(e.as_str()) {
                        diag::warn("catalog", format!("{} not read: {e}", self.source.text()));
                    }
                    i.error = Some(e.clone());
                    i.next_try = now + RETRY.as_millis() as u64;
                    Err(format!("Каталог не получен: {e}"))
                }
            }
        };
        self.changed();
        out
    }

    /// Скачать плагин из каталога и сверить размер и SHA-256. Ответ - файл .deckling во временной папке: дальше его
    /// читает и ставит окно, как файл (read_plugin, install_plugin)
    pub fn download(&self, id: &str) -> R<PathBuf> {
        let entries = self.lock().entries.clone();
        let (e, why) = choose(&entries, Os::here(), env!("CARGO_PKG_VERSION"))
            .into_iter()
            .find(|(e, _)| e.id == id)
            .ok_or_else(|| format!("В каталоге нет плагина {id}"))?;
        if let Some(why) = why {
            return Err(format!("{}: {why}", e.name.get()));
        }
        let src = self.source.resolve(&e.url)?;
        diag::info("catalog", format!("downloading {} {} from {}", e.id, e.version, src.text()));
        let bytes = fetch(&src, e.size, DOWNLOAD_WAIT).map_err(|err| {
            diag::warn("catalog", format!("{} not downloaded: {err}", e.id));
            format!("{} не скачался: {err}", e.name.get())
        })?;
        verify(&e, &bytes).inspect_err(|err| diag::warn("catalog", format!("{} refused: {err}", e.id)))?;
        let dir = std::env::temp_dir().join("streamdeck-catalog");
        let _ = fs::remove_dir_all(&dir); // прошлые скачанные - больше не нужны
        fs::create_dir_all(&dir).map_err(|err| format!("не создать {}: {err}", dir.display()))?;
        let name = e.id.rsplit('.').next().unwrap_or("plugin");
        let file = dir.join(format!("{name}-{}.deckling", e.version));
        fs::write(&file, &bytes).map_err(|err| format!("не записать {}: {err}", file.display()))?;
        Ok(file)
    }

    /// Проверять по расписанию: через минуту после запуска, потом раз в сутки (не вышло - через час)
    pub fn spawn(self: &Arc<Self>) {
        let me = self.clone();
        let started = thread::Builder::new().name("catalog".into()).spawn(move || {
            thread::sleep(FIRST);
            loop {
                let due = me.lock().next_try <= now_ms();
                if due {
                    let _ = me.check();
                }
                thread::sleep(TICK);
            }
        });
        if let Err(e) = started {
            diag::warn("catalog", format!("no schedule: {e}"));
        }
    }
}

/// Скачанное - то самое, что в каталоге: размер и SHA-256
pub fn verify(e: &Entry, bytes: &[u8]) -> R {
    if bytes.len() as u64 != e.size {
        return Err(format!("{}: файл не того размера ({} байт вместо {}) — не ставлю", e.name.get(), bytes.len(), e.size));
    }
    let sha = sha256_hex(bytes);
    if sha != e.sha256 {
        return Err(format!("{}: контрольная сумма SHA-256 не совпала с каталогом — файл подменён или испорчен, не ставлю", e.name.get()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(id: &str, version: &str, api: u64, os: &[&str], min_app: &str) -> Value {
        json!({"id": id, "name": {"en": "Test", "ru": "Тест"}, "version": version, "api": api, "os": os, "minApp": min_app,
               "url": format!("{}-{version}.deckling", id.rsplit('.').next().unwrap()), "sha256": "a".repeat(64), "size": 10,
               "permissions": ["open:obsidian"], "app": {"name": "Obsidian", "bundleId": "md.obsidian"}})
    }

    #[test]
    fn reads_and_skips() {
        let v = json!({"catalog": 1, "plugins": [
            raw("deckling.obsidian", "1.1.0", 1, &["mac", "windows"], "0.16.0"),
            {"id": "Bad Id", "version": "1"},
            json!({"sha256": "xyz"}).as_object().map(|o| { let mut r = raw("deckling.x", "1.0.0", 1, &["mac"], "0.16.0"); r.as_object_mut().unwrap().extend(o.clone()); r }).unwrap(),
            json!({"icon": "https://example.com/big.png"}).as_object().map(|o| { let mut r = raw("deckling.y", "1.0.0", 1, &["mac"], "0.16.0"); r.as_object_mut().unwrap().extend(o.clone()); r }).unwrap(),
        ]});
        let p = parse_value(&v).unwrap();
        assert_eq!(p.entries.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), ["deckling.obsidian", "deckling.y"]);
        assert_eq!(p.skipped.len(), 2);
        assert!(p.skipped[1].contains("sha256"));
        assert_eq!(p.entries[1].icon, None); // значок не картинкой data: - без значка, но запись живёт
        assert!(parse_value(&json!({"catalog": 2, "plugins": []})).unwrap_err().contains("новее"));
        assert!(parse_value(&json!({"plugins": []})).unwrap_err().contains("не каталог"));
    }

    #[test]
    fn chooses_what_fits() {
        let e = |v: Value| entry(&v).unwrap();
        let list = vec![
            e(raw("deckling.a", "1.0.0", 1, &["mac", "windows"], "0.16.0")),
            e(raw("deckling.a", "2.0.0", 2, &["mac", "windows"], "0.17.0")),
            e(raw("deckling.a", "3.0.0", 3, &["mac", "windows"], "0.19.0")), // API новее программы
            e(raw("deckling.b", "1.0.0", 1, &["windows"], "0.16.0")),
            e(raw("deckling.c", "1.0.0", 2, &["mac"], "0.16.0")),            // minApp меньше, чем у API 2
        ];
        let at = |app: &str, os: Os| choose(&list, os, app).into_iter().map(|(e, why)| (e.id, e.version, why)).collect::<Vec<_>>();
        assert_eq!(at("0.17.0", Os::Mac), vec![
            ("deckling.a".into(), "2.0.0".into(), None),
            ("deckling.b".into(), "1.0.0".into(), Some("Только для Windows".into())),
            ("deckling.c".into(), "1.0.0".into(), None),
        ]);
        // старая программа: берёт то, что ей по силам, а что не по силам - с понятной причиной
        let old = at("0.16.0", Os::Mac);
        assert_eq!(old[0], ("deckling.a".into(), "1.0.0".into(), None));
        assert_eq!(old[2].2.as_deref(), Some("Нужна StreamDeck 0.17.0 или новее"));
        assert_eq!(unfit(&list[2], Os::Mac, "0.17.0").as_deref(), Some("Нужна StreamDeck 0.19.0 или новее"));
    }

    #[test]
    fn verifies_downloads() {
        let mut e = entry(&raw("deckling.a", "1.0.0", 1, &["mac"], "0.16.0")).unwrap();
        let bytes = b"0123456789";
        e.sha256 = sha256_hex(bytes);
        assert!(verify(&e, bytes).is_ok());
        assert!(verify(&e, b"0123456788").unwrap_err().contains("SHA-256"));
        assert!(verify(&e, b"012").unwrap_err().contains("размера"));
        assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    #[test]
    fn resolves_urls() {
        let web = Source::Web(Url::parse("https://raw.githubusercontent.com/o/r/main/plugins/catalog.json").unwrap());
        assert_eq!(web.resolve("obsidian-1.1.0.deckling").unwrap().text(), "https://raw.githubusercontent.com/o/r/main/plugins/obsidian-1.1.0.deckling");
        assert_eq!(web.resolve("https://github.com/o/r/releases/download/plugins/a.deckling").unwrap().text(),
            "https://github.com/o/r/releases/download/plugins/a.deckling");
        let file = Source::File(PathBuf::from("/tmp/cat/catalog.json"));
        assert_eq!(file.resolve("a-1.0.0.deckling").unwrap(), Source::File(PathBuf::from("/tmp/cat/a-1.0.0.deckling")));
        assert!(web_allowed(&Url::parse("http://example.com/x").unwrap()).is_err());
        assert!(web_allowed(&Url::parse("http://127.0.0.1:8080/x").unwrap()).is_ok());
    }

    /// Каталог этого репозитория (plugins/catalog.json, npm run catalog): программа читает его целиком, и он не отстал
    /// от исходников - у каждого своего плагина в каталоге та же версия, что в его manifest.json
    #[test]
    fn repo_catalog_is_current() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins");
        let v: Value = serde_json::from_slice(&fs::read(root.join("catalog.json")).expect("нет plugins/catalog.json: npm run catalog")).unwrap();
        let p = parse_value(&v).unwrap();
        assert!(p.skipped.is_empty(), "{:?}", p.skipped);
        for e in fs::read_dir(&root).unwrap().flatten().filter(|e| e.path().join("manifest.json").exists()) {
            let m: Value = serde_json::from_slice(&fs::read(e.path().join("manifest.json")).unwrap()).unwrap();
            let id = m["id"].as_str().unwrap();
            let newest = choose(&p.entries, Os::Mac, "99.0.0").into_iter().chain(choose(&p.entries, Os::Windows, "99.0.0")).find(|(x, _)| x.id == id);
            let (e, _) = newest.unwrap_or_else(|| panic!("{id} нет в каталоге: npm run catalog"));
            assert_eq!(e.version, m["version"].as_str().unwrap(), "{id}: в каталоге не та версия - npm run catalog");
            assert!(e.url.starts_with("https://") && e.icon.is_some(), "{id}");
        }
    }

    /// Весь путь с каталогом-файлом: получить, кэш, скачать с проверкой, испорченный файл - отказ
    #[test]
    fn local_catalog_end_to_end() {
        let dir = std::env::temp_dir().join(format!("sd-catalog-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let pkg = b"not really a zip, but the catalog only checks size and sha";
        fs::write(dir.join("a-1.0.0.deckling"), pkg).unwrap();
        let mut r = raw("deckling.a", "1.0.0", 1, &["mac", "windows"], "0.16.0");
        r["sha256"] = json!(sha256_hex(pkg));
        r["size"] = json!(pkg.len());
        fs::write(dir.join("catalog.json"), serde_json::to_vec(&json!({"catalog": 1, "plugins": [r]})).unwrap()).unwrap();
        let src = Source::File(dir.join("catalog.json"));
        let seen = Arc::new(Mutex::new(0));
        let s2 = seen.clone();
        let c = Catalog::new(src.clone(), dir.join("cache.json"), Box::new(move |_| *s2.lock().unwrap() += 1));
        assert!(c.state().plugins.is_empty());
        c.check().unwrap();
        let st = c.state();
        assert_eq!((st.plugins.len(), st.plugins[0].name.as_str(), st.checked.is_some()), (1, "Тест", true));
        assert!(*seen.lock().unwrap() >= 2); // «проверяю» и «готово»
        let file = c.download("deckling.a").unwrap();
        assert_eq!(fs::read(&file).unwrap(), pkg);
        // кэш: новая программа без сети видит прошлый каталог
        let again = Catalog::new(src, dir.join("cache.json"), Box::new(|_| {}));
        assert_eq!(again.state().plugins.len(), 1);
        // файл подменили - не ставим
        fs::write(dir.join("a-1.0.0.deckling"), b"not really a zip, but the catalog only checks size and shA").unwrap();
        assert!(c.download("deckling.a").unwrap_err().contains("SHA-256"));
        assert!(c.download("deckling.nope").unwrap_err().contains("нет плагина"));
        let _ = fs::remove_dir_all(&dir);
    }
}
