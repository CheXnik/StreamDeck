// ================================================ // ПЛАГИНЫ DECKLING
// Плагин - файл .deckling: zip с manifest.json, значком и (с 0.15.0) кодом. Как он устроен и что ему можно -
// ../../sdk/PLUGINS.md (главный источник правды, по-английски); здесь - то, что делает программа:
// - проверяет манифест: по схеме (../../sdk/manifest.schema.json - тест ниже сверяет их) и правилам сверх неё
//   («Checks beyond the schema»), ошибки - по-русски, для человека;
// - ставит, обновляет и удаляет: распаковывает в <папка настроек>/plugins/<id>/, старое заменяется целиком;
// - выполняет шаблоны: подставляет {{поле}} с экранированием по месту (ссылка, команда оболочки, AppleScript,
//   значение целиком) и проверяет каждый шаг по разрешениям плагина.
// Код плагинов (plugin.js) выполняет свой процесс с QuickJS (с 0.15.0): plugin_host.rs - сторона программы,
// host/ - сам процесс. Здесь для него - только решение, что действие выполняется кодом (Plan::Code).
//
// Установленные плагины - в памяти программы (REGISTRY): их читает поток действий и описания действий в журнале.
// Включён ли плагин и его общие настройки - в config.json (раздел plugins), их правит окно.
// С 0.16.0 там же - плагины из папок разработки (режим разработчика, dev.rs): без установки, прямо из папки, и важнее
// установленного с тем же id, пока папка подключена.
use crate::config::{self, Action, Config};
use serde::de::{self, Deserializer, MapAccess, Visitor};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, RwLock};
use ts_rs::TS;

/// Версия API плагинов, которую понимает программа. 2 - с 0.17.0: пункты списков с группами и своими полями,
/// значки пунктов - и файлом, который плагину можно читать (PLUGINS.md, «Versions»)
pub const API: u64 = 2;

/// С какой версии программы есть API: для «нужна StreamDeck … или новее» (каталог, установка)
pub fn api_since(api: u64) -> Option<&'static str> {
    match api {
        1 => Some("0.16.0"),
        2 => Some("0.17.0"),
        _ => None,
    }
}
/// Язык текстов окна: из манифеста берётся он, иначе английский, иначе первый
const LANG: &str = "ru";

// пределы пакета (PLUGINS.md, «Package»)
const MAX_FILE: u64 = 25 << 20; // сам .deckling: сжатый не бывает больше распакованного, с запасом
/// Самый большой файл .deckling (и запись каталога с большим size - не годится)
pub const MAX_PACKAGE: u64 = MAX_FILE;
const MAX_UNPACKED: u64 = 20 << 20;
const MAX_FILES: usize = 1000;
const MAX_MANIFEST: u64 = 256 << 10;
const MAX_ICON: usize = 256 << 10; // значки уходят окну картинкой: большие незачем
const MIN_PNG: u32 = 128;

type R<T = ()> = Result<T, String>;

// ================================================ // ОС И ТЕКСТЫ
#[derive(TS, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[ts(export)]
#[serde(rename_all = "lowercase")]
pub enum Os {
    Mac,
    Windows,
}

impl Os {
    /// Где работает программа. Linux программа не поддерживает - пусть считается как macOS
    pub fn here() -> Os {
        if cfg!(windows) { Os::Windows } else { Os::Mac }
    }
    pub fn name(self) -> &'static str {
        match self {
            Os::Mac => "macOS",
            Os::Windows => "Windows",
        }
    }
}

/// Текст для человека: одна строка или по строке на язык, в порядке из файла («иначе первый»)
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Text(Vec<(String, String)>);

impl Text {
    pub fn get(&self) -> &str {
        let find = |l: &str| self.0.iter().find(|(k, _)| k == l).map(|(_, v)| v.as_str());
        find(LANG).or_else(|| find("en")).or_else(|| self.0.first().map(|(_, v)| v.as_str())).unwrap_or("")
    }
}

impl<'de> Deserialize<'de> for Text {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Text, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Text;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("строка или объект {язык: строка}")
            }
            fn visit_str<E: de::Error>(self, s: &str) -> Result<Text, E> {
                Ok(Text(vec![(String::new(), s.to_string())]))
            }
            fn visit_map<A: MapAccess<'de>>(self, mut m: A) -> Result<Text, A::Error> {
                let mut out = vec![];
                while let Some((k, v)) = m.next_entry::<String, String>()? {
                    out.push((k, v));
                }
                Ok(Text(out))
            }
        }
        d.deserialize_any(V)
    }
}

fn text(t: &Option<Text>) -> Option<String> {
    t.as_ref().map(|t| t.get().to_string()).filter(|s| !s.is_empty())
}

// ================================================ // МАНИФЕСТ
// Типы - для работы, уже после проверки формы (check_shape): здесь они ничего не запрещают
#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub id: String,
    pub name: Text,
    pub version: String,
    pub api: u64,
    pub os: Vec<Os>,
    pub icon: String,
    pub description: Option<Text>,
    pub author: Option<String>,
    pub homepage: Option<String>,
    pub color: Option<String>,
    pub app: Option<AppRef>,
    #[serde(default)]
    pub permissions: Vec<String>,
    pub main: Option<String>,
    #[serde(default)]
    pub settings: Vec<Field>,
    pub actions: Vec<PluginAction>,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct AppRef {
    pub name: String,
    pub bundle_id: Option<String>,
    pub scheme: Option<String>,
}

/// Программа по bundle id для человека: её название из app, если это она, иначе сам bundle id
pub fn program_name(app: Option<&AppRef>, bundle: &str) -> String {
    match app {
        Some(a) if a.bundle_id.as_deref() == Some(bundle) => a.name.clone(),
        _ => bundle.to_string(),
    }
}

#[derive(Deserialize, Debug, Clone)]
pub struct PluginAction {
    pub id: String,
    pub name: Text,
    pub description: Option<Text>,
    pub icon: Option<String>,
    pub os: Option<Vec<Os>>,
    #[serde(default)]
    pub fields: Vec<Field>,
    pub run: Option<Template>,
    #[serde(default)]
    pub indicator: bool,
}

/// Шаблон: шаги для всех ОС или по ОС. Шаги - JSON как в манифесте: {{поле}} подставляются перед выполнением
#[derive(Deserialize, Debug, Clone)]
#[serde(untagged)]
pub enum Template {
    All(Vec<Map<String, Value>>),
    PerOs {
        mac: Option<Vec<Map<String, Value>>>,
        windows: Option<Vec<Map<String, Value>>>,
    },
}

impl Template {
    fn for_os(&self, os: Os) -> Option<&[Map<String, Value>]> {
        match (self, os) {
            (Template::All(s), _) => Some(s),
            (Template::PerOs { mac, .. }, Os::Mac) => mac.as_deref(),
            (Template::PerOs { windows, .. }, Os::Windows) => windows.as_deref(),
        }
    }
    /// Все шаги с ОС, для которых они: None - для любой
    fn all_steps(&self) -> Vec<(Option<Os>, &Map<String, Value>)> {
        match self {
            Template::All(s) => s.iter().map(|s| (None, s)).collect(),
            Template::PerOs { mac, windows } => {
                let m = mac.iter().flatten().map(|s| (Some(Os::Mac), s));
                m.chain(windows.iter().flatten().map(|s| (Some(Os::Windows), s))).collect()
            }
        }
    }
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Field {
    pub key: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub label: Text,
    pub hint: Option<Text>,
    #[serde(default)]
    pub required: bool,
    pub os: Option<Vec<Os>>,
    pub default: Option<Value>,
    pub placeholder: Option<Text>,
    #[serde(default)]
    pub multiline: bool,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub step: Option<f64>,
    pub unit: Option<Text>,
    pub options: Option<Options>,
    #[serde(default)]
    pub custom: bool,
    pub access: Option<String>,
    pub extensions: Option<Vec<String>>,
    pub authorize_url: Option<String>,
    pub token_url: Option<String>,
    pub client_id: Option<String>,
    pub scopes: Option<Vec<String>>,
    pub params: Option<BTreeMap<String, String>>,
}

impl Field {
    pub fn here(&self, os: Os) -> bool {
        self.os.as_ref().is_none_or(|l| l.contains(&os))
    }
}

#[derive(Deserialize, Debug, Clone)]
#[serde(untagged)]
pub enum Options {
    Fixed(Vec<Choice>),
    List { list: String }, // список строит код плагина (lists в plugin.js)
}

#[derive(Deserialize, Debug, Clone)]
pub struct Choice {
    pub value: String,
    pub label: Text,
    pub hint: Option<Text>,
}

impl Manifest {
    pub fn action(&self, id: &str) -> Option<&PluginAction> {
        self.actions.iter().find(|a| a.id == id)
    }
    /// На каких ОС работает действие: своё os или плагина
    pub fn action_os(&self, a: &PluginAction) -> Vec<Os> {
        let own = a.os.as_ref().unwrap_or(&self.os);
        self.os.iter().copied().filter(|o| own.contains(o)).collect()
    }
    /// Как назвать программу человеку: «Spotify», если это её bundle id, иначе сам bundle id
    pub fn program(&self, bundle: &str) -> String {
        program_name(self.app.as_ref(), bundle)
    }
}

// ================================================ // ПРОВЕРКА ФОРМЫ (КАК В СХЕМЕ)
// Повторяет ../../sdk/manifest.schema.json: тест schema_agrees сверяет их на наборе правильных и испорченных
// манифестов. Поменял одно - поменяй и другое. Первая найденная ошибка - с местом в манифесте
fn bad<T>(at: &str, what: impl fmt::Display) -> R<T> {
    Err(format!("{at}: {what}"))
}

fn object<'a>(v: &'a Value, at: &str) -> R<&'a Map<String, Value>> {
    v.as_object().ok_or_else(|| format!("{at}: нужен объект {{…}}"))
}

fn only(m: &Map<String, Value>, keys: &[&str], at: &str) -> R {
    match m.keys().find(|k| !keys.contains(&k.as_str())) {
        Some(k) => bad(at, format!("лишнее свойство «{k}»")),
        None => Ok(()),
    }
}

fn need(m: &Map<String, Value>, keys: &[&str], at: &str) -> R {
    match keys.iter().find(|k| !m.contains_key(**k)) {
        Some(k) => bad(at, format!("нет обязательного свойства «{k}»")),
        None => Ok(()),
    }
}

fn string<'a>(v: &'a Value, at: &str) -> R<&'a str> {
    v.as_str().ok_or_else(|| format!("{at}: нужна строка"))
}

fn matching(v: &Value, at: &str, ok: fn(&str) -> bool, what: &str) -> R {
    if ok(string(v, at)?) { Ok(()) } else { bad(at, format!("нужен {what}")) }
}

fn boolean(v: &Value, at: &str) -> R {
    if v.is_boolean() { Ok(()) } else { bad(at, "нужно true или false") }
}

fn number(v: &Value, at: &str) -> R<f64> {
    v.as_f64().ok_or_else(|| format!("{at}: нужно число"))
}

fn integer(v: &Value, at: &str, min: i64, max: i64) -> R {
    match v.as_i64().or_else(|| v.as_f64().filter(|f| f.fract() == 0.0).map(|f| f as i64)) {
        Some(n) if (min..=max).contains(&n) => Ok(()),
        Some(_) => bad(at, format!("нужно целое от {min} до {max}")),
        None => bad(at, "нужно целое число"),
    }
}

fn one_of(v: &Value, at: &str, list: &[&str]) -> R {
    let s = string(v, at)?;
    if list.contains(&s) { Ok(()) } else { bad(at, format!("«{s}» — нет такого варианта: {}", list.join(", "))) }
}

/// Текст для человека: непустая строка или {язык: непустая строка}
fn check_text(v: &Value, at: &str) -> R {
    match v {
        Value::String(s) if !s.is_empty() => Ok(()),
        Value::Object(m) if !m.is_empty() => {
            for (k, t) in m {
                if !is_lang(k) {
                    return bad(at, format!("«{k}» — не код языка (en, ru, pt-BR)"));
                }
                if !t.as_str().is_some_and(|s| !s.is_empty()) {
                    return bad(&format!("{at}.{k}"), "нужна непустая строка");
                }
            }
            Ok(())
        }
        _ => bad(at, "нужна строка или {\"en\": …, \"ru\": …}"),
    }
}

fn check_os_list(v: &Value, at: &str) -> R {
    let list = v.as_array().filter(|l| !l.is_empty()).ok_or_else(|| format!("{at}: нужен список ОС: [\"mac\", \"windows\"]"))?;
    let mut seen = BTreeSet::new();
    for (i, o) in list.iter().enumerate() {
        one_of(o, &format!("{at}[{i}]"), &["mac", "windows"])?;
        if !seen.insert(o.as_str()) {
            return bad(at, "ОС повторяется");
        }
    }
    Ok(())
}

fn unique_strings(v: &Value, at: &str, each: impl Fn(&Value, &str) -> R) -> R {
    let list = v.as_array().ok_or_else(|| format!("{at}: нужен список"))?;
    let mut seen = BTreeSet::new();
    for (i, x) in list.iter().enumerate() {
        each(x, &format!("{at}[{i}]"))?;
        if !seen.insert(x.to_string()) {
            return bad(at, format!("{x} повторяется"));
        }
    }
    Ok(())
}

/// Весь манифест: форма, как в схеме
pub fn check_shape(v: &Value) -> R {
    let at = "manifest.json";
    let m = object(v, at)?;
    only(m, &["$schema", "id", "name", "version", "api", "os", "icon", "description", "author", "homepage", "color", "app",
        "permissions", "main", "settings", "actions"], at)?;
    need(m, &["id", "name", "version", "api", "os", "icon", "actions"], at)?;
    for (k, v) in m {
        match k.as_str() {
            "$schema" => drop(string(v, k)?),
            "id" => matching(v, k, is_plugin_id, "id вида com.example.name: строчные буквы, цифры, «-», части через точку")?,
            "name" | "description" => check_text(v, k)?,
            "version" => matching(v, k, is_semver, "номер версии вида 1.2.3 или 1.2.3-beta.1")?,
            "api" => integer(v, k, 1, i64::MAX)?,
            "os" => check_os_list(v, k)?,
            "icon" => matching(v, k, is_image_path, "путь к .svg или .png внутри пакета")?,
            "author" => {
                let n = string(v, k)?.chars().count();
                if !(1..=100).contains(&n) {
                    return bad(k, "от 1 до 100 знаков");
                }
            }
            "homepage" => matching(v, k, |s| s.starts_with("https://"), "адрес https://…")?,
            "color" => matching(v, k, config::is_color, "цвет #rrggbb")?,
            "app" => check_app(v)?,
            "permissions" => unique_strings(v, k, |p, at| matching(p, at, is_permission, "разрешение (keyboard, shell, open:…, applescript:…, net:…, fs.read:…, fs.write:…)"))?,
            "main" => matching(v, k, |s| is_pkg_path(s) && s.ends_with(".js"), "путь к .js внутри пакета")?,
            "settings" => {
                let list = v.as_array().ok_or_else(|| format!("{k}: нужен список полей"))?;
                for (i, f) in list.iter().enumerate() {
                    check_field(f, &format!("settings[{i}]"), true)?;
                }
            }
            _ => {} // actions - ниже
        }
    }
    let actions = m["actions"].as_array().filter(|l| !l.is_empty()).ok_or("actions: нужен список хотя бы из одного действия")?;
    for (i, a) in actions.iter().enumerate() {
        check_action(a, &format!("actions[{i}]"))?;
    }
    // код нужен действию без шаблона и индикатору (allOf в схеме)
    if !m.contains_key("main") {
        if let Some(i) = actions.iter().position(|a| !a.as_object().is_some_and(|a| a.contains_key("run"))) {
            return bad(&format!("actions[{i}]"), "нет шаблона run — тогда у плагина должен быть код (main)");
        }
        if let Some(i) = actions.iter().position(|a| a.get("indicator") == Some(&Value::Bool(true))) {
            return bad(&format!("actions[{i}]"), "индикатору нужен код плагина (main)");
        }
    }
    Ok(())
}

fn check_app(v: &Value) -> R {
    let at = "app";
    let m = object(v, at)?;
    only(m, &["name", "bundleId", "scheme"], at)?;
    need(m, &["name"], at)?;
    if string(&m["name"], "app.name")?.is_empty() {
        return bad("app.name", "пустое название");
    }
    if let Some(b) = m.get("bundleId") {
        matching(b, "app.bundleId", is_bundle_id, "bundle id вида com.spotify.client")?;
    }
    if let Some(s) = m.get("scheme") {
        matching(s, "app.scheme", is_scheme, "схема ссылок без двоеточия: spotify")?;
    }
    if !m.contains_key("bundleId") && !m.contains_key("scheme") {
        return bad(at, "нужен bundleId или scheme — по ним ищется программа");
    }
    Ok(())
}

fn check_action(v: &Value, at: &str) -> R {
    let m = object(v, at)?;
    only(m, &["id", "name", "description", "icon", "os", "fields", "run", "indicator"], at)?;
    need(m, &["id", "name"], at)?;
    for (k, v) in m {
        let here = format!("{at}.{k}");
        match k.as_str() {
            "id" => matching(v, &here, is_action_id, "id действия: начинается со строчной буквы, дальше буквы, цифры, «-» (до 48)")?,
            "name" | "description" => check_text(v, &here)?,
            "icon" => matching(v, &here, is_image_path, "путь к .svg или .png внутри пакета")?,
            "os" => check_os_list(v, &here)?,
            "fields" => {
                let list = v.as_array().ok_or_else(|| format!("{here}: нужен список полей"))?;
                for (i, f) in list.iter().enumerate() {
                    check_field(f, &format!("{here}[{i}]"), false)?;
                }
            }
            "run" => check_template(v, &here)?,
            _ => boolean(v, &here)?, // indicator
        }
    }
    Ok(())
}

fn check_template(v: &Value, at: &str) -> R {
    let steps = |v: &Value, at: &str| -> R {
        let list = v.as_array().filter(|l| !l.is_empty()).ok_or_else(|| format!("{at}: нужен список шагов"))?;
        for (i, s) in list.iter().enumerate() {
            check_step(s, &format!("{at}[{i}]"))?;
        }
        Ok(())
    };
    match v {
        Value::Array(_) => steps(v, at),
        Value::Object(m) if !m.is_empty() => {
            only(m, &["mac", "windows"], at)?;
            m.iter().try_for_each(|(k, v)| steps(v, &format!("{at}.{k}")))
        }
        _ => bad(at, "нужен список шагов или {\"mac\": […], \"windows\": […]}"),
    }
}

/// Какое значение у свойства шага (кроме строк, где {{поле}} подставляется внутрь, его можно заменить {{поле}} целиком)
#[derive(Clone, Copy, PartialEq)]
enum Prop {
    Str,
    NonEmpty,
    Choice(&'static [&'static str]),
    Bool,
    Int(i64, i64),
    Color,
    Bundle,
}

const MEDIA_KEYS: &[&str] = &["playPause", "next", "prev", "volumeUp", "volumeDown", "mute"];

/// Свойства шага каждого типа: (имя, значение, обязательно). Как step в схеме и Action в config.rs
fn step_props(t: &str) -> Option<&'static [(&'static str, Prop, bool)]> {
    use Prop::*;
    Some(match t {
        "hotkey" => &[("keys", Str, false), ("mode", Choice(&["tap", "down", "up"]), false), ("repeat", Bool, false)],
        "text" => &[("text", Str, false)],
        "open" => &[("target", Str, false)],
        "run" => &[("command", Str, false)],
        "media" => &[("key", Choice(MEDIA_KEYS), true)],
        "page" => &[("to", Str, false)],
        "led" => &[
            ("led", Int(0, 5), false),
            ("mode", Choice(&["toggle", "on", "off"]), false),
            ("color", Color, false),
            ("color2", Color, false),
            ("pattern", Choice(&["solid", "blink", "breathe", "strobe", "run"]), false),
            ("ms", Int(0, 65535), false),
        ],
        "ledsAuto" => &[],
        "music" => &[
            ("mode", Choice(&["toggle", "on", "off"]), false),
            ("style", Choice(&["spectrum", "level", "pulse"]), false),
            ("rainbow", Bool, false),
            ("color", Color, false),
            ("gain", Int(0, 100), false),
        ],
        "lang" => &[("to", Str, false)],
        "delay" => &[("ms", Int(0, 10_000), false)],
        "screenshot" => &[("monitor", Str, false), ("to", Choice(&["file", "clipboard", "both"]), false), ("area", Bool, false)],
        "claude" => &[("folder", Str, false), ("terminal", Choice(&["auto", "ghostty", "terminal"]), false), ("voice", Bool, false), ("key", Str, false)],
        "raycast" => &[("link", Str, false), ("title", Str, false)],
        "applescript" => &[("app", Bundle, true), ("script", NonEmpty, true), ("launch", Bool, false)],
        _ => return None,
    })
}

fn check_step(v: &Value, at: &str) -> R {
    let m = object(v, at)?;
    need(m, &["type"], at)?;
    let t = string(&m["type"], &format!("{at}.type"))?;
    let props = step_props(t).ok_or_else(|| format!("{at}.type: «{t}» — нет такого шага"))?;
    for (k, v) in m {
        if k == "type" {
            continue;
        }
        let here = format!("{at}.{k}");
        let Some((_, prop, _)) = props.iter().find(|(n, ..)| n == k) else {
            return bad(at, format!("лишнее свойство «{k}» у шага {t}"));
        };
        // целиком {{поле}} - можно везде, кроме bundle id
        if *prop != Prop::Bundle && v.as_str().is_some_and(|s| whole_placeholder(s).is_some()) {
            continue;
        }
        match prop {
            Prop::Str => drop(string(v, &here)?),
            Prop::NonEmpty => {
                if string(v, &here)?.is_empty() {
                    return bad(&here, "пустая строка");
                }
            }
            Prop::Choice(list) => one_of(v, &here, list)?,
            Prop::Bool => boolean(v, &here)?,
            Prop::Int(a, b) => integer(v, &here, *a, *b)?,
            Prop::Color => matching(v, &here, config::is_color, "цвет #rrggbb")?,
            Prop::Bundle => matching(v, &here, is_bundle_id, "bundle id вида com.spotify.client")?,
        }
    }
    let missing = props.iter().find(|(n, _, req)| *req && !m.contains_key(*n));
    match missing {
        Some((n, ..)) => bad(at, format!("у шага {t} нет обязательного свойства «{n}»")),
        None => Ok(()),
    }
}

/// Поле формы (settings - общие настройки плагина: там ещё secret и oauth)
fn check_field(v: &Value, at: &str, settings: bool) -> R {
    let m = object(v, at)?;
    need(m, &["key", "type", "label"], at)?;
    let t = string(&m["type"], &format!("{at}.type"))?;
    let kinds: &[&str] = if settings {
        &["text", "number", "toggle", "select", "folder", "file", "color", "hotkey", "led", "secret", "oauth"]
    } else {
        &["text", "number", "toggle", "select", "folder", "file", "color", "hotkey", "led"]
    };
    if !kinds.contains(&t) {
        return bad(&format!("{at}.type"), format!("«{t}» — нет такого поля{}", if settings { "" } else { " у действия" }));
    }
    let own: &[&str] = match t {
        "text" => &["default", "placeholder", "multiline"],
        "number" => &["default", "min", "max", "step", "unit"],
        "toggle" | "color" | "hotkey" | "led" => &["default"],
        "select" => &["options", "default", "custom", "placeholder"],
        "folder" => &["access"],
        "file" => &["access", "extensions"],
        "secret" => &["placeholder"],
        _ => &["authorizeUrl", "tokenUrl", "clientId", "scopes", "params"], // oauth
    };
    let common = ["key", "type", "label", "hint", "required", "os"];
    let allowed: Vec<&str> = common.iter().chain(own).copied().collect();
    only(m, &allowed, at)?;
    if t == "select" {
        need(m, &["options"], at)?;
    }
    if t == "oauth" {
        need(m, &["authorizeUrl", "tokenUrl", "clientId"], at)?;
    }
    for (k, v) in m {
        let here = format!("{at}.{k}");
        match (k.as_str(), t) {
            ("key", _) => matching(v, &here, is_field_key, "имя поля: буква, дальше буквы, цифры, «_» (до 32)")?,
            ("type", _) => {}
            ("label" | "hint" | "placeholder" | "unit", _) => check_text(v, &here)?,
            ("required" | "multiline" | "custom", _) => boolean(v, &here)?,
            ("os", _) => check_os_list(v, &here)?,
            ("default", "text" | "select" | "hotkey") => drop(string(v, &here)?),
            ("default" | "min" | "max", "number") => drop(number(v, &here)?),
            ("step", _) => {
                if number(v, &here)? <= 0.0 {
                    return bad(&here, "шаг должен быть больше 0");
                }
            }
            ("default", "toggle") => boolean(v, &here)?,
            ("default", "color") => matching(v, &here, config::is_color, "цвет #rrggbb")?,
            ("default", _) => integer(v, &here, 0, 5)?, // led
            ("options", _) => check_options(v, &here)?,
            ("access", _) => one_of(v, &here, &["read", "write"])?,
            ("extensions", _) => unique_strings(v, &here, |e, at| matching(e, at, |s| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric()), "расширение без точки: md"))?,
            ("authorizeUrl" | "tokenUrl", _) => matching(v, &here, |s| s.starts_with("https://"), "адрес https://…")?,
            ("clientId", _) => {
                if string(v, &here)?.is_empty() {
                    return bad(&here, "пустая строка");
                }
            }
            ("scopes", _) => {
                let list = v.as_array().ok_or_else(|| format!("{here}: нужен список"))?;
                for (i, s) in list.iter().enumerate() {
                    if string(s, &format!("{here}[{i}]"))?.is_empty() {
                        return bad(&format!("{here}[{i}]"), "пустая строка");
                    }
                }
            }
            _ => {
                // params: {имя: строка}
                for (p, s) in object(v, &here)? {
                    string(s, &format!("{here}.{p}"))?;
                }
            }
        }
    }
    Ok(())
}

fn check_options(v: &Value, at: &str) -> R {
    match v {
        Value::Array(list) if !list.is_empty() => {
            for (i, o) in list.iter().enumerate() {
                let here = format!("{at}[{i}]");
                let m = object(o, &here)?;
                only(m, &["value", "label", "hint"], &here)?;
                need(m, &["value", "label"], &here)?;
                string(&m["value"], &format!("{here}.value"))?;
                check_text(&m["label"], &format!("{here}.label"))?;
                if let Some(h) = m.get("hint") {
                    check_text(h, &format!("{here}.hint"))?;
                }
            }
            Ok(())
        }
        Value::Object(m) => {
            only(m, &["list"], at)?;
            need(m, &["list"], at)?;
            matching(&m["list"], &format!("{at}.list"), is_field_key, "имя списка: буква, дальше буквы, цифры, «_»")
        }
        _ => bad(at, "нужен список вариантов [{\"value\", \"label\"}] или {\"list\": имя}"),
    }
}

// ================================================ // ПОЛЯ ПУНКТА СПИСКА (API 2)
// Пункт списка из кода может принести свои поля (fields): окно рисует их под списком, пока выбран этот пункт, а значения
// кладёт в settings действия по их ключам - как значения обычных полей. Так у команды Raycast свои аргументы.
// Только простые поля: выбор папки или файла дал бы плагину доступ, а пункты списка приходят из кода, не из манифеста
const ITEM_FIELDS: &[&str] = &["text", "number", "toggle", "select", "color", "hotkey", "led"];
/// Сколько полей у пункта списка - больше незачем
pub const MAX_ITEM_FIELDS: usize = 12;

/// Поле пункта списка из кода плагина: та же проверка, что у поля в манифесте, плюс свои ограничения. Ответ - поле
/// для окна (на его языке); None - поле не для этой ОС
pub fn item_field(v: &Value, at: &str, os: Os) -> R<Option<PluginField>> {
    check_field(v, at, false)?;
    let t = v.get("type").and_then(Value::as_str).unwrap_or("");
    if !ITEM_FIELDS.contains(&t) {
        return bad(&format!("{at}.type"), format!("«{t}» — у пункта списка такого поля быть не может: только {}", ITEM_FIELDS.join(", ")));
    }
    if matches!(v.get("options"), Some(Value::Object(_))) {
        return bad(&format!("{at}.options"), "у поля пункта списка варианты — только списком [{value, label}]");
    }
    let f: Field = serde_json::from_value(v.clone()).map_err(|e| format!("{at}: {e}"))?;
    if let Some(Options::Fixed(list)) = &f.options {
        if let Some(d) = f.default.as_ref().and_then(Value::as_str) {
            if !list.iter().any(|o| o.value == d) {
                return bad(&format!("{at}.default"), format!("«{d}» нет среди вариантов"));
            }
        }
    }
    Ok(f.here(os).then(|| field_info(&f)))
}

// ---------- строки по шаблонам схемы ----------
fn is_label(s: &str, first: fn(char) -> bool, rest: fn(char) -> bool) -> bool {
    let mut c = s.chars();
    c.next().is_some_and(first) && c.all(rest)
}
fn lower_alnum_dash(c: char) -> bool {
    c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'
}
pub(crate) fn is_plugin_id(s: &str) -> bool {
    s.len() <= 64 && s.contains('.') && s.split('.').all(|p| is_label(p, |c| c.is_ascii_lowercase(), lower_alnum_dash))
}
fn is_action_id(s: &str) -> bool {
    s.len() <= 48 && is_label(s, |c| c.is_ascii_lowercase(), |c| c.is_ascii_alphanumeric() || c == '-')
}
fn is_field_key(s: &str) -> bool {
    s.len() <= 32 && is_label(s, |c| c.is_ascii_alphabetic(), |c| c.is_ascii_alphanumeric() || c == '_')
}
fn is_bundle_id(s: &str) -> bool {
    s.contains('.') && s.split('.').all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
}
fn is_scheme(s: &str) -> bool {
    is_label(s, |c| c.is_ascii_lowercase(), |c| c.is_ascii_lowercase() || c.is_ascii_digit() || "+.-".contains(c))
}
fn is_lang(s: &str) -> bool {
    let mut parts = s.split('-');
    let head = parts.next().unwrap_or("");
    (2..=3).contains(&head.len())
        && head.chars().all(|c| c.is_ascii_lowercase())
        && parts.all(|p| (2..=8).contains(&p.len()) && p.chars().all(|c| c.is_ascii_alphanumeric()))
}
/// Путь внутри пакета для манифеста: части через /, без скрытых, «.» и «..»
fn is_pkg_path(s: &str) -> bool {
    s.split('/').all(|p| is_label(p, |c| c.is_ascii_alphanumeric() || c == '_' || c == '-', |c| c.is_ascii_alphanumeric() || "._-".contains(c)))
}
fn is_image_path(s: &str) -> bool {
    is_pkg_path(s) && (s.ends_with(".svg") || s.ends_with(".png"))
}
pub(crate) fn is_semver(s: &str) -> bool {
    let (core, pre) = match s.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (s, None),
    };
    let num = |p: &str| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()) && (p == "0" || !p.starts_with('0'));
    let parts: Vec<&str> = core.split('.').collect();
    parts.len() == 3
        && parts.iter().all(|p| num(p))
        && pre.is_none_or(|p| p.split('.').all(|x| !x.is_empty() && x.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')))
}
pub(crate) fn is_permission(s: &str) -> bool {
    if s == "keyboard" || s == "shell" {
        return true;
    }
    if let Some(x) = s.strip_prefix("open:") {
        return is_scheme(x);
    }
    if let Some(x) = s.strip_prefix("applescript:") {
        return is_bundle_id(x);
    }
    if let Some(x) = s.strip_prefix("net:") {
        let (host, port) = match x.rsplit_once(':') {
            Some((h, p)) => (h, Some(p)),
            None => (x, None),
        };
        let host = host.strip_prefix("*.").unwrap_or(host);
        let label = |l: &str| !l.is_empty() && is_label(l, |c| c.is_ascii_lowercase() || c.is_ascii_digit(), lower_alnum_dash) && !l.ends_with('-');
        return host.split('.').all(label) && port.is_none_or(|p| (1..=5).contains(&p.len()) && p.chars().all(|c| c.is_ascii_digit()));
    }
    fs_permission(s).is_some()
}

/// fs.read:{root}/путь, fs.write:{root}/путь -> (write, root, части пути)
pub fn fs_permission(s: &str) -> Option<(bool, &str, Vec<&str>)> {
    let (write, rest) = match (s.strip_prefix("fs.read:"), s.strip_prefix("fs.write:")) {
        (Some(r), _) => (false, r),
        (_, Some(r)) => (true, r),
        _ => return None,
    };
    let root = ["{home}", "{appData}", "{documents}"].into_iter().find(|r| rest.starts_with(r))?;
    let tail = &rest[root.len()..];
    if tail.is_empty() {
        return Some((write, root, vec![]));
    }
    let parts: Vec<&str> = tail.strip_prefix('/')?.split('/').collect();
    let ok = parts.iter().all(|p| !p.is_empty() && *p != "." && *p != ".." && !p.contains('\\'));
    ok.then_some((write, root, parts))
}

// ================================================ // {{ПОЛЕ}}
/// "{{ key }}" целиком -> key
pub fn whole_placeholder(s: &str) -> Option<&str> {
    let k = s.strip_prefix("{{")?.strip_suffix("}}")?.trim();
    (is_field_key_loose(k) && !s[2..s.len() - 2].contains("}}")).then_some(k)
}
fn is_field_key_loose(s: &str) -> bool {
    is_label(s, |c| c.is_ascii_alphabetic(), |c| c.is_ascii_alphanumeric() || c == '_')
}

/// Все {{поле}} в строке: (начало, конец, имя). Подставляются за один проход: в подставленном {{…}} не ищется
pub fn placeholders(s: &str) -> Vec<(usize, usize, &str)> {
    let mut out = vec![];
    let mut from = 0;
    while let Some(i) = s[from..].find("{{").map(|i| i + from) {
        let Some(j) = s[i + 2..].find("}}").map(|j| j + i + 2) else { break };
        let k = s[i + 2..j].trim();
        if is_field_key_loose(k) {
            out.push((i, j + 2, k));
            from = j + 2;
        } else {
            from = i + 2;
        }
    }
    out
}

/// Куда подставляется значение - так и экранируется (PLUGINS.md, «Placeholders»)
#[derive(Debug, Clone, Copy, PartialEq)]
enum Place {
    Plain,
    Link,
    Shell(Os),
    AppleScript,
}

fn place(step: &str, prop: &str, template: &str, os: Os) -> Place {
    match (step, prop) {
        ("open", "target") if link_scheme(template).is_some() => Place::Link,
        ("raycast", "link") => Place::Link,
        ("run", "command") => Place::Shell(os),
        ("applescript", "script") => Place::AppleScript,
        _ => Place::Plain,
    }
}

/// Схема ссылки в начале: "obsidian://…" -> obsidian. Одна буква с двоеточием - диск Windows (C:\…), не ссылка
fn link_scheme(s: &str) -> Option<String> {
    let (scheme, _) = s.split_once(':')?;
    (scheme.len() > 1 && is_label(scheme, |c| c.is_ascii_alphabetic(), |c| c.is_ascii_alphanumeric() || "+.-".contains(c)))
        .then(|| scheme.to_ascii_lowercase())
}

/// Значение как текст: числа как в JSON, true/false, пустое - пустая строка
fn as_text(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(v) => v.to_string(),
    }
}

/// Как encodeURIComponent: всё, кроме A-Z a-z 0-9 - _ . ! ~ * ' ( ), - %XX байтов UTF-8
pub fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Один аргумент оболочки: '…' на macOS, "…" на Windows (там " и % в значении не подставить безопасно)
fn shell_quote(s: &str, os: Os, label: &str) -> R<String> {
    match os {
        Os::Mac => Ok(format!("'{}'", s.replace('\'', "'\\''"))),
        Os::Windows if s.contains('"') || s.contains('%') => {
            Err(format!("значение поля «{label}» нельзя подставить в команду Windows: в нём есть \" или %"))
        }
        Os::Windows => Ok(format!("\"{s}\"")),
    }
}

/// Строка AppleScript: "…" с \ и " внутри
fn applescript_string(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Значения формы для подстановки: что заполнили, иначе default поля. Только поля этого действия и этой ОС
fn values(fields: &[Field], settings: &Map<String, Value>, os: Os) -> BTreeMap<String, Value> {
    fields
        .iter()
        .filter(|f| f.here(os))
        .filter_map(|f| settings.get(&f.key).filter(|v| !v.is_null()).or(f.default.as_ref()).map(|v| (f.key.clone(), v.clone())))
        .collect()
}

fn is_blank(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => true,
        Some(Value::String(s)) => s.trim().is_empty(),
        _ => false,
    }
}

/// Шаг шаблона с подставленными значениями (JSON, как в манифесте)
fn fill_step(step: &Map<String, Value>, vals: &BTreeMap<String, Value>, fields: &[Field], os: Os) -> R<Map<String, Value>> {
    let t = step.get("type").and_then(Value::as_str).unwrap_or("");
    let label = |k: &str| fields.iter().find(|f| f.key == k).map_or(k.to_string(), |f| f.label.get().to_string());
    let mut out = Map::new();
    for (prop, v) in step {
        let Value::String(s) = v else {
            out.insert(prop.clone(), v.clone());
            continue;
        };
        if prop == "type" {
            out.insert(prop.clone(), v.clone());
            continue;
        }
        // {{поле}} целиком - значение со своим типом, как есть; строковому свойству пустое можно, остальным - нет.
        // Целиком - это вся ссылка или вся команда из поля: проверяется потом по разрешениям, как она есть
        if let Some(k) = whole_placeholder(s) {
            let typed = step_props(t).and_then(|p| p.iter().find(|(n, ..)| n == prop)).is_some_and(|(_, p, _)| !matches!(p, Prop::Str | Prop::NonEmpty));
            let val = vals.get(k).cloned();
            if typed && is_blank(val.as_ref()) {
                return Err(format!("не заполнено поле «{}»", label(k)));
            }
            out.insert(prop.clone(), val.filter(|v| !v.is_null()).unwrap_or(Value::String(String::new())));
            continue;
        }
        let at = place(t, prop, s, os);
        let mut text = String::with_capacity(s.len());
        let mut from = 0;
        for (i, j, k) in placeholders(s) {
            text.push_str(&s[from..i]);
            text.push_str(&escape(&as_text(vals.get(k)), at, &label(k))?);
            from = j;
        }
        text.push_str(&s[from..]);
        out.insert(prop.clone(), Value::String(text));
    }
    Ok(out)
}

fn escape(s: &str, at: Place, label: &str) -> R<String> {
    Ok(match at {
        Place::Plain => s.to_string(),
        Place::Link => percent_encode(s),
        Place::Shell(os) => shell_quote(s, os, label)?,
        Place::AppleScript => applescript_string(s),
    })
}

// ================================================ // ШАГИ ПЛАГИНА
/// Готовый шаг: встроенное действие программы или AppleScript
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    Builtin(Action),
    AppleScript { app: String, script: String, launch: bool, program: String },
}

impl Step {
    pub fn describe(&self) -> String {
        match self {
            Step::Builtin(a) => a.describe(),
            Step::AppleScript { program, .. } => format!("AppleScript в {program}"),
        }
    }
}

fn parse_step(m: Map<String, Value>, manifest: &Manifest) -> R<Step> {
    let t = m.get("type").and_then(Value::as_str).unwrap_or("").to_string();
    if t == "applescript" {
        let app = m.get("app").and_then(Value::as_str).unwrap_or("").to_string();
        let script = m.get("script").and_then(Value::as_str).unwrap_or("").to_string();
        let launch = m.get("launch").and_then(Value::as_bool).unwrap_or(false);
        let program = manifest.program(&app);
        return Ok(Step::AppleScript { app, script, launch, program });
    }
    if t == "plugin" || step_props(&t).is_none() {
        return Err(format!("шаг «{t}» плагину недоступен"));
    }
    serde_json::from_value::<Action>(Value::Object(m)).map(Step::Builtin).map_err(|e| format!("шаг {t} не разобрался: {e}"))
}

/// Папки и файлы, которые человек выбрал в полях folder и file с access, в любом экземпляре действий этого плагина
/// (и в его общих настройках): сам выбор - разрешение (PLUGINS.md, «Files»). write - можно и менять
pub fn grants(cfg: &Config, m: &Manifest) -> Vec<crate::plugin_host::Grant> {
    let mut out: Vec<crate::plugin_host::Grant> = vec![];
    let mut add = |fields: &[Field], settings: &Map<String, Value>| {
        for f in fields.iter().filter(|f| (f.kind == "folder" || f.kind == "file") && f.access.is_some()) {
            if let Some(p) = settings.get(&f.key).and_then(Value::as_str).filter(|p| !p.trim().is_empty()) {
                let path = crate::actions::expand_home(p.trim());
                let write = f.access.as_deref() == Some("write");
                match out.iter_mut().find(|g| g.path == path) {
                    Some(g) => g.write |= write,
                    None => out.push(crate::plugin_host::Grant { path, write }),
                }
            }
        }
    };
    for page in &cfg.pages {
        for b in &page.keys {
            for a in [&b.press, &b.tap, &b.hold, &b.release].into_iter().flatten() {
                let Action::Plugin { plugin, action, settings, .. } = a else { continue };
                let Some(pa) = (plugin == &m.id).then(|| m.action(action)).flatten() else { continue };
                add(&pa.fields, settings);
            }
        }
    }
    if let Some(c) = cfg.plugins.get(&m.id) {
        add(&m.settings, &c.settings);
    }
    out
}

/// Выбранные пути без различия чтения и записи: шаблону хватает любого (открыть файл или папку)
pub fn picked_paths(cfg: &Config, m: &Manifest) -> Vec<PathBuf> {
    grants(cfg, m).into_iter().map(|g| PathBuf::from(g.path)).collect()
}

/// Корни путей в разрешениях fs.read: и fs.write:
#[derive(Debug, Clone)]
pub struct Roots {
    pub home: PathBuf,
    pub app_data: PathBuf,
    pub documents: PathBuf,
}

impl Roots {
    pub fn here() -> Roots {
        let home = PathBuf::from(crate::actions::expand_home("~"));
        let app_data = if cfg!(windows) {
            std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| home.join("AppData").join("Roaming"))
        } else {
            home.join("Library").join("Application Support")
        };
        Roots { documents: home.join("Documents"), app_data, home }
    }
    pub fn path(&self, root: &str, parts: &[&str]) -> PathBuf {
        let mut p = match root {
            "{home}" => self.home.clone(),
            "{appData}" => self.app_data.clone(),
            _ => self.documents.clone(),
        };
        p.extend(parts);
        p
    }
}

/// Путь внутри разрешённого: сравниваются настоящие пути (ссылки раскрыты), по частям
fn path_under(path: &Path, base: &Path) -> bool {
    let real = |p: &Path| fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    real(path).starts_with(real(base))
}

/// Можно ли плагину этот шаг: по разрешениям из манифеста и выбранным человеком папкам
pub fn allowed(step: &Step, m: &Manifest, picked: &[PathBuf], roots: &Roots) -> R {
    let has = |p: &str| m.permissions.iter().any(|x| x == p);
    let need = |p: &str, what: &str| if has(p) { Ok(()) } else { Err(format!("плагину не разрешено {what} (нет разрешения {p})")) };
    match step {
        Step::AppleScript { app, script, program, .. } => {
            need(&format!("applescript:{app}"), &format!("управлять {program}"))?;
            match applescript_problem(script) {
                Some(p) => Err(format!("AppleScript не выполнен: {p}")),
                None => Ok(()),
            }
        }
        Step::Builtin(a) => match a {
            Action::Hotkey { .. } | Action::Text { .. } => need("keyboard", "нажимать клавиши и печатать"),
            Action::Run { .. } | Action::Claude { .. } => need("shell", "выполнять команды"),
            Action::Raycast { .. } => need("open:raycast", "открывать Raycast"),
            Action::Open { target } => {
                let target = target.trim();
                if let Some(scheme) = link_scheme(target) {
                    return need(&format!("open:{scheme}"), &format!("открывать ссылки {scheme}:"));
                }
                let path = PathBuf::from(crate::actions::expand_home(target));
                if !path.is_absolute() {
                    return Err("плагинам нельзя открывать программы по имени — только ссылки, файлы и папки".into());
                }
                let fs_ok = m.permissions.iter().filter_map(|p| fs_permission(p)).any(|(_, root, parts)| path_under(&path, &roots.path(root, &parts)));
                if fs_ok || picked.iter().any(|p| path_under(&path, p)) {
                    Ok(())
                } else {
                    Err(format!("плагину не разрешено открывать {}", path.display()))
                }
            }
            Action::Plugin { .. } => Err("действие плагина внутри плагина".into()),
            _ => Ok(()), // медиа, страница, светодиоды, язык, пауза, скриншот - безвредны
        },
    }
}

/// Как выполнить действие плагина на кнопке
#[derive(Debug, Clone, PartialEq)]
pub enum Plan {
    Steps(Vec<Step>), // шаблон этой ОС: значения подставлены, разрешения проверены
    Code,             // шаблона для этой ОС нет - run в коде плагина (plugin_host.rs)
}

/// Действие плагина на кнопке -> шаги для этой ОС или код. Обязательные поля проверяются в обоих случаях
pub fn steps_for(m: &Manifest, action: &str, settings: &Map<String, Value>, os: Os, picked: &[PathBuf], roots: &Roots) -> R<Plan> {
    let a = m.action(action).ok_or_else(|| format!("в плагине нет действия «{action}» — может, его убрали в новой версии"))?;
    if !m.action_os(a).contains(&os) {
        let only: Vec<&str> = m.action_os(a).iter().map(|o| o.name()).collect();
        return Err(format!("это действие работает только на {}", only.join(" и ")));
    }
    let vals = values(&a.fields, settings, os);
    if let Some(f) = a.fields.iter().find(|f| f.here(os) && f.required && is_blank(vals.get(&f.key))) {
        return Err(format!("заполни поле «{}»", f.label.get()));
    }
    let Some(template) = a.run.as_ref().and_then(|t| t.for_os(os)) else {
        return match m.main {
            Some(_) => Ok(Plan::Code),
            None => Err(format!("у действия нет ни шаблона для {}, ни кода", os.name())),
        };
    };
    let mut out = vec![];
    for s in template {
        let step = parse_step(fill_step(s, &vals, &a.fields, os)?, m)?;
        allowed(&step, m, picked, roots)?;
        out.push(step);
    }
    Ok(Plan::Steps(out))
}

/// Значения формы действия для кода: заполненные и default полей этой ОС (как их видит шаблон)
pub fn action_settings(m: &Manifest, action: &str, settings: &Map<String, Value>, os: Os) -> Map<String, Value> {
    let Some(a) = m.action(action) else { return settings.clone() };
    let mut out = settings.clone();
    for f in a.fields.iter().filter(|f| f.here(os)) {
        if is_blank(out.get(&f.key)) {
            match &f.default {
                Some(d) => {
                    out.insert(f.key.clone(), d.clone());
                }
                None => {
                    out.remove(&f.key);
                }
            }
        }
    }
    out
}

/// Общие настройки плагина для кода (sd.settings): заполненные и default, без секретов и входов
pub fn plugin_settings(m: &Manifest, saved: &Map<String, Value>, os: Os) -> Map<String, Value> {
    let mut out = Map::new();
    for f in m.settings.iter().filter(|f| f.here(os) && f.kind != "secret" && f.kind != "oauth") {
        match saved.get(&f.key).filter(|v| !v.is_null()).or(f.default.as_ref()) {
            Some(v) => {
                out.insert(f.key.clone(), v.clone());
            }
            None => {}
        }
    }
    out
}

// ================================================ // APPLESCRIPT
// Скрипт выполняется внутри tell application id "<app>" … end tell и только для программы из разрешения.
// Страховка (не песочница): без комментариев и строк в нём не должно быть слов, которые выводят за пределы своей
// программы. Вторая линия - сама macOS: первый скрипт к программе спрашивает человека («Автоматизация»)
const FORBIDDEN: &[&str] = &[
    "application", "app", "script", "shell", "system", "location", "clipboard", "file", "folder", "alias", "POSIX", "path",
    "read", "write", "access", "info",
];

/// Почему скрипт нельзя выполнить; None - можно
pub fn applescript_problem(script: &str) -> Option<String> {
    let code = strip_applescript(script);
    if code.contains('«') {
        return Some("в нём есть «…» — сырые Apple events".into());
    }
    let word = code
        .split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .find(|w| FORBIDDEN.iter().any(|f| f.eq_ignore_ascii_case(w)))?;
    Some(format!("в нём есть слово «{word}», а плагину можно говорить только со своей программой"))
}

/// Скрипт без комментариев (--, #, (* … *) с вложенными) и строк ("…" с \-экранированием): их содержимое не выполняется
fn strip_applescript(s: &str) -> String {
    let c: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < c.len() {
        match c[i] {
            '"' => {
                i += 1;
                while i < c.len() && c[i] != '"' {
                    i += if c[i] == '\\' { 2 } else { 1 };
                }
                i += 1;
                out.push(' ');
            }
            '-' if c.get(i + 1) == Some(&'-') => {
                while i < c.len() && c[i] != '\n' && c[i] != '\r' {
                    i += 1;
                }
            }
            '#' => {
                while i < c.len() && c[i] != '\n' && c[i] != '\r' {
                    i += 1;
                }
            }
            '(' if c.get(i + 1) == Some(&'*') => {
                let mut depth = 0;
                while i < c.len() {
                    if c[i] == '(' && c.get(i + 1) == Some(&'*') {
                        depth += 1;
                        i += 2;
                    } else if c[i] == '*' && c.get(i + 1) == Some(&')') {
                        depth -= 1;
                        i += 2;
                        if depth == 0 {
                            break;
                        }
                    } else {
                        i += 1;
                    }
                }
                out.push(' ');
            }
            '|' => {
                // |имя| - просто имя: |app| тоже app
                out.push(' ');
                i += 1;
            }
            ch => {
                out.push(ch);
                i += 1;
            }
        }
    }
    out
}

/// Сколько ждать ответа AppleScript: дольше шаг не держит список кнопки (как run в коде, PLUGINS.md «Limits»)
const SCRIPT_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

/// Весь скрипт для osascript. Без launch программа не запускается: не запущена - ошибка -600
fn applescript_source(app: &str, script: &str, launch: bool) -> String {
    let tell = format!("tell application id \"{app}\"\n{script}\nend tell");
    if launch {
        tell
    } else {
        format!("if application id \"{app}\" is running then\n{tell}\nelse\nerror \"not running\" number -600\nend if")
    }
}

/// Выполнить AppleScript-шаг шаблона. Ошибка - текстом для человека
pub fn run_applescript(app: &str, script: &str, launch: bool, program: &str) -> R<String> {
    run_applescript_coded(app, script, launch, program).map_err(|(_, e)| e)
}

/// Выполнить AppleScript (шаг шаблона или sd.applescript). Ждёт до SCRIPT_WAIT: дольше - ошибка, а osascript доживает
/// сам (первый раз он ждёт, пока человек ответит macOS, можно ли StreamDeck управлять программой).
/// Ошибка - код SdError (not-running, permission, not-found, timeout, failed) и текст
#[cfg(target_os = "macos")]
pub fn run_applescript_coded(app: &str, script: &str, launch: bool, program: &str) -> Result<String, (&'static str, String)> {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let mut child = Command::new("osascript")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| ("failed", format!("osascript не запустился: {e}")))?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(applescript_source(app, script, launch).as_bytes());
    }
    let start = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if start.elapsed() < SCRIPT_WAIT => std::thread::sleep(std::time::Duration::from_millis(20)),
            Ok(None) => {
                std::thread::spawn(move || drop(child.wait()));
                return Err(("timeout", format!(
                    "{program} не ответил за {} с. Если macOS спрашивает, можно ли StreamDeck управлять {program}, — разреши",
                    SCRIPT_WAIT.as_secs()
                )));
            }
            Err(e) => return Err(("failed", format!("osascript: {e}"))),
        }
    }
    let out = child.wait_with_output().map_err(|e| ("failed", format!("osascript: {e}")))?;
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).trim_end_matches('\n').to_string());
    }
    Err(script_error(&String::from_utf8_lossy(&out.stderr), program))
}

#[cfg(not(target_os = "macos"))]
pub fn run_applescript_coded(_app: &str, _script: &str, _launch: bool, _program: &str) -> Result<String, (&'static str, String)> {
    Err(("unsupported", "AppleScript есть только на macOS".into()))
}

/// Ошибка osascript -> код SdError и текст для человека. Номера - ошибки Apple events
fn script_error(stderr: &str, program: &str) -> (&'static str, String) {
    let line = stderr.trim().lines().last().unwrap_or("").trim();
    if line.contains("(-600)") {
        ("not-running", format!("{program} не запущен"))
    } else if line.contains("(-1743)") {
        ("permission", format!("нет разрешения управлять {program}: Системные настройки → Конфиденциальность и безопасность → Автоматизация → StreamDeck"))
    } else if line.contains("(-10814)") || line.contains("(-1728)") && line.contains("application id") {
        ("not-found", format!("{program} не найден на этом Mac"))
    } else if line.is_empty() {
        ("failed", "AppleScript завершился с ошибкой".into())
    } else {
        // «21:30: execution error: Spotify got an error: … (-1708)» -> «Spotify got an error: … (-1708)»
        let text = line.split_once("execution error:").map_or(line, |(_, t)| t).trim();
        ("failed", format!("AppleScript: {text}"))
    }
}

// ================================================ // ПРАВИЛА СВЕРХ СХЕМЫ
/// Файл пакета по пути: есть ли и что внутри
pub type Files<'a> = &'a dyn Fn(&str) -> Option<Vec<u8>>;

/// «Checks beyond the schema» (PLUGINS.md), кроме 9-го (ОС, версия API и программы - в check_install)
pub fn check_rules(m: &Manifest, files: Files) -> R {
    // 1. id действий и ключи полей не повторяются
    let mut ids = BTreeSet::new();
    for a in &m.actions {
        if !ids.insert(a.id.as_str()) {
            return Err(format!("действие «{}» повторяется", a.id));
        }
        unique_keys(&a.fields, &format!("действие «{}»", a.id))?;
    }
    unique_keys(&m.settings, "настройки плагина")?;
    for a in &m.actions {
        let at = format!("действие «{}»", a.id);
        let aos = m.action_os(a);
        if aos.is_empty() {
            return Err(format!("{at}: его os не пересекается с os плагина"));
        }
        if let Some(t) = &a.run {
            for (os, step) in t.all_steps() {
                let t = step.get("type").and_then(Value::as_str).unwrap_or("");
                // 2. {{поле}} - поля этого действия; целиком в числе, флаге, выборе - поле подходящего типа
                for (prop, v) in step {
                    let Some(s) = v.as_str() else { continue };
                    for (_, _, k) in placeholders(s) {
                        if !a.fields.iter().any(|f| f.key == k) {
                            return Err(format!("{at}: шаг {t}, {prop}: {{{{{k}}}}} — у действия нет такого поля"));
                        }
                    }
                    let Some(k) = whole_placeholder(s) else { continue };
                    let kind = a.fields.iter().find(|f| f.key == k).map_or("", |f| f.kind.as_str());
                    let prop_kind = step_props(t).and_then(|p| p.iter().find(|(n, ..)| n == prop)).map(|(_, p, _)| *p);
                    let fits = match prop_kind {
                        Some(Prop::Int(..)) => ["number", "led"].contains(&kind),
                        Some(Prop::Bool) => kind == "toggle",
                        Some(Prop::Choice(_)) => kind == "select",
                        _ => true,
                    };
                    if !fits {
                        return Err(format!("{at}: шаг {t}, {prop}: поле «{k}» ({kind}) сюда не подходит"));
                    }
                }
                // 3. у шага есть разрешение
                step_permission(m, step, t).map_err(|e| format!("{at}: шаг {t}: {e}"))?;
                // 4. только macOS - только в шаблоне для mac или в действии только для macOS
                if ["applescript", "lang", "raycast"].contains(&t) && os != Some(Os::Mac) && aos.contains(&Os::Windows) {
                    return Err(format!("{at}: шаг {t} есть только на macOS — положи его в \"run\": {{\"mac\": […]}} или дай действию \"os\": [\"mac\"]"));
                }
            }
        }
        // 5. на каждой ОС действия - шаблон или код; индикатору - код
        for os in &aos {
            if a.run.as_ref().and_then(|t| t.for_os(*os)).is_none() && m.main.is_none() {
                return Err(format!("{at}: для {} нет ни шаблона, ни кода (main)", os.name()));
            }
        }
        if a.indicator && m.main.is_none() {
            return Err(format!("{at}: индикатору нужен код плагина (main)"));
        }
        // 7. default списка - из вариантов, числа - в пределах
        check_defaults(&a.fields, &at)?;
    }
    check_defaults(&m.settings, "настройки плагина")?;
    // 6. файлы на месте, PNG - квадрат от 128 px
    check_image(files, &m.icon, "значок плагина")?;
    for a in &m.actions {
        if let Some(icon) = &a.icon {
            check_image(files, icon, &format!("значок действия «{}»", a.id))?;
        }
    }
    if let Some(main) = &m.main {
        if files(main).is_none() {
            return Err(format!("в пакете нет кода {main}"));
        }
    }
    // 8. хост tokenUrl каждого oauth - в разрешениях net:, {{поле}} - поля настроек
    for f in m.settings.iter().filter(|f| f.kind == "oauth") {
        let host = f.token_url.as_deref().and_then(|u| u.strip_prefix("https://")).map(|u| u.split(['/', '?', '#']).next().unwrap_or(""));
        if let Some(host) = host {
            let ok = m.permissions.iter().filter_map(|p| p.strip_prefix("net:")).any(|p| net_covers(p, host));
            if !ok {
                return Err(format!("вход «{}»: нужно разрешение net:{host}", f.key));
            }
        }
        let texts = f.client_id.iter().chain(f.params.iter().flat_map(|p| p.values()));
        for s in texts {
            if let Some((.., k)) = placeholders(s).into_iter().find(|(.., k)| !m.settings.iter().any(|f| f.key == *k)) {
                return Err(format!("вход «{}»: {{{{{k}}}}} — в настройках плагина нет такого поля", f.key));
            }
        }
    }
    Ok(())
}

fn unique_keys(fields: &[Field], at: &str) -> R {
    let mut keys = BTreeSet::new();
    match fields.iter().find(|f| !keys.insert(f.key.as_str())) {
        Some(f) => Err(format!("{at}: поле «{}» повторяется", f.key)),
        None => Ok(()),
    }
}

fn check_defaults(fields: &[Field], at: &str) -> R {
    for f in fields {
        match (f.kind.as_str(), &f.default, &f.options) {
            ("select", Some(Value::String(d)), Some(Options::Fixed(list))) if !list.iter().any(|o| &o.value == d) => {
                return Err(format!("{at}: поле «{}»: default «{d}» — нет среди вариантов", f.key));
            }
            ("number", Some(d), _) => {
                let d = d.as_f64().unwrap_or(0.0);
                if f.min.is_some_and(|m| d < m) || f.max.is_some_and(|m| d > m) {
                    return Err(format!("{at}: поле «{}»: default {d} — вне min…max", f.key));
                }
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_image(files: Files, path: &str, what: &str) -> R {
    let bytes = files(path).ok_or_else(|| format!("{what}: в пакете нет файла {path}"))?;
    if bytes.len() > MAX_ICON {
        return Err(format!("{what}: {path} больше {} КБ", MAX_ICON >> 10));
    }
    if path.ends_with(".png") {
        let mut d = png::Decoder::new(Cursor::new(&bytes[..]));
        let info = d.read_header_info().map_err(|e| format!("{what}: {path} — не PNG ({e})"))?;
        if info.width != info.height || info.width < MIN_PNG {
            return Err(format!("{what}: {path} должен быть квадратным, от {MIN_PNG} px (а он {}×{})", info.width, info.height));
        }
    }
    Ok(())
}

/// Разрешение, которое нужно шагу шаблона (по манифесту, до подстановки). Ссылка, которая начинается с {{поля}},
/// и путь проверяются, когда шаг выполняется
fn step_permission(m: &Manifest, step: &Map<String, Value>, t: &str) -> R {
    let need = match t {
        "hotkey" | "text" => "keyboard".to_string(),
        "run" | "claude" => "shell".to_string(),
        "raycast" => "open:raycast".to_string(),
        "applescript" => {
            let app = step.get("app").and_then(Value::as_str).unwrap_or("");
            let script = step.get("script").and_then(Value::as_str).unwrap_or("");
            // слова проверяются и здесь: {{поле}} станет строкой, а строки не проверяются
            let mut plain = String::new();
            let mut from = 0;
            for (i, j, _) in placeholders(script) {
                plain.push_str(&script[from..i]);
                plain.push_str("\"\"");
                from = j;
            }
            plain.push_str(&script[from..]);
            if let Some(p) = applescript_problem(&plain) {
                return Err(format!("AppleScript: {p}"));
            }
            format!("applescript:{app}")
        }
        "open" => {
            let target = step.get("target").and_then(Value::as_str).unwrap_or("").trim();
            if target.starts_with("{{") {
                return Ok(());
            }
            match link_scheme(target) {
                Some(s) => format!("open:{s}"),
                None if target.starts_with('/') || target.starts_with('~') || target.chars().nth(1) == Some(':') => return Ok(()),
                None if target.is_empty() => return Ok(()),
                None => return Err("открыть программу по имени плагину нельзя — только ссылки, файлы и папки".into()),
            }
        }
        _ => return Ok(()),
    };
    if m.permissions.contains(&need) { Ok(()) } else { Err(format!("нужно разрешение {need}")) }
}

/// Разрешение net:хост покрывает этот хост (*.example.com - поддомены, но не сам example.com)
pub fn net_covers(perm: &str, host: &str) -> bool {
    match perm.strip_prefix("*.") {
        Some(base) => host.ends_with(&format!(".{base}")),
        None => perm == host,
    }
}

// ================================================ // ВЕРСИИ
/// Сравнить версии 1.2.3 и 1.2.3-beta.1 по правилам semver
pub fn semver_cmp(a: &str, b: &str) -> Ordering {
    let split = |v: &str| -> ([u64; 3], Option<String>) {
        let (core, pre) = match v.split_once('-') {
            Some((c, p)) => (c, Some(p.to_string())),
            None => (v, None),
        };
        let mut n = [0u64; 3];
        for (i, p) in core.split('.').take(3).enumerate() {
            n[i] = p.parse().unwrap_or(0);
        }
        (n, pre)
    };
    let ((an, ap), (bn, bp)) = (split(a), split(b));
    an.cmp(&bn).then_with(|| match (ap, bp) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Greater, // 1.0.0 > 1.0.0-beta
        (Some(_), None) => Ordering::Less,
        (Some(a), Some(b)) => {
            let (a, b): (Vec<&str>, Vec<&str>) = (a.split('.').collect(), b.split('.').collect());
            for (x, y) in a.iter().zip(&b) {
                let o = match (x.parse::<u64>(), y.parse::<u64>()) {
                    (Ok(x), Ok(y)) => x.cmp(&y),
                    (Ok(_), Err(_)) => Ordering::Less, // числа ниже слов
                    (Err(_), Ok(_)) => Ordering::Greater,
                    _ => x.cmp(y),
                };
                if o != Ordering::Equal {
                    return o;
                }
            }
            a.len().cmp(&b.len())
        }
    })
}

/// Можно ли поставить сюда (9-е правило): ОС, API, версия против установленной
pub fn check_install(m: &Manifest, os: Os, installed: Option<&str>) -> R {
    check_here(m, os)?;
    if let Some(old) = installed {
        match semver_cmp(&m.version, old) {
            Ordering::Greater => {}
            Ordering::Equal => return Err(format!("{} {} уже установлен", m.name.get(), m.version)),
            Ordering::Less => return Err(format!("Установлен более новый {} {old}, а этот файл — {}", m.name.get(), m.version)),
        }
    }
    Ok(())
}

/// Может ли плагин работать в этой программе на этой ОС
fn check_here(m: &Manifest, os: Os) -> R {
    if !m.os.contains(&os) {
        let list: Vec<&str> = m.os.iter().map(|o| o.name()).collect();
        return Err(format!("Плагин {} — только для {}", m.name.get(), list.join(" и ")));
    }
    if m.api > API {
        let need = api_since(m.api).map_or("версия StreamDeck новее".to_string(), |v| format!("StreamDeck {v} или новее"));
        return Err(format!("Плагин {} написан для API {}: нужна {need}", m.name.get(), m.api));
    }
    Ok(())
}

// ================================================ // ПАКЕТ
/// Распакованный в память .deckling: файлы по путям
#[derive(Debug, Default)]
pub struct Package {
    pub files: BTreeMap<String, Vec<u8>>,
}

/// Мусор, который добавляет Finder при «Сжать»: не считается и не распаковывается
fn is_junk(name: &str) -> bool {
    name.starts_with("__MACOSX/") || name.rsplit('/').next() == Some(".DS_Store")
}

/// Путь файла в архиве: части через /, без абсолютных, пустых частей, «.», «..» и скрытых
pub fn archive_path_ok(name: &str) -> bool {
    !name.is_empty() && !name.contains('\\') && name.split('/').all(|p| !p.is_empty() && !p.starts_with('.') && !p.contains(':'))
}

pub fn read_package(bytes: &[u8]) -> R<Package> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| format!("это не архив .deckling ({e})"))?;
    let mut pkg = Package::default();
    let mut total = 0u64;
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).map_err(|e| format!("архив испорчен ({e})"))?;
        let name = f.name().map_err(|e| format!("архив испорчен ({e})"))?.to_string();
        if is_junk(&name) {
            continue;
        }
        if f.is_symlink() {
            return Err(format!("в пакете ссылка {name}: ссылки нельзя"));
        }
        let path = name.trim_end_matches('/');
        if !archive_path_ok(path) {
            return Err(format!("в пакете недопустимый путь «{name}»: только части через /, без скрытых файлов, «.» и «..»"));
        }
        if f.is_dir() {
            continue;
        }
        if pkg.files.len() >= MAX_FILES {
            return Err(format!("в пакете больше {MAX_FILES} файлов"));
        }
        let limit = if path == "manifest.json" { MAX_MANIFEST } else { MAX_UNPACKED - total };
        let mut data = vec![];
        // читаем не больше разрешённого: заявленному размеру в архиве верить нельзя
        (&mut f).take(limit + 1).read_to_end(&mut data).map_err(|e| format!("{name}: не распаковался ({e})"))?;
        if data.len() as u64 > limit {
            return Err(if path == "manifest.json" {
                format!("manifest.json больше {} КБ", MAX_MANIFEST >> 10)
            } else {
                format!("распакованный плагин больше {} МБ", MAX_UNPACKED >> 20)
            });
        }
        total += data.len() as u64;
        pkg.files.insert(path.to_string(), data);
    }
    if !pkg.files.contains_key("manifest.json") {
        if let Some(inner) = pkg.files.keys().find(|k| k.ends_with("/manifest.json")) {
            return Err(format!("manifest.json лежит в папке ({inner}), а должен — в корне архива"));
        }
        return Err("в пакете нет manifest.json".into());
    }
    Ok(pkg)
}

/// Манифест из байтов: JSON, форма, типы, правила. files - файлы пакета (значки, код)
pub fn parse_manifest(bytes: &[u8], files: Files) -> R<Manifest> {
    let v: Value = serde_json::from_slice(bytes).map_err(|e| format!("manifest.json — не JSON: {e}"))?;
    check_shape(&v)?;
    let m: Manifest = serde_json::from_slice(bytes).map_err(|e| format!("manifest.json: {e}"))?;
    check_rules(&m, files)?;
    Ok(m)
}

// ================================================ // ЧТО ВИДИТ ОКНО
// Тексты уже на языке окна, значки - картинками data:, поля и действия - только этой ОС
#[derive(TS, Serialize, Clone, Debug, PartialEq)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct PluginInfo {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: Option<String>,
    pub author: Option<String>,
    pub homepage: Option<String>,
    pub color: Option<String>,
    pub icon: String, // data: URL; "" - нет (испорченный плагин)
    pub os: Vec<Os>,
    pub app: Option<String>, // программа, с которой он работает
    pub permissions: Vec<PluginPermission>,
    pub actions: Vec<PluginActionInfo>,
    pub settings: Vec<PluginField>, // общие настройки на карточке плагина: поля, secret и oauth (этой ОС)
    pub code: bool,                 // есть свой код (plugin.js): работает своим процессом
    pub problem: Option<String>,    // плагин установлен, но не работает: что с ним
    pub dev: Option<String>,        // из папки разработки (режим разработчика): эта папка
    pub replaces: Option<String>,   // из папки разработки вместо установленного: его версия
    pub app_missing: bool,          // программы, с которой он работает (app), на этом компьютере нет
}

#[derive(TS, Serialize, Clone, Debug, PartialEq)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct PluginPermission {
    pub id: String,           // как в манифесте: open:obsidian
    pub text: String,         // для человека: «Открывать ссылки obsidian://»
    pub warn: Option<String>, // предупреждение: keyboard и shell - по сути полный доступ
}

#[derive(TS, Serialize, Clone, Debug, PartialEq)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct PluginActionInfo {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub icon: Option<String>, // data: URL; None - значок плагина
    pub here: bool,           // работает на этой ОС (шаблоном или кодом)
    pub keyboard: bool,       // жмёт клавиши, печатает или запускает команду Raycast (окна двигает): «Проверить» в окне ждёт 2 с, чтобы успеть переключиться
    pub voice: bool,          // шаблон открывает Claude Code (шаг claude): «Проверить» в удержании держит 6 с - успеть сказать
    pub indicator: bool,      // зажигает светодиод из кода: окно добавляет в форму поле «Светодиод» (led действия)
    pub fields: Vec<PluginField>,
}

#[derive(TS, Serialize, Deserialize, Clone, Debug, PartialEq)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct PluginField {
    pub key: String,
    #[serde(rename = "type")]
    pub kind: String, // text, number, toggle, select, folder, file, color, hotkey, led
    pub label: String,
    pub hint: Option<String>,
    pub required: bool,
    pub default: Option<Value>,
    pub placeholder: Option<String>,
    pub multiline: bool,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub step: Option<f64>,
    pub unit: Option<String>,
    pub options: Vec<PluginChoice>, // пусто у списка из кода (list)
    pub list: Option<String>,       // список строит код плагина: окно просит его командой plugin_list
    pub custom: bool,
    pub extensions: Vec<String>,
    pub redirect: Option<String>, // у oauth со своим Client ID человека: адрес возврата, который он вписывает в своё приложение у сервиса
}

#[derive(TS, Serialize, Deserialize, Clone, Debug, PartialEq)]
#[ts(export)]
pub struct PluginChoice {
    pub value: String,
    pub label: String,
    pub hint: Option<String>,
}

/// Что показать перед установкой: плагин, какая версия уже стоит и какие разрешения новые
#[derive(TS, Serialize, Clone, Debug, PartialEq)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct PluginPreview {
    pub plugin: PluginInfo,
    pub installed: Option<String>, // версия, которую заменит
    pub added: Vec<String>,        // id разрешений, которых у установленной не было (все - при первой установке)
}

/// Разрешение словами (PLUGINS.md, «Permissions»): текст и предупреждение
/// Программы, через которые AppleScript может всё: терминалы набирают команды, System Events жмёт клавиши,
/// Finder и редакторы скриптов работают с файлами и другими программами. Окно установки предупреждает о них, как о shell
/// (решение 0.15.0: проверка скрипта по словам остаётся, своей подписи у процесса плагина пока нет)
const ALMIGHTY: &[&str] = &[
    "com.apple.Terminal", "com.googlecode.iterm2", "com.mitchellh.ghostty", "dev.warp.Warp-Stable", "net.kovidgoyal.kitty",
    "io.alacritty", "com.github.wez.wezterm", "co.zeit.hyper", "com.apple.systemevents", "com.apple.finder",
    "com.apple.ScriptEditor2", "com.apple.Automator", "com.apple.shortcuts", "com.apple.shortcuts.events",
    "com.latenightsw.ScriptDebugger8", "com.apple.dt.Xcode", "com.microsoft.VSCode", "com.todesktop.230313mzl4w4u92",
];

fn almighty(bundle: &str) -> bool {
    ALMIGHTY.iter().any(|b| b.eq_ignore_ascii_case(bundle))
}

fn permission_words(m: &Manifest, p: &str, os: Os) -> PluginPermission {
    permission_text(m.app.as_ref(), p, os)
}

/// Разрешение словами по одной строке и программе плагина (каталог знает только их, манифеста у него нет)
pub fn permission_text(app: Option<&AppRef>, p: &str, os: Os) -> PluginPermission {
    let (text, warn) = if p == "keyboard" {
        ("Нажимать клавиши и печатать текст в любой программе".to_string(), Some("Это столько же, сколько может человек за клавиатурой"))
    } else if p == "shell" {
        ("Выполнять команды на этом компьютере".to_string(), Some("Это полный доступ к файлам и программам"))
    } else if let Some(s) = p.strip_prefix("open:") {
        let extra = if s == "raycast" { " и команды Raycast" } else { "" };
        (format!("Открывать ссылки {s}://{extra}"), None)
    } else if let Some(b) = p.strip_prefix("applescript:") {
        let warn = almighty(b).then_some("Через неё можно выполнять команды и управлять другими программами — это почти полный доступ");
        (format!("Управлять программой {}", program_name(app, b)), warn)
    } else if let Some(h) = p.strip_prefix("net:") {
        match h.strip_prefix("*.") {
            Some(base) => (format!("Обращаться к адресам *.{base}"), None),
            None => (format!("Обращаться к {h}"), None),
        }
    } else if let Some((write, root, parts)) = fs_permission(p) {
        let root = match (root, os) {
            ("{home}", _) => "~",
            ("{appData}", Os::Mac) => "Application Support",
            ("{appData}", Os::Windows) => "AppData",
            _ => "Документы",
        };
        let path = std::iter::once(root).chain(parts).collect::<Vec<_>>().join("/");
        (if write { format!("Читать и менять файлы в {path}") } else { format!("Читать {path}") }, None)
    } else {
        (p.to_string(), None)
    };
    PluginPermission { id: p.to_string(), text, warn: warn.map(String::from) }
}

fn data_url(path: &str, bytes: &[u8]) -> String {
    let kind = if path.ends_with(".png") { "image/png" } else { "image/svg+xml" };
    format!("data:{kind};base64,{}", base64(bytes))
}

pub fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            out.push(if i <= c.len() { T[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

fn field_info(f: &Field) -> PluginField {
    let options = match &f.options {
        Some(Options::Fixed(list)) => {
            list.iter().map(|o| PluginChoice { value: o.value.clone(), label: o.label.get().to_string(), hint: text(&o.hint) }).collect()
        }
        _ => vec![],
    };
    PluginField {
        key: f.key.clone(),
        kind: f.kind.clone(),
        label: f.label.get().to_string(),
        hint: text(&f.hint),
        required: f.required,
        default: f.default.clone(),
        placeholder: text(&f.placeholder),
        multiline: f.multiline,
        min: f.min,
        max: f.max,
        step: f.step,
        unit: text(&f.unit),
        options,
        list: match &f.options {
            Some(Options::List { list }) => Some(list.clone()),
            _ => None,
        },
        custom: f.custom,
        extensions: f.extensions.clone().unwrap_or_default(),
        // адрес возврата нужен человеку, только если приложение у сервиса - его (Client ID из поля настроек: {{поле}});
        // Client ID автора плагина зашит в манифест - адрес автор уже вписал сам, человеку показывать нечего
        redirect: (f.kind == "oauth" && f.client_id.as_deref().is_some_and(|c| c.contains("{{"))).then(|| crate::oauth::REDIRECT.to_string()),
    }
}

pub fn info(m: &Manifest, files: Files, os: Os) -> PluginInfo {
    let icon = |p: &str| files(p).map(|b| data_url(p, &b));
    PluginInfo {
        id: m.id.clone(),
        name: m.name.get().to_string(),
        version: m.version.clone(),
        description: text(&m.description),
        author: m.author.clone(),
        homepage: m.homepage.clone(),
        color: m.color.clone(),
        icon: icon(&m.icon).unwrap_or_default(),
        os: m.os.clone(),
        app: m.app.as_ref().map(|a| a.name.clone()),
        permissions: m.permissions.iter().map(|p| permission_words(m, p, os)).collect(),
        actions: m
            .actions
            .iter()
            .map(|a| PluginActionInfo {
                id: a.id.clone(),
                name: a.name.get().to_string(),
                description: text(&a.description),
                icon: a.icon.as_deref().and_then(icon),
                here: m.action_os(a).contains(&os) && (a.run.as_ref().and_then(|t| t.for_os(os)).is_some() || m.main.is_some()),
                keyboard: match a.run.as_ref().and_then(|t| t.for_os(os)) {
                    Some(steps) => steps.iter().any(|s| matches!(s.get("type").and_then(Value::as_str), Some("hotkey" | "text" | "raycast"))),
                    // код может нажать клавиши или запустить команду Raycast, если ему можно
                    None => m.permissions.iter().any(|p| p == "keyboard" || p == "open:raycast"),
                },
                voice: a.run.as_ref().and_then(|t| t.for_os(os)).is_some_and(|steps| {
                    steps.iter().any(|s| s.get("type").and_then(Value::as_str) == Some("claude") && s.get("voice") != Some(&Value::Bool(false)))
                }),
                indicator: a.indicator,
                fields: a.fields.iter().filter(|f| f.here(os)).map(field_info).collect(),
            })
            .collect(),
        settings: m.settings.iter().filter(|f| f.here(os)).map(field_info).collect(),
        code: m.main.is_some(),
        problem: check_here(m, os).err(),
        dev: None,
        replaces: None,
        app_missing: false,
    }
}

/// Плагин, который не прочитался: в списке он есть, чтобы его можно было удалить
fn broken(id: &str, problem: String) -> PluginInfo {
    PluginInfo {
        id: id.to_string(),
        name: id.to_string(),
        version: String::new(),
        description: None,
        author: None,
        homepage: None,
        color: None,
        icon: String::new(),
        os: vec![],
        app: None,
        permissions: vec![],
        actions: vec![],
        settings: vec![],
        code: false,
        problem: Some(problem),
        dev: None,
        replaces: None,
        app_missing: false,
    }
}

// ================================================ // УСТАНОВЛЕННЫЕ
#[derive(Debug)]
pub struct Installed {
    pub manifest: Manifest,
    pub info: PluginInfo,
    pub dir: PathBuf, // распакованный пакет
}

#[derive(Default)]
struct Registry {
    root: PathBuf,
    ok: BTreeMap<String, Arc<Installed>>,
    broken: BTreeMap<String, String>, // папка - почему не прочиталась
    dev: Vec<DevEntry>,               // папки разработки (только в режиме разработчика), по порядку подключения
}

/// Папка разработки: прочитанный из неё плагин или почему не прочитался
struct DevEntry {
    folder: PathBuf,
    plugin: Result<Arc<Installed>, String>,
}

fn registry() -> &'static RwLock<Registry> {
    static R: OnceLock<RwLock<Registry>> = OnceLock::new();
    R.get_or_init(|| RwLock::new(Registry::default()))
}

/// Файлы установленного плагина - с диска (только внутри его папки)
fn disk_files(dir: &Path) -> impl Fn(&str) -> Option<Vec<u8>> + '_ {
    move |p: &str| if archive_path_ok(p) { fs::read(dir.join(p)).ok() } else { None }
}

/// Прочитать установленные плагины. Ответ - что сказать в журнал
pub fn init(root: PathBuf) -> Vec<String> {
    let mut notes = vec![];
    let mut reg = Registry { root: root.clone(), ..Default::default() };
    // прерванная установка: .old-<id> без <id> - вернуть, остальное служебное - убрать
    if let Ok(dir) = fs::read_dir(&root) {
        for e in dir.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if let Some(id) = name.strip_prefix(".old-") {
                if !root.join(id).exists() {
                    let _ = fs::rename(e.path(), root.join(id));
                    continue;
                }
            }
            if name.starts_with(".new-") || name.starts_with(".old-") {
                let _ = fs::remove_dir_all(e.path());
            }
        }
    }
    if let Ok(dir) = fs::read_dir(&root) {
        for e in dir.flatten() {
            let id = e.file_name().to_string_lossy().to_string();
            if id.starts_with('.') || !e.path().is_dir() {
                continue;
            }
            let dir = e.path();
            let files = disk_files(&dir);
            let loaded = fs::read(dir.join("manifest.json"))
                .map_err(|e| format!("нет manifest.json ({e})"))
                .and_then(|b| parse_manifest(&b, &files))
                .and_then(|m| if m.id == id { Ok(m) } else { Err(format!("в папке {id} лежит плагин {}", m.id)) });
            match loaded {
                Ok(m) => {
                    let info = info(&m, &files, Os::here());
                    notes.push(format!("plugin {} {} loaded{}", m.id, m.version, info.problem.as_ref().map_or(String::new(), |p| format!(", but: {p}"))));
                    reg.ok.insert(id, Arc::new(Installed { manifest: m, info, dir: dir.clone() }));
                }
                Err(e) => {
                    notes.push(format!("plugin {id} is broken: {e}"));
                    reg.broken.insert(id, e);
                }
            }
        }
    }
    *registry().write().unwrap_or_else(|e| e.into_inner()) = reg;
    notes
}

/// Плагин по id: из папки разработки, если она подключена, иначе установленный
pub fn get(id: &str) -> Option<Arc<Installed>> {
    let reg = registry().read().unwrap_or_else(|e| e.into_inner());
    reg.dev.iter().find_map(|d| d.plugin.as_ref().ok().filter(|p| p.manifest.id == id).cloned()).or_else(|| reg.ok.get(id).cloned())
}

/// Установленные и из папок разработки - для окна. Установленный, которого заменяет папка, - только папкой
pub fn list() -> Vec<PluginInfo> {
    let reg = registry().read().unwrap_or_else(|e| e.into_inner());
    let dev: BTreeSet<&str> = reg.dev.iter().filter_map(|d| d.plugin.as_ref().ok()).map(|p| p.manifest.id.as_str()).collect();
    let mut out: Vec<PluginInfo> = reg.ok.values().filter(|p| !dev.contains(p.manifest.id.as_str())).map(|p| here_info(p)).collect();
    out.extend(reg.broken.iter().map(|(id, e)| broken(id, format!("Плагин не прочитался: {e}"))));
    for d in &reg.dev {
        out.push(match &d.plugin {
            Ok(p) => PluginInfo { replaces: reg.ok.get(&p.manifest.id).map(|o| o.manifest.version.clone()), ..here_info(p) },
            Err(e) => PluginInfo { dev: Some(d.folder.display().to_string()), ..broken(&dev_key(&d.folder), e.clone()) },
        });
    }
    out
}

/// Сведения для окна с тем, что меняется без переустановки: есть ли на компьютере программа плагина
fn here_info(p: &Installed) -> PluginInfo {
    PluginInfo { app_missing: p.manifest.app.as_ref().is_some_and(|a| !app_found(a)), ..p.info.clone() }
}

// ================================================ // ПАПКИ РАЗРАБОТКИ
// Режим разработчика (dev.rs): плагин читается прямо из папки, где его пишут, - без .deckling и установки. Проверки
// те же, что при установке (кроме версии: её не сравнивают). Код плагина запускается из этой же папки. Папку программа
// читает, только когда её подключили или попросили «Обновить» (кнопка на карточке, deckling dev после сборки), -
// диск сама не опрашивает.

/// id для окна у папки, из которой плагин не прочитался: настоящего id у неё нет
pub fn dev_key(folder: &Path) -> String {
    format!("dev:{}", folder.display())
}

fn load_dev(folder: &Path) -> R<Arc<Installed>> {
    let files = disk_files(folder);
    let bytes = fs::read(folder.join("manifest.json")).map_err(|e| format!("в папке {} нет manifest.json ({e})", folder.display()))?;
    let m = parse_manifest(&bytes, &files)?;
    check_here(&m, Os::here())?;
    let info = PluginInfo { dev: Some(folder.display().to_string()), ..info(&m, &files, Os::here()) };
    Ok(Arc::new(Installed { manifest: m, info, dir: folder.to_path_buf() }))
}

/// Второй папке с тем же id - отказ: какой из двух брать, было бы непонятно
fn load_dev_unique(folder: &Path, before: &[DevEntry]) -> R<Arc<Installed>> {
    let p = load_dev(folder)?;
    match before.iter().find(|d| d.plugin.as_ref().is_ok_and(|o| o.manifest.id == p.manifest.id)) {
        Some(d) => Err(format!("плагин {} уже подключён из папки {}", p.manifest.id, d.folder.display())),
        None => Ok(p),
    }
}

/// Какие папки разработки подключены (режим выключен - никаких). Уже прочитанные не перечитываются.
/// Ответ - id плагинов, которых это коснулось (их процессы надо перезапустить), и что сказать в журнал
pub fn set_dev(folders: &[PathBuf]) -> (BTreeSet<String>, Vec<String>) {
    let mut reg = registry().write().unwrap_or_else(|e| e.into_inner());
    let mut old = std::mem::take(&mut reg.dev);
    let (mut changed, mut notes) = (BTreeSet::new(), vec![]);
    let mut next: Vec<DevEntry> = vec![];
    for f in folders {
        let entry = match old.iter().position(|d| &d.folder == f) {
            Some(i) => old.remove(i),
            None => {
                let plugin = load_dev_unique(f, &next);
                notes.push(dev_note(f, &plugin));
                if let Ok(p) = &plugin {
                    changed.insert(p.manifest.id.clone());
                }
                DevEntry { folder: f.clone(), plugin }
            }
        };
        next.push(entry);
    }
    for d in old {
        if let Ok(p) = d.plugin {
            notes.push(format!("plugin {} from {} unlinked", p.manifest.id, d.folder.display()));
            changed.insert(p.manifest.id.clone());
        }
    }
    reg.dev = next;
    (changed, notes)
}

/// Прочитать папку разработки заново («Обновить»). Ответ - id, которых это коснулось (был и стал), и что сказать в журнал
pub fn reload_dev(folder: &Path) -> (BTreeSet<String>, Option<String>) {
    let mut reg = registry().write().unwrap_or_else(|e| e.into_inner());
    let Some(i) = reg.dev.iter().position(|d| d.folder == folder) else { return (BTreeSet::new(), None) };
    let mut changed = BTreeSet::new();
    if let Ok(p) = &reg.dev[i].plugin {
        changed.insert(p.manifest.id.clone());
    }
    let plugin = load_dev_unique(folder, &reg.dev[..i]);
    let note = dev_note(folder, &plugin);
    if let Ok(p) = &plugin {
        changed.insert(p.manifest.id.clone());
    }
    reg.dev[i].plugin = plugin;
    (changed, Some(note))
}

fn dev_note(folder: &Path, p: &R<Arc<Installed>>) -> String {
    match p {
        Ok(p) => format!("plugin {} {} loaded from {} (developer mode)", p.manifest.id, p.manifest.version, folder.display()),
        Err(e) => format!("plugin folder {} is broken: {e}", folder.display()),
    }
}

// ================================================ // ПРОГРАММА ПЛАГИНА
// app в манифесте: есть ли программа на этом компьютере. macOS - по bundle id или по тому, кто открывает ссылки
// scheme:, Windows - только по схеме (в реестре HKEY_CLASSES_ROOT\<схема> с «URL Protocol»). Только для карточки
// («Spotify не найден на этом компьютере») - ставить и выполнять плагин это не мешает (PLUGINS.md, «app»)
#[cfg(target_os = "macos")]
pub fn app_found(a: &AppRef) -> bool {
    use objc2_app_kit::NSWorkspace;
    use objc2_foundation::{NSString, NSURL};
    let ws = NSWorkspace::sharedWorkspace();
    if a.bundle_id.as_deref().is_some_and(|b| ws.URLForApplicationWithBundleIdentifier(&NSString::from_str(b)).is_some()) {
        return true;
    }
    a.scheme.as_deref().is_some_and(|s| {
        NSURL::URLWithString(&NSString::from_str(&format!("{s}://"))).is_some_and(|url| ws.URLForApplicationToOpenURL(&url).is_some())
    })
}

#[cfg(windows)]
pub fn app_found(a: &AppRef) -> bool {
    use windows::core::HSTRING;
    use windows::Win32::System::Registry::{RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CLASSES_ROOT, KEY_READ};
    let Some(s) = a.scheme.as_deref() else { return true }; // без схемы на Windows не узнать: не пугать человека
    unsafe {
        let mut key = HKEY::default();
        if RegOpenKeyExW(HKEY_CLASSES_ROOT, &HSTRING::from(s), None, KEY_READ, &mut key).0 != 0 {
            return false;
        }
        let found = RegQueryValueExW(key, &HSTRING::from("URL Protocol"), None, None, None, None).0 == 0;
        let _ = RegCloseKey(key);
        found
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
pub fn app_found(_a: &AppRef) -> bool {
    true
}

/// Название плагина для человека; не установлен - его id
pub fn name(id: &str) -> String {
    get(id).map_or(id.to_string(), |p| p.info.name.clone())
}

/// Название действия плагина для журнала: «Spotify: Пауза / играть»; плагина нет - по id
pub fn title(plugin: &str, action: &str) -> String {
    match get(plugin) {
        Some(p) => match p.manifest.action(action) {
            Some(a) => format!("{}: {}", p.info.name, a.name.get()),
            None => format!("{}: {action}", p.info.name),
        },
        None if plugin.is_empty() => "действие плагина".into(),
        None => format!("плагин {plugin}"),
    }
}

/// Прочитать .deckling и проверить целиком (как при установке) - для окна перед установкой
fn open_package(path: &Path) -> R<(Package, Manifest)> {
    let size = fs::metadata(path).map_err(|e| format!("Не открыть {}: {e}", path.display()))?.len();
    if size > MAX_FILE {
        return Err(format!("Файл больше {} МБ — это не плагин", MAX_FILE >> 20));
    }
    let bytes = fs::read(path).map_err(|e| format!("Не прочитать {}: {e}", path.display()))?;
    open_bytes(&bytes)
}

/// Пакет из байтов (вшитые в программу плагины - shipped.rs): распаковать и проверить, как файл
pub fn open_bytes(bytes: &[u8]) -> R<(Package, Manifest)> {
    let pkg = read_package(bytes).map_err(|e| format!("Плагин испорчен: {e}"))?;
    let files = |p: &str| pkg.files.get(p).cloned();
    let m = parse_manifest(&pkg.files["manifest.json"], &files).map_err(|e| format!("Плагин испорчен: {e}"))?;
    Ok((pkg, m))
}

/// Версия установленного плагина (не из папки разработки); не установлен - None
pub fn installed_version(id: &str) -> Option<String> {
    registry().read().unwrap_or_else(|e| e.into_inner()).ok.get(id).map(|p| p.manifest.version.clone())
}

pub fn preview(path: &Path) -> R<PluginPreview> {
    let (pkg, m) = open_package(path)?;
    let old = get(&m.id);
    check_install(&m, Os::here(), old.as_ref().map(|o| o.manifest.version.as_str()))?;
    let files = |p: &str| pkg.files.get(p).cloned();
    let added = m.permissions.iter().filter(|p| old.as_ref().is_none_or(|o| !o.manifest.permissions.contains(p))).cloned().collect();
    let plugin = PluginInfo { app_missing: m.app.as_ref().is_some_and(|a| !app_found(a)), ..info(&m, &files, Os::here()) };
    Ok(PluginPreview { plugin, installed: old.map(|o| o.manifest.version.clone()), added })
}

/// Поставить или обновить: распаковать рядом (.new-<id>), потом заменить старую папку целиком.
/// Ответ - плагин и версия, которую он заменил
pub fn install(path: &Path) -> R<(PluginInfo, Option<String>)> {
    let (pkg, m) = open_package(path)?;
    install_package(pkg, m)
}

/// Поставить уже прочитанный и проверенный пакет (из файла или вшитый в программу)
pub fn install_package(pkg: Package, m: Manifest) -> R<(PluginInfo, Option<String>)> {
    let old = get(&m.id);
    check_install(&m, Os::here(), old.as_ref().map(|o| o.manifest.version.as_str()))?;
    let root = registry().read().unwrap_or_else(|e| e.into_inner()).root.clone();
    let fail = |e: std::io::Error| format!("Не удалось записать плагин в {}: {e}", root.display());
    fs::create_dir_all(&root).map_err(fail)?;
    let (dir, new, prev) = (root.join(&m.id), root.join(format!(".new-{}", m.id)), root.join(format!(".old-{}", m.id)));
    let _ = fs::remove_dir_all(&new);
    for (p, data) in &pkg.files {
        let to = new.join(p);
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent).map_err(fail)?;
        }
        fs::write(&to, data).map_err(fail)?;
    }
    let _ = fs::remove_dir_all(&prev);
    if dir.exists() {
        fs::rename(&dir, &prev).map_err(fail)?;
    }
    if let Err(e) = fs::rename(&new, &dir) {
        let _ = fs::rename(&prev, &dir); // вернуть, как было
        return Err(fail(e));
    }
    let _ = fs::remove_dir_all(&prev);
    let files = disk_files(&dir);
    let info = info(&m, &files, Os::here());
    let mut reg = registry().write().unwrap_or_else(|e| e.into_inner());
    reg.broken.remove(&m.id);
    reg.ok.insert(m.id.clone(), Arc::new(Installed { manifest: m, info: info.clone(), dir: dir.clone() }));
    Ok((info, old.map(|o| o.manifest.version.clone())))
}

/// Удалить плагин. Кнопки с его действиями остаются как есть. Ответ - его название
pub fn remove(id: &str) -> R<String> {
    if !is_plugin_id(id) && !registry().read().unwrap_or_else(|e| e.into_inner()).broken.contains_key(id) {
        return Err(format!("Нет такого плагина: {id}"));
    }
    let mut reg = registry().write().unwrap_or_else(|e| e.into_inner());
    let name = reg.ok.get(id).map_or(id.to_string(), |p| p.info.name.clone());
    let dir = reg.root.join(id);
    if dir.exists() {
        fs::remove_dir_all(&dir).map_err(|e| format!("Не удалось удалить {}: {e}", dir.display()))?;
    }
    reg.ok.remove(id);
    reg.broken.remove(id);
    Ok(name)
}

/// Шаги действия плагина на кнопке. Ошибка - для человека: плагин выключен, не установлен, поле не заполнено…
pub fn plan(cfg: &Config, plugin: &str, action: &str, settings: &Map<String, Value>) -> R<Plan> {
    if plugin.is_empty() {
        return Err("плагин не выбран".into());
    }
    let Some(p) = get(plugin) else {
        return Err("плагин не установлен: поставь его на вкладке «Плагины»".into());
    };
    if !cfg.plugins.get(plugin).is_none_or(|c| c.enabled) {
        return Err("плагин выключен на вкладке «Плагины»".into());
    }
    if let Some(problem) = &p.info.problem {
        return Err(problem.clone());
    }
    steps_for(&p.manifest, action, settings, Os::here(), &picked_paths(cfg, &p.manifest), &Roots::here())
}

/// Можно ли выполнять код этого установленного плагина сейчас: включён, работает здесь, с кодом
pub fn check_usable(cfg: &Config, p: &Installed) -> R {
    if !cfg.plugins.get(&p.manifest.id).is_none_or(|c| c.enabled) {
        return Err("плагин выключен на вкладке «Плагины»".into());
    }
    if let Some(problem) = &p.info.problem {
        return Err(problem.clone());
    }
    if p.manifest.main.is_none() {
        return Err("у плагина нет кода".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::Write;

    /// Шаги шаблона (код - пустой список)
    fn steps_of(m: &Manifest, action: &str, settings: &Map<String, Value>, os: Os, picked: &[PathBuf], roots: &Roots) -> R<Vec<Step>> {
        steps_for(m, action, settings, os, picked, roots).map(|p| match p {
            Plan::Steps(s) => s,
            Plan::Code => vec![],
        })
    }

    fn manifest(v: Value) -> Manifest {
        let bytes = serde_json::to_vec(&v).unwrap();
        let files = |p: &str| (p == "icon.svg" || p == "act.svg").then(|| b"<svg xmlns='http://www.w3.org/2000/svg'/>".to_vec());
        parse_manifest(&bytes, &files).unwrap_or_else(|e| panic!("{e}"))
    }

    fn base() -> Value {
        json!({"id": "com.example.test", "name": {"en": "Test", "ru": "Тест"}, "version": "1.0.0", "api": 1, "os": ["mac", "windows"],
               "icon": "icon.svg", "actions": [{"id": "a", "name": "A", "run": [{"type": "media", "key": "mute"}]}]})
    }

    /// v с заменой по пути: ["actions", "0", "run"]; номер за концом списка - добавить
    fn with(mut v: Value, path: &[&str], x: Value) -> Value {
        let (last, head) = path.split_last().unwrap();
        let mut cur = &mut v;
        for p in head {
            cur = match p.parse::<usize>() {
                Ok(n) => &mut cur[n],
                Err(_) => &mut cur[*p],
            };
        }
        match last.parse::<usize>() {
            Ok(n) => {
                let a = cur.as_array_mut().unwrap();
                if n < a.len() { a[n] = x } else { a.push(x) }
            }
            Err(_) => drop(cur.as_object_mut().unwrap().insert(last.to_string(), x)),
        }
        v
    }

    fn rules(v: Value) -> R {
        let bytes = serde_json::to_vec(&v).unwrap();
        let files = |p: &str| (p == "icon.svg").then(|| b"<svg/>".to_vec());
        parse_manifest(&bytes, &files).map(|_| ())
    }

    #[test]
    fn texts_in_window_language() {
        let m = manifest(base());
        assert_eq!(m.name.get(), "Тест");
        let t: Text = serde_json::from_str(r#"{"de": "Erst", "en": "Eng"}"#).unwrap();
        assert_eq!(t.get(), "Eng");
        let t: Text = serde_json::from_str(r#"{"pt": "Primeiro", "de": "Zweite"}"#).unwrap();
        assert_eq!(t.get(), "Primeiro"); // первый по порядку из файла
        let t: Text = serde_json::from_str(r#""Одна строка""#).unwrap();
        assert_eq!(t.get(), "Одна строка");
    }

    #[test]
    fn patterns_like_the_schema() {
        assert!(is_plugin_id("deckling.spotify") && is_plugin_id("com.example.my-app"));
        assert!(!is_plugin_id("spotify") && !is_plugin_id("Com.example") && !is_plugin_id("com..x") && !is_plugin_id("com.1x"));
        assert!(is_semver("1.2.3") && is_semver("0.0.1-beta.1") && is_semver("10.20.30-rc-1"));
        assert!(!is_semver("1.2") && !is_semver("01.2.3") && !is_semver("1.2.3-") && !is_semver("1.2.3-a..b") && !is_semver("v1.2.3"));
        assert!(is_pkg_path("icon.svg") && is_pkg_path("images/on.png") && is_pkg_path("_x/a-b.c.png"));
        assert!(!is_pkg_path("/icon.svg") && !is_pkg_path("../x.svg") && !is_pkg_path(".hidden/x") && !is_pkg_path("a//b") && !is_pkg_path("a\\b"));
        assert!(is_permission("open:obsidian") && is_permission("applescript:com.spotify.client") && is_permission("net:api.spotify.com"));
        assert!(is_permission("net:*.example.com") && is_permission("net:localhost:8080") && is_permission("fs.read:{appData}/obsidian/obsidian.json"));
        assert!(is_permission("fs.write:{documents}") && is_permission("keyboard"));
        assert!(!is_permission("net:-x.com") && !is_permission("net:x.com:123456") && !is_permission("fs.read:/etc/passwd"));
        assert!(!is_permission("fs.read:{home}/../x") && !is_permission("open:Obsidian") && !is_permission("files"));
        assert!(is_lang("en") && is_lang("pt-BR") && !is_lang("EN") && !is_lang("e"));
    }

    #[test]
    fn shape_errors_say_where() {
        let e = |v: Value| check_shape(&v).unwrap_err();
        assert!(check_shape(&base()).is_ok());
        assert_eq!(e(with(base(), &["extra"], json!(1))), "manifest.json: лишнее свойство «extra»");
        assert!(e(with(base(), &["actions", "0", "run", "0", "key"], json!("louder"))).starts_with("actions[0].run[0].key: «louder» — нет такого варианта"));
        assert_eq!(e(with(base(), &["actions", "0", "run", "0"], json!({"type": "media"}))), "actions[0].run[0]: у шага media нет обязательного свойства «key»");
        assert_eq!(e(with(base(), &["actions", "0", "run", "0"], json!({"type": "plugin"}))), "actions[0].run[0].type: «plugin» — нет такого шага");
        assert!(e(with(base(), &["actions", "0", "fields"], json!([{"key": "x", "type": "secret", "label": "X"}]))).contains("нет такого поля у действия"));
        assert!(e(with(base(), &["actions"], json!([{"id": "a", "name": "A"}]))).contains("нет шаблона run"));
        // {{поле}} целиком - вместо числа можно
        let ok = with(base(), &["actions", "0"], json!({"id": "a", "name": "A", "fields": [{"key": "n", "type": "led", "label": "LED"}],
            "run": [{"type": "led", "led": "{{n}}", "color": "{{ n }}"}]}));
        assert!(check_shape(&ok).is_ok());
    }

    #[test]
    fn rules_beyond_the_schema() {
        let act = |a: Value| with(base(), &["actions", "0"], a);
        // 1. повторы
        assert!(rules(with(base(), &["actions", "1"], json!({"id": "a", "name": "B", "run": [{"type": "ledsAuto"}]}))).unwrap_err().contains("«a» повторяется"));
        // 2. поле есть и подходит
        let e = rules(act(json!({"id": "a", "name": "A", "run": [{"type": "open", "target": "https://x.com/{{q}}"}]}))).unwrap_err();
        assert!(e.contains("у действия нет такого поля"), "{e}");
        let e = rules(act(json!({"id": "a", "name": "A", "fields": [{"key": "n", "type": "text", "label": "N"}],
            "run": [{"type": "delay", "ms": "{{n}}"}]}))).unwrap_err();
        assert!(e.contains("сюда не подходит"), "{e}");
        // 3. разрешения
        let e = rules(act(json!({"id": "a", "name": "A", "run": [{"type": "hotkey", "keys": "cmd+c"}]}))).unwrap_err();
        assert!(e.contains("нужно разрешение keyboard"), "{e}");
        let e = rules(act(json!({"id": "a", "name": "A", "run": [{"type": "open", "target": "obsidian://open"}]}))).unwrap_err();
        assert!(e.contains("open:obsidian"), "{e}");
        let e = rules(act(json!({"id": "a", "name": "A", "run": [{"type": "open", "target": "Safari"}]}))).unwrap_err();
        assert!(e.contains("по имени"), "{e}");
        let e = rules(with(act(json!({"id": "a", "name": "A", "os": ["mac"], "run": [{"type": "applescript", "app": "com.x.y", "script": "do shell script \"ls\""}]})),
            &["permissions"], json!(["applescript:com.x.y"]))).unwrap_err();
        assert!(e.contains("«shell»"), "{e}");
        // 4. только macOS
        let e = rules(with(act(json!({"id": "a", "name": "A", "run": [{"type": "applescript", "app": "com.x.y", "script": "play"}]})),
            &["permissions"], json!(["applescript:com.x.y"]))).unwrap_err();
        assert!(e.contains("только на macOS"), "{e}");
        assert!(rules(with(act(json!({"id": "a", "name": "A", "run": {"mac": [{"type": "applescript", "app": "com.x.y", "script": "play"}],
            "windows": [{"type": "media", "key": "playPause"}]}})), &["permissions"], json!(["applescript:com.x.y"]))).is_ok());
        // 5. для каждой ОС - шаблон
        let e = rules(act(json!({"id": "a", "name": "A", "run": {"mac": [{"type": "ledsAuto"}]}}))).unwrap_err();
        assert!(e.contains("для Windows нет ни шаблона, ни кода"), "{e}");
        // 6. файлы
        assert!(rules(with(base(), &["icon"], json!("nope.svg"))).unwrap_err().contains("нет файла nope.svg"));
        // 7. default
        let e = rules(act(json!({"id": "a", "name": "A", "fields": [{"key": "s", "type": "select", "label": "S", "default": "z",
            "options": [{"value": "a", "label": "A"}]}], "run": [{"type": "ledsAuto"}]}))).unwrap_err();
        assert!(e.contains("нет среди вариантов"), "{e}");
        let e = rules(act(json!({"id": "a", "name": "A", "fields": [{"key": "n", "type": "number", "label": "N", "default": 9, "max": 5}],
            "run": [{"type": "ledsAuto"}]}))).unwrap_err();
        assert!(e.contains("вне min…max"), "{e}");
    }

    #[test]
    fn install_checks() {
        let m = manifest(base());
        assert!(check_install(&m, Os::Mac, None).is_ok());
        assert!(check_install(&m, Os::Mac, Some("0.9.9")).is_ok());
        assert_eq!(check_install(&m, Os::Mac, Some("1.0.0")).unwrap_err(), "Тест 1.0.0 уже установлен");
        assert!(check_install(&m, Os::Mac, Some("1.0.1")).unwrap_err().contains("более новый"));
        let mac = manifest(with(base(), &["os"], json!(["mac"])));
        assert_eq!(check_install(&mac, Os::Windows, None).unwrap_err(), "Плагин Тест — только для macOS");
        // API 2 - с 0.17.0; API новее программы - отказ с понятной причиной
        assert!(check_install(&manifest(with(base(), &["api"], json!(2))), Os::Mac, None).is_ok());
        let newer = manifest(with(base(), &["api"], json!(3)));
        assert_eq!(check_install(&newer, Os::Mac, None).unwrap_err(), "Плагин Тест написан для API 3: нужна версия StreamDeck новее");
        assert_eq!(api_since(2), Some("0.17.0"));
        // код и индикатор ставятся с 0.15.0; действие без шаблона - кодом
        let code = with(with(base(), &["main"], json!("plugin.js")), &["actions", "0", "indicator"], json!(true));
        let code = with(code, &["actions", "1"], json!({"id": "b", "name": "B", "fields": [{"key": "x", "type": "text", "label": "Икс", "required": true}]}));
        let bytes = serde_json::to_vec(&code).unwrap();
        let files = |p: &str| (p == "icon.svg" || p == "plugin.js").then(|| b"x".to_vec());
        let m = parse_manifest(&bytes, &files).unwrap();
        assert!(check_install(&m, Os::Mac, None).is_ok());
        let info = info(&m, &files, Os::Mac);
        assert!(info.code && info.actions[0].indicator && info.actions[1].here && info.problem.is_none());
        let (roots, s) = (Roots::here(), |v: Value| v.as_object().unwrap().clone());
        assert_eq!(steps_for(&m, "b", &s(json!({"x": "1"})), Os::Mac, &[], &roots).unwrap(), Plan::Code);
        assert_eq!(steps_for(&m, "b", &s(json!({})), Os::Mac, &[], &roots).unwrap_err(), "заполни поле «Икс»");
    }

    #[test]
    fn versions() {
        assert_eq!(semver_cmp("1.0.0", "1.0.0"), Ordering::Equal);
        assert_eq!(semver_cmp("1.10.0", "1.9.9"), Ordering::Greater);
        assert_eq!(semver_cmp("1.0.0", "1.0.0-beta.2"), Ordering::Greater);
        assert_eq!(semver_cmp("1.0.0-beta.2", "1.0.0-beta.11"), Ordering::Less);
        assert_eq!(semver_cmp("1.0.0-alpha", "1.0.0-alpha.1"), Ordering::Less);
        assert_eq!(semver_cmp("1.0.0-alpha.beta", "1.0.0-alpha.1"), Ordering::Greater);
        assert_eq!(semver_cmp("1.0.0-rc.1", "1.0.0-beta.9"), Ordering::Greater);
    }

    #[test]
    fn escaping_by_place() {
        assert_eq!(percent_encode("Q&A заметки/1 (2)"), "Q%26A%20%D0%B7%D0%B0%D0%BC%D0%B5%D1%82%D0%BA%D0%B8%2F1%20(2)");
        assert_eq!(shell_quote("it's", Os::Mac, "x").unwrap(), "'it'\\''s'");
        assert_eq!(shell_quote("a b", Os::Windows, "x").unwrap(), "\"a b\"");
        assert!(shell_quote("50%", Os::Windows, "Громкость").unwrap_err().contains("«Громкость»"));
        assert_eq!(applescript_string(r#"say "hi" \ bye"#), r#""say \"hi\" \\ bye""#);
        assert_eq!(placeholders("a{{x}}b{{ y_2 }}{{}}{{1}}c").iter().map(|p| p.2).collect::<Vec<_>>(), vec!["x", "y_2"]);
        assert_eq!(whole_placeholder("{{ led }}"), Some("led"));
        assert_eq!(whole_placeholder("{{a}}{{b}}"), None);
        assert_eq!(link_scheme("obsidian://open"), Some("obsidian".into()));
        assert_eq!(link_scheme("C:\\Users"), None);
        assert_eq!(link_scheme("/Users/x"), None);
    }

    #[test]
    fn fills_templates() {
        let m = manifest(json!({"id": "com.example.t", "name": "T", "version": "1.0.0", "api": 1, "os": ["mac", "windows"], "icon": "icon.svg",
            "permissions": ["open:obsidian", "shell", "applescript:com.spotify.client"],
            "app": {"name": "Spotify", "bundleId": "com.spotify.client"},
            "actions": [{"id": "open", "name": "Open", "fields": [
                    {"key": "vault", "type": "text", "label": "Хранилище", "required": true},
                    {"key": "file", "type": "text", "label": "Заметка"},
                    {"key": "led", "type": "led", "label": "LED", "default": 2}],
                "run": [{"type": "open", "target": "obsidian://open?vault={{vault}}&file={{file}}"},
                        {"type": "led", "led": "{{led}}", "mode": "on"},
                        {"type": "run", "command": "echo {{file}} {{ vault }}"}]},
              {"id": "play", "name": "Play", "os": ["mac"], "fields": [{"key": "uri", "type": "text", "label": "Ссылка"}, {"key": "on", "type": "toggle", "label": "On"}],
                "run": {"mac": [{"type": "applescript", "app": "com.spotify.client", "script": "play track {{uri}}", "launch": "{{on}}"}]}}]}));
        let roots = Roots::here();
        let s = |v: Value| v.as_object().unwrap().clone();
        let steps = steps_of(&m, "open", &s(json!({"vault": "Мой", "file": "Q&A 'x'"})), Os::Mac, &[], &roots).unwrap();
        assert_eq!(steps[0], Step::Builtin(Action::Open { target: "obsidian://open?vault=%D0%9C%D0%BE%D0%B9&file=Q%26A%20'x'".into() }));
        assert!(matches!(&steps[1], Step::Builtin(Action::Led { led: 2, .. }))); // default поля
        assert_eq!(steps[2], Step::Builtin(Action::Run { command: "echo 'Q&A '\\''x'\\''' 'Мой'".into() }));
        // своё значение - со своим типом; подставленное заново не раскрывается
        let steps = steps_of(&m, "open", &s(json!({"vault": "{{file}}", "led": 5})), Os::Mac, &[], &roots).unwrap();
        assert!(matches!(&steps[1], Step::Builtin(Action::Led { led: 5, .. })));
        assert_eq!(steps[0], Step::Builtin(Action::Open { target: "obsidian://open?vault=%7B%7Bfile%7D%7D&file=".into() }));
        // обязательное поле
        assert_eq!(steps_of(&m, "open", &s(json!({"vault": "  "})), Os::Mac, &[], &roots).unwrap_err(), "заполни поле «Хранилище»");
        // AppleScript: строка в кавычках, программа - по app
        let steps = steps_of(&m, "play", &s(json!({"uri": "spotify:playlist:\"x\"", "on": true})), Os::Mac, &[], &roots).unwrap();
        assert_eq!(steps[0], Step::AppleScript {
            app: "com.spotify.client".into(), script: "play track \"spotify:playlist:\\\"x\\\"\"".into(), launch: true, program: "Spotify".into() });
        // не на той ОС, нет действия
        assert_eq!(steps_of(&m, "play", &s(json!({})), Os::Windows, &[], &roots).unwrap_err(), "это действие работает только на macOS");
        assert!(steps_of(&m, "gone", &s(json!({})), Os::Mac, &[], &roots).unwrap_err().contains("нет действия «gone»"));
        // флаг целиком без значения - понятная ошибка, а не «invalid type»
        assert_eq!(steps_of(&m, "play", &s(json!({})), Os::Mac, &[], &roots).unwrap_err(), "не заполнено поле «On»");
    }

    #[test]
    fn steps_need_permissions_when_they_run() {
        let m = manifest(json!({"id": "com.example.t", "name": "T", "version": "1.0.0", "api": 1, "os": ["mac", "windows"], "icon": "icon.svg",
            "permissions": ["open:https", "fs.read:{home}/Notes"],
            "actions": [{"id": "go", "name": "Go", "fields": [{"key": "to", "type": "text", "label": "Куда"}, {"key": "dir", "type": "folder", "label": "Папка", "access": "read"}],
                "run": [{"type": "open", "target": "{{to}}"}]}]}));
        // путь целиком: на Windows - с диском, иначе он не полный
        let at = |p: &str| if cfg!(windows) { format!("C:{}", p.replace('/', "\\")) } else { p.to_string() };
        let roots = Roots { home: at("/h").into(), app_data: at("/h/ad").into(), documents: at("/h/d").into() };
        let run = |to: &str, picked: &[PathBuf]| {
            let s = json!({ "to": to }).as_object().unwrap().clone();
            steps_of(&m, "go", &s, Os::Mac, picked, &roots).map(|_| ())
        };
        assert!(run("https://example.com", &[]).is_ok());
        assert!(run("obsidian://open", &[]).unwrap_err().contains("open:obsidian"));
        assert!(run(&at("/h/Notes/a.md"), &[]).is_ok());
        assert!(run(&at("/h/Notes2/a.md"), &[]).unwrap_err().contains("не разрешено открывать"));
        assert!(run(&at("/x/picked/sub"), &[at("/x/picked").into()]).is_ok());
        assert!(run("Calculator", &[]).unwrap_err().contains("по имени"));
    }

    #[test]
    fn applescript_stays_with_its_program() {
        assert_eq!(applescript_problem("playpause"), None);
        assert_eq!(applescript_problem("set sound volume to (sound volume + 10)"), None);
        assert_eq!(applescript_problem("play track \"spotify:app:file\" -- a comment with shell\n(* nested (* script *) *) next track"), None);
        assert!(applescript_problem("do shell script \"ls\"").unwrap().contains("«shell»"));
        assert!(applescript_problem("tell Application \"Finder\" to quit").unwrap().contains("«Application»"));
        assert!(applescript_problem("get the clipboard").is_some());
        assert!(applescript_problem("|app| x").is_some());
        assert!(applescript_problem("«event aevtquit»").unwrap().contains("Apple events"));
        assert!(applescript_problem("# comment: path\nnext track").is_none());
        let src = applescript_source("com.spotify.client", "playpause", false);
        assert!(src.starts_with("if application id \"com.spotify.client\" is running then\ntell application id \"com.spotify.client\"\nplaypause\nend tell"));
        assert_eq!(applescript_source("a.b", "x", true), "tell application id \"a.b\"\nx\nend tell");
        let err = |e: &str, p: &str| script_error(e, p);
        assert_eq!(err("21:30: execution error: Spotify got an error: Application isn’t running. (-600)\n", "Spotify"), ("not-running", "Spotify не запущен".into()));
        let denied = err("execution error: Not authorized to send Apple events to Spotify. (-1743)", "Spotify");
        assert!(denied.0 == "permission" && denied.1.contains("Автоматизация"));
        // так osascript отвечает, если программы нет вовсе (проверено на macOS 27)
        assert_eq!(err("61:97: syntax error: Can’t get application id \"com.example.x\". (-1728)", "X"), ("not-found", "X не найден на этом Mac".into()));
    }

    fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut w = zip::ZipWriter::new(Cursor::new(vec![]));
        for (name, data) in files {
            if name.ends_with('/') {
                w.add_directory(name.trim_end_matches('/'), zip::write::SimpleFileOptions::default()).unwrap();
            } else {
                w.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
                w.write_all(data).unwrap();
            }
        }
        w.finish().unwrap().into_inner()
    }

    #[test]
    fn package_rules() {
        let m = serde_json::to_vec(&base()).unwrap();
        let pkg = read_package(&zip_of(&[("manifest.json", &m), ("icon.svg", b"<svg/>"), ("images/", b""), ("images/a.png", b"x"),
            ("__MACOSX/._icon.svg", b"junk"), (".DS_Store", b"junk")])).unwrap();
        assert_eq!(pkg.files.keys().collect::<Vec<_>>(), vec!["icon.svg", "images/a.png", "manifest.json"]);
        assert!(read_package(&zip_of(&[("x/manifest.json", &m)])).unwrap_err().contains("должен — в корне"));
        assert!(read_package(&zip_of(&[("manifest.json", &m), (".hidden", b"x")])).unwrap_err().contains("недопустимый путь"));
        assert!(read_package(&zip_of(&[("manifest.json", &m), ("a/../b", b"x")])).unwrap_err().contains("недопустимый путь"));
        assert!(read_package(&zip_of(&[("icon.svg", b"x")])).unwrap_err().contains("нет manifest.json"));
        assert!(read_package(b"not a zip").unwrap_err().contains("не архив"));
        let big = vec![b' '; (MAX_MANIFEST + 1) as usize];
        assert!(read_package(&zip_of(&[("manifest.json", &big)])).unwrap_err().contains("больше 256 КБ"));
    }

    #[test]
    fn install_update_remove() {
        let root = std::env::temp_dir().join(format!("streamdeck-plugins-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        init(root.clone());
        let pack = |v: Value, name: &str| {
            let path = root.with_extension(name);
            fs::write(&path, zip_of(&[("manifest.json", &serde_json::to_vec(&v).unwrap()), ("icon.svg", b"<svg/>")])).unwrap();
            path
        };
        let v1 = with(base(), &["permissions"], json!(["open:https"]));
        let p1 = pack(v1.clone(), "v1.deckling");
        let pre = preview(&p1).unwrap();
        assert_eq!((pre.installed.as_deref(), pre.added.clone()), (None, vec!["open:https".to_string()]));
        assert_eq!(pre.plugin.permissions[0].text, "Открывать ссылки https://");
        assert!(pre.plugin.icon.starts_with("data:image/svg+xml;base64,PHN2Zy8+"));
        install(&p1).unwrap();
        assert!(root.join("com.example.test/manifest.json").exists());
        assert_eq!(title("com.example.test", "a"), "Тест: A");
        assert!(install(&p1).unwrap_err().contains("уже установлен"));
        // обновление: новое разрешение - в added, старое - нет
        let v2 = with(with(v1, &["version"], json!("1.1.0")), &["permissions"], json!(["open:https", "keyboard"]));
        let p2 = pack(v2, "v2.deckling");
        assert_eq!(preview(&p2).unwrap().added, vec!["keyboard".to_string()]);
        assert_eq!(install(&p2).unwrap(), (list()[0].clone(), Some("1.0.0".to_string())));
        assert_eq!(list()[0].version, "1.1.0");
        assert!(!root.join(".old-com.example.test").exists() && !root.join(".new-com.example.test").exists());
        // папка разработки с тем же id - важнее установленного, пока подключена; перечитывается по просьбе
        let dev = root.with_extension("dev");
        let _ = fs::remove_dir_all(&dev);
        fs::create_dir_all(&dev).unwrap();
        fs::write(dev.join("icon.svg"), "<svg/>").unwrap();
        fs::write(dev.join("manifest.json"), serde_json::to_vec(&with(base(), &["version"], json!("2.0.0-dev"))).unwrap()).unwrap();
        let broken_dev = root.with_extension("dev-broken");
        fs::create_dir_all(&broken_dev).unwrap();
        let (changed, notes) = set_dev(&[dev.clone(), broken_dev.clone()]);
        assert_eq!(changed, BTreeSet::from(["com.example.test".to_string()]));
        assert!(notes[1].contains("is broken"), "{notes:?}");
        assert_eq!(get("com.example.test").unwrap().manifest.version, "2.0.0-dev");
        let l = list();
        assert_eq!(l.len(), 2, "установленный, которого заменяет папка, - только папкой");
        assert_eq!((l[0].dev.as_deref(), l[0].replaces.as_deref()), (Some(dev.display().to_string().as_str()), Some("1.1.0")));
        assert_eq!((l[1].id.clone(), l[1].problem.is_some()), (dev_key(&broken_dev), true));
        fs::write(dev.join("manifest.json"), serde_json::to_vec(&with(base(), &["version"], json!("2.0.1-dev"))).unwrap()).unwrap();
        assert_eq!(get("com.example.test").unwrap().manifest.version, "2.0.0-dev", "сама папку не перечитывает");
        let (changed, _) = reload_dev(&dev);
        assert_eq!(changed.len(), 1);
        assert_eq!(get("com.example.test").unwrap().manifest.version, "2.0.1-dev");
        assert_eq!(set_dev(&[dev.clone(), broken_dev.clone()]).0, BTreeSet::new(), "те же папки - не перечитываются");
        // вторая папка с тем же id - отказ
        let twin = root.with_extension("dev-twin");
        fs::create_dir_all(&twin).unwrap();
        fs::copy(dev.join("manifest.json"), twin.join("manifest.json")).unwrap();
        fs::copy(dev.join("icon.svg"), twin.join("icon.svg")).unwrap();
        set_dev(&[dev.clone(), twin.clone()]);
        assert!(list().iter().any(|p| p.id == dev_key(&twin) && p.problem.as_deref().is_some_and(|e| e.contains("уже подключён"))));
        // режим выключен - снова установленный
        assert_eq!(set_dev(&[]).0, BTreeSet::from(["com.example.test".to_string()]));
        assert_eq!(get("com.example.test").unwrap().manifest.version, "1.1.0");
        assert!(list().iter().all(|p| p.dev.is_none()));
        for d in [&dev, &broken_dev, &twin] {
            let _ = fs::remove_dir_all(d);
        }
        // после перезапуска - тот же список
        init(root.clone());
        assert_eq!(list().len(), 1);
        assert_eq!(list()[0].version, "1.1.0");
        // испорченный - в списке с ошибкой, удаляется
        fs::create_dir_all(root.join("com.example.bad")).unwrap();
        init(root.clone());
        assert!(list().iter().any(|p| p.id == "com.example.bad" && p.problem.is_some()));
        remove("com.example.bad").unwrap();
        assert_eq!(remove("com.example.test").unwrap(), "Тест");
        assert!(list().is_empty() && !root.join("com.example.test").exists());
        assert_eq!(title("com.example.test", "a"), "плагин com.example.test");
        let _ = fs::remove_dir_all(&root);
        for n in ["v1.deckling", "v2.deckling"] {
            let _ = fs::remove_file(root.with_extension(n));
        }
    }

    /// Программа плагина (app): macOS ищет по bundle id и по тому, кто открывает ссылки схемы
    #[cfg(target_os = "macos")]
    #[test]
    fn finds_programs() {
        let app = |b: Option<&str>, s: Option<&str>| AppRef { name: "X".into(), bundle_id: b.map(Into::into), scheme: s.map(Into::into) };
        assert!(app_found(&app(Some("com.apple.finder"), None)));
        assert!(app_found(&app(None, Some("https"))));
        assert!(!app_found(&app(Some("com.example.nothing-here"), Some("nothing-here-scheme"))));
    }

    /// Плагины этого репозитория (../../plugins) и примеры SDK (../../sdk/examples) проходят ту же проверку, что и установка
    #[test]
    fn official_plugins_are_valid() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        for (dir, official) in [("plugins", true), ("sdk/examples", false)] {
            let mut n = 0;
            for e in fs::read_dir(root.join(dir)).unwrap().flatten() {
                let path = e.path();
                if !path.join("manifest.json").exists() {
                    continue;
                }
                // plugin.js собирает deckling build из src/plugin.ts (в git его нет): исходник - вместо него
                let disk = disk_files(&path);
                let files = |p: &str| disk(p).or_else(|| (p == "plugin.js" && path.join("src/plugin.ts").exists()).then(Vec::new));
                let m = parse_manifest(&fs::read(path.join("manifest.json")).unwrap(), &files).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
                for os in &m.os {
                    check_install(&m, *os, None).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
                }
                assert_eq!(m.id.starts_with("deckling."), official, "{}: deckling.* - только свои плагины", m.id);
                n += 1;
            }
            assert!(n >= 2, "в {dir}/ нет плагинов");
        }
    }

    /// Файлы из npm run plugins (../../plugins/dist, deckling pack) читаются и проходят установку, как файл от человека.
    /// cargo test packed_plugins -- --ignored (сначала npm run plugins: в app/ или в корне)
    #[test]
    #[ignore]
    fn packed_plugins() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/dist");
        let mut n = 0;
        for e in fs::read_dir(&dir).expect("нет plugins/dist: npm run plugins").flatten() {
            if e.path().extension().is_some_and(|x| x == "deckling") {
                let (pkg, m) = open_package(&e.path()).unwrap_or_else(|err| panic!("{}: {err}", e.path().display()));
                check_install(&m, Os::here(), None).unwrap();
                println!("{} {}: {} файла", m.id, m.version, pkg.files.len());
                n += 1;
            }
        }
        assert!(n >= 2);
    }

    /// Проверка формы здесь и схема sdk/manifest.schema.json согласны: правильные проходят обе, испорченные - ни одну
    #[test]
    fn schema_agrees() {
        let schema: Value = serde_json::from_str(include_str!("../../../sdk/manifest.schema.json")).unwrap();
        let schema = jsonschema::draft7::new(&schema).unwrap();
        let act = |a: Value| with(base(), &["actions", "0"], a);
        let step = |s: Value| act(json!({"id": "a", "name": "A", "run": [s]}));
        let field = |f: Value| act(json!({"id": "a", "name": "A", "fields": [f], "run": [{"type": "ledsAuto"}]}));
        let good = vec![
            base(),
            with(base(), &["$schema"], json!("../../sdk/manifest.schema.json")),
            with(base(), &["app"], json!({"name": "Spotify", "bundleId": "com.spotify.client", "scheme": "spotify"})),
            with(base(), &["permissions"], json!(["keyboard", "shell", "open:obsidian", "applescript:com.spotify.client", "net:*.x.com", "net:localhost:8080", "fs.write:{documents}/Notes"])),
            with(base(), &["main"], json!("plugin.js")),
            with(with(base(), &["main"], json!("dist/plugin.js")), &["actions", "1"], json!({"id": "b", "name": "B", "indicator": true})),
            with(base(), &["settings"], json!([{"key": "token", "type": "secret", "label": "Token"},
                {"key": "acc", "type": "oauth", "label": "Acc", "authorizeUrl": "https://a.com/auth", "tokenUrl": "https://a.com/t", "clientId": "{{cid}}", "scopes": ["x"], "params": {"a": "b"}}])),
            step(json!({"type": "hotkey", "keys": "cmd+c", "mode": "down", "repeat": true})),
            step(json!({"type": "led", "led": 3, "mode": "{{m}}", "color": "#ff0000", "color2": "{{c}}", "pattern": "run", "ms": 500})),
            step(json!({"type": "applescript", "app": "com.spotify.client", "script": "playpause", "launch": true})),
            step(json!({"type": "claude", "folder": "~/x", "terminal": "ghostty", "voice": false, "key": "space"})),
            step(json!({"type": "screenshot", "monitor": "", "to": "both"})),
            step(json!({"type": "screenshot", "to": "clipboard", "area": true})),
            step(json!({"type": "screenshot", "area": "{{on}}"})),
            act(json!({"id": "a", "name": "A", "run": {"mac": [{"type": "lang", "to": "last"}], "windows": [{"type": "delay", "ms": 10000}]}})),
            field(json!({"key": "n", "type": "number", "label": "N", "default": 5, "min": 0, "max": 10, "step": 0.5, "unit": {"en": "ms", "ru": "мс"}})),
            field(json!({"key": "s", "type": "select", "label": "S", "options": [{"value": "a", "label": "A", "hint": "h"}], "default": "a", "custom": true, "placeholder": "p"})),
            field(json!({"key": "l", "type": "select", "label": "L", "options": {"list": "vaults"}})),
            field(json!({"key": "f", "type": "file", "label": "F", "access": "write", "extensions": ["md", "txt"], "os": ["mac"], "required": true, "hint": "h"})),
            field(json!({"key": "t", "type": "text", "label": "T", "multiline": true, "default": "- [ ] ", "placeholder": "x"})),
            field(json!({"key": "c", "type": "color", "label": "C", "default": "#00ff00"})),
            field(json!({"key": "k", "type": "led", "label": "K", "default": 0})),
        ];
        let broken = vec![
            with(base(), &["extra"], json!(1)),
            with(base(), &["id"], json!("Spotify")),
            with(base(), &["version"], json!("1.0")),
            with(base(), &["os"], json!([])),
            with(base(), &["os"], json!(["linux"])),
            with(base(), &["icon"], json!("icon.gif")),
            with(base(), &["icon"], json!("../icon.svg")),
            with(base(), &["name"], json!("")),
            with(base(), &["name"], json!({"EN": "x"})),
            with(base(), &["homepage"], json!("http://x.com")),
            with(base(), &["color"], json!("red")),
            with(base(), &["app"], json!({"name": "X"})),
            with(base(), &["app"], json!({"name": "X", "scheme": "Bad"})),
            with(base(), &["permissions"], json!(["files"])),
            with(base(), &["permissions"], json!(["keyboard", "keyboard"])),
            with(base(), &["permissions"], json!(["fs.read:/etc"])),
            with(base(), &["main"], json!("plugin.ts")),
            with(base(), &["actions"], json!([])),
            with(base(), &["actions", "1"], json!({"id": "b", "name": "B"})),
            with(base(), &["actions", "1"], json!({"id": "b", "name": "B", "run": [{"type": "ledsAuto"}], "indicator": true})),
            act(json!({"id": "A", "name": "A", "run": [{"type": "ledsAuto"}]})),
            act(json!({"id": "a", "name": "A", "run": []})),
            act(json!({"id": "a", "name": "A", "run": {"linux": [{"type": "ledsAuto"}]}})),
            act(json!({"id": "a", "name": "A", "run": {}})),
            act(json!({"id": "a", "name": "A", "run": [{"type": "ledsAuto"}], "extra": 1})),
            step(json!({"type": "nope"})),
            step(json!({"type": "plugin", "plugin": "x.y", "action": "a"})),
            step(json!({"type": "ledsAuto", "x": 1})),
            step(json!({"type": "media"})),
            step(json!({"type": "led", "led": 6})),
            step(json!({"type": "led", "color": "#fff"})),
            step(json!({"type": "delay", "ms": 10001})),
            step(json!({"type": "hotkey", "mode": "press"})),
            step(json!({"type": "hotkey", "repeat": "yes"})),
            step(json!({"type": "applescript", "app": "com.x.y"})),
            step(json!({"type": "applescript", "app": "{{app}}", "script": "x"})),
            step(json!({"type": "applescript", "app": "com.x.y", "script": ""})),
            step(json!({"type": "open", "target": 5})),
            field(json!({"key": "1x", "type": "text", "label": "X"})),
            field(json!({"key": "x", "type": "text"})),
            field(json!({"key": "x", "type": "secret", "label": "X"})),
            field(json!({"key": "x", "type": "text", "label": "X", "min": 1})),
            field(json!({"key": "x", "type": "number", "label": "X", "step": 0})),
            field(json!({"key": "x", "type": "select", "label": "X"})),
            field(json!({"key": "x", "type": "select", "label": "X", "options": []})),
            field(json!({"key": "x", "type": "select", "label": "X", "options": [{"value": "a"}]})),
            field(json!({"key": "x", "type": "folder", "label": "X", "access": "all"})),
            field(json!({"key": "x", "type": "file", "label": "X", "extensions": [".md"]})),
            field(json!({"key": "x", "type": "led", "label": "X", "default": 9})),
            field(json!({"key": "x", "type": "toggle", "label": "X", "default": "yes"})),
            with(base(), &["settings"], json!([{"key": "a", "type": "oauth", "label": "A", "authorizeUrl": "https://a.com", "tokenUrl": "http://a.com", "clientId": "x"}])),
        ];
        for (i, v) in good.iter().enumerate() {
            assert!(schema.is_valid(v), "правильный №{i} - схема против: {v}");
            assert!(check_shape(v).is_ok(), "правильный №{i} - проверка против: {}: {v}", check_shape(v).unwrap_err());
        }
        for (i, v) in broken.iter().enumerate() {
            assert!(!schema.is_valid(v), "испорченный №{i} - схема пропустила: {v}");
            assert!(check_shape(v).is_err(), "испорченный №{i} - проверка пропустила: {v}");
        }
    }
}
