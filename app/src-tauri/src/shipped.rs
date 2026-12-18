// ================================================ // ПЛАГИНЫ, ВШИТЫЕ В ПРОГРАММУ
// С 0.17.0 Claude Code и Raycast - не встроенные действия, а плагины deckling.claude-code и deckling.raycast (этап 7
// плана, решение человека): их ставят, выключают и удаляют, как любой плагин, они обновляются из каталога, а у кого нет
// Raycast или Claude Code, тот их не увидит. Сами шаги claude и raycast остались встроенными: их зовут шаблон и код
// плагинов (и чужие плагины - API 1 не ломается).
// - Файлы .deckling вшиты в программу: npm run shipped (scripts/shipped.ts) собирает их SDK-ом и кладёт в src-tauri/shipped/,
//   build.rs вкладывает. Нет их (cargo test, npm run dev без npm run shipped) - вшитых плагинов нет, кнопки не переносятся.
// - При запуске (install): плагина нет - ставится без окна разрешений (он часть программы), если на кнопках есть его
//   встроенное действие или его программа есть на компьютере; вшитый новее установленного - обновляется. Что уже ставили,
//   помнит shipped.json рядом с config.json: удалил человек плагин - сам он не вернётся (вернуть - из каталога).
// - Перенос кнопок (migrate): встроенные claude и raycast на кнопках становятся действиями этих плагинов с теми же
//   настройками - если плагин стоит. Программа делает это при запуске и сохраняет config.json.
use crate::config::{Action, Config};
use crate::plugins::{self, Manifest};
use serde_json::{Map, Value};
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

mod files {
    include!(concat!(env!("OUT_DIR"), "/shipped.rs")); // pub const SHIPPED: &[(&str, &[u8])] - имя файла и байты
}

pub const CLAUDE: &str = "deckling.claude-code";
pub const RAYCAST: &str = "deckling.raycast";
/// Действия этих плагинов, в которые переносятся встроенные
pub const CLAUDE_ACTION: &str = "open";
pub const RAYCAST_ACTION: &str = "command";

/// Вшитые пакеты: (имя файла, байты)
pub fn packages() -> &'static [(&'static str, &'static [u8])] {
    files::SHIPPED
}

/// Есть ли на кнопках встроенное действие, которое заменяет этот плагин
fn uses_builtin(cfg: &Config, id: &str) -> bool {
    cfg.pages.iter().flat_map(|p| &p.keys).flat_map(|b| [&b.press, &b.tap, &b.hold, &b.release]).flatten().any(|a| {
        matches!((a, id), (Action::Claude { .. }, CLAUDE) | (Action::Raycast { .. }, RAYCAST))
    })
}

/// Есть ли на компьютере то, с чем работает плагин: программа из app манифеста; Claude Code - программа командной
/// строки, его выдаёт папка ~/.claude (или CLAUDE_CONFIG_DIR), которую он заводит при первом запуске
fn found(m: &Manifest) -> bool {
    if m.id == CLAUDE {
        let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);
        let dir = std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from).or_else(|| home.map(|h| h.join(".claude")));
        return dir.is_some_and(|d| d.is_dir());
    }
    m.app.as_ref().is_none_or(plugins::app_found)
}

/// Что делать с вшитым плагином: поставить, обновить или ничего (почему - для журнала)
#[derive(Debug, PartialEq)]
pub enum Plan {
    Install,
    Update(String), // с какой версии
    Skip(&'static str),
}

/// Решение по вшитому плагину: version - вшитая, installed - установленная, offered - его уже ставили (shipped.json)
pub fn plan(version: &str, installed: Option<&str>, offered: bool, needed: bool) -> Plan {
    match installed {
        Some(v) if plugins::semver_cmp(version, v) == Ordering::Greater => Plan::Update(v.to_string()),
        Some(_) => Plan::Skip("already installed"),
        None if offered => Plan::Skip("removed by the person"),
        None if needed => Plan::Install,
        None => Plan::Skip("neither used on the keys nor its program found"),
    }
}

/// Поставить и обновить вшитые плагины. record - shipped.json. Ответ - что сказать в журнал (true - предупреждение)
pub fn install(record: &Path, cfg: &Config) -> Vec<(bool, String)> {
    let mut notes = vec![];
    let mut offered: BTreeMap<String, String> = fs::read(record).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let before = offered.clone();
    for (file, bytes) in packages() {
        let (pkg, m) = match plugins::open_bytes(bytes) {
            Ok(x) => x,
            Err(e) => {
                notes.push((true, format!("shipped {file} is broken: {e}")));
                continue;
            }
        };
        let installed = plugins::installed_version(&m.id);
        let needed = uses_builtin(cfg, &m.id) || found(&m);
        let (id, version) = (m.id.clone(), m.version.clone());
        match plan(&version, installed.as_deref(), offered.contains_key(&id), needed) {
            Plan::Skip(why) => {
                if installed.is_some() {
                    offered.insert(id.clone(), version.clone());
                }
                notes.push((false, format!("shipped {id} {version}: {why}")));
            }
            p => match plugins::install_package(pkg, m) {
                Ok(_) => {
                    notes.push((false, match p {
                        Plan::Update(old) => format!("shipped {id} updated from {old} to {version}"),
                        _ => format!("shipped {id} {version} installed"),
                    }));
                    offered.insert(id, version);
                }
                Err(e) => notes.push((true, format!("shipped {id} {version} not installed: {e}"))),
            },
        }
    }
    if offered != before {
        let json = serde_json::to_vec_pretty(&offered).unwrap_or_default();
        if let Err(e) = crate::host::sys::write_atomic(record, &json) {
            notes.push((true, format!("cannot write {}: {e}", record.display())));
        }
    }
    notes
}

// ================================================ // ПЕРЕНОС КНОПОК
/// Встроенные claude и raycast на кнопках - в действия плагинов, если плагин стоит. Ответ - сколько перенесено
pub fn migrate(cfg: &mut Config) -> usize {
    migrate_with(cfg, plugins::get(CLAUDE).is_some(), plugins::get(RAYCAST).is_some())
}

/// Перенос, когда известно, какие плагины стоят (тесты - без установленных плагинов)
pub fn migrate_with(cfg: &mut Config, claude: bool, raycast: bool) -> usize {
    if !claude && !raycast {
        return 0;
    }
    let mut used: HashSet<String> = cfg
        .pages
        .iter()
        .flat_map(|p| &p.keys)
        .flat_map(|b| [&b.press, &b.tap, &b.hold, &b.release])
        .flatten()
        .filter_map(|a| match a {
            Action::Plugin { uid, .. } => Some(uid.clone()),
            _ => None,
        })
        .collect();
    let mut n = 0;
    for b in cfg.pages.iter_mut().flat_map(|p| p.keys.iter_mut()) {
        // подпись кнопки без своей подписи окно брало из названия команды Raycast (title) первого действия: у плагина
        // названия в настройках нет (его знает список из кода) - пусть кнопка подпишется им же, как была
        let first = [&b.press, &b.tap, &b.hold, &b.release].into_iter().flatten().next();
        if let (true, true, Some(Action::Raycast { title, .. })) = (raycast, b.label.trim().is_empty(), first) {
            b.label = title.trim().to_string();
        }
        for list in [&mut b.press, &mut b.tap, &mut b.hold, &mut b.release] {
            for a in list.iter_mut() {
                let next = match a {
                    Action::Claude { .. } if claude => convert(a, &mut used),
                    Action::Raycast { .. } if raycast => convert(a, &mut used),
                    _ => None,
                };
                if let Some(x) = next {
                    *a = x;
                    n += 1;
                }
            }
        }
    }
    n
}

/// Встроенное действие - действием плагина с теми же настройками (форма плагина - те же поля)
pub fn convert(a: &Action, used: &mut HashSet<String>) -> Option<Action> {
    let (plugin, action, settings) = match a {
        Action::Claude { folder, terminal, voice, key } => {
            let mut s = Map::new();
            s.insert("folder".into(), Value::String(folder.clone()));
            s.insert("terminal".into(), serde_json::to_value(terminal).unwrap_or(Value::String("auto".into())));
            s.insert("voice".into(), Value::Bool(*voice));
            s.insert("key".into(), Value::String(key.clone()));
            (CLAUDE, CLAUDE_ACTION, s)
        }
        Action::Raycast { link, .. } => (RAYCAST, RAYCAST_ACTION, raycast_settings(link)),
        _ => return None,
    };
    Some(Action::Plugin { plugin: plugin.into(), action: action.into(), uid: new_uid(used), settings, led: 0 })
}

/// Ссылка Raycast - поля плагина: command - ссылка без аргументов и «в фоне», arg_<имя> - аргументы, background.
/// Плагин собирает ссылку обратно так же (plugins/raycast/src/link.ts). Аргументы с именами, которые не годятся в ключ
/// поля, или не JSON - остаются в ссылке как были
pub fn raycast_settings(link: &str) -> Map<String, Value> {
    let link = link.trim();
    let mut s = Map::new();
    let (base, query) = link.split_once('?').unwrap_or((link, ""));
    let (mut keep, mut args, mut bg) = (vec![], Map::new(), false);
    for pair in query.split('&').filter(|p| !p.is_empty()) {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        let decoded = url::form_urlencoded::parse(pair.as_bytes()).next().map(|(_, v)| v.into_owned()).unwrap_or_default();
        match k {
            "launchType" if v == "background" => bg = true,
            "arguments" => match serde_json::from_str::<Map<String, Value>>(&decoded) {
                Ok(m) if m.keys().all(|k| arg_key(k).is_some()) => {
                    for (name, val) in m {
                        let text = match val {
                            Value::String(t) => t,
                            other => other.to_string(),
                        };
                        if !text.is_empty() {
                            args.insert(arg_key(&name).unwrap_or_default(), Value::String(text));
                        }
                    }
                }
                _ => keep.push(pair),
            },
            _ => keep.push(pair),
        }
    }
    let command = if keep.is_empty() { base.to_string() } else { format!("{base}?{}", keep.join("&")) };
    s.insert("command".into(), Value::String(command));
    if bg {
        s.insert("background".into(), Value::Bool(true));
    }
    s.extend(args);
    s
}

/// Ключ поля для аргумента Raycast: arg_<имя>; имя не годится (не буквы, цифры и _) - None
pub fn arg_key(name: &str) -> Option<String> {
    let k = format!("arg_{name}");
    let ok = name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') && !name.is_empty() && k.len() <= 32;
    ok.then_some(k)
}

/// uid экземпляра, как его даёт окно (lib/plugins.ts newUid): 8 знаков a-z0-9, без повторов
pub fn new_uid(used: &mut HashSet<String>) -> String {
    const ABC: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    loop {
        let mut b = [0u8; 8];
        getrandom::fill(&mut b).expect("нет случайных чисел у системы");
        let u: String = b.iter().map(|x| ABC[*x as usize % ABC.len()] as char).collect();
        if used.insert(u.clone()) {
            return u;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::TermApp;
    use serde_json::json;

    #[test]
    fn raycast_links_to_fields() {
        let s = raycast_settings("raycast://extensions/mattisssa/spotify-player/togglePlayPause");
        assert_eq!(Value::Object(s), json!({"command": "raycast://extensions/mattisssa/spotify-player/togglePlayPause"}));
        let s = raycast_settings("raycast://extensions/raycast/system-actions/set-volume?arguments=%7B%22volume%22%3A%2240%22%7D&launchType=background");
        assert_eq!(Value::Object(s), json!({"command": "raycast://extensions/raycast/system-actions/set-volume", "background": true, "arg_volume": "40"}));
        // другие параметры - в ссылке, пустые аргументы - не пишутся
        let s = raycast_settings("raycast://script-commands/x?fallbackText=a%20b&arguments=%7B%22q%22%3A%22%22%2C%22n%22%3A2%7D");
        assert_eq!(Value::Object(s), json!({"command": "raycast://script-commands/x?fallbackText=a%20b", "arg_n": "2"}));
        // имя аргумента не годится в ключ, или не JSON - ссылка как была
        let odd = "raycast://x/y?arguments=%7B%22a-b%22%3A%221%22%7D";
        assert_eq!(raycast_settings(odd)["command"], json!(odd));
        assert_eq!(raycast_settings("raycast://x/y?arguments=%7B")["command"], json!("raycast://x/y?arguments=%7B"));
        assert_eq!(arg_key("query"), Some("arg_query".into()));
        assert_eq!(arg_key("a-b"), None);
    }

    #[test]
    fn converts_builtins() {
        let mut used = HashSet::from(["aaaaaaaa".to_string()]);
        let c = Action::Claude { folder: "/Users/me/p".into(), terminal: TermApp::Ghostty, voice: true, key: "space".into() };
        let Some(Action::Plugin { plugin, action, uid, settings, led }) = convert(&c, &mut used) else { panic!() };
        assert_eq!((plugin.as_str(), action.as_str(), led), (CLAUDE, CLAUDE_ACTION, 0));
        assert_eq!(Value::Object(settings), json!({"folder": "/Users/me/p", "terminal": "ghostty", "voice": true, "key": "space"}));
        assert!(uid.len() == 8 && uid.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()) && used.contains(&uid));
        assert_eq!(convert(&Action::LedsAuto, &mut used), None);
    }

    #[test]
    fn migrates_keys() {
        let mut cfg = Config::default();
        let k = &mut cfg.pages[0].keys[5];
        k.label = String::new();
        k.press = vec![Action::Raycast { link: "raycast://extensions/mattisssa/spotify-player/togglePlayPause".into(), title: "Toggle Play/Pause".into() }];
        k.hold = vec![Action::Claude { folder: "~/p".into(), terminal: TermApp::Auto, voice: true, key: "space".into() }];
        k.release = vec![Action::LedsAuto];
        let before = cfg.clone();
        assert_eq!(migrate_with(&mut cfg.clone(), false, false), 0);
        // только Claude Code стоит: Raycast остаётся встроенным, подпись не трогаем
        let mut half = before.clone();
        assert_eq!(migrate_with(&mut half, true, false), 1);
        assert!(matches!(half.pages[0].keys[5].press[0], Action::Raycast { .. }) && half.pages[0].keys[5].label.is_empty());
        assert_eq!(migrate_with(&mut cfg, true, true), 2);
        let k = &cfg.pages[0].keys[5];
        assert_eq!(k.label, "Toggle Play/Pause"); // колпачок подписан, как был
        let (Action::Plugin { plugin: p1, settings: s1, .. }, Action::Plugin { plugin: p2, uid: u2, .. }) = (&k.press[0], &k.hold[0]) else { panic!("{k:?}") };
        assert_eq!((p1.as_str(), p2.as_str()), (RAYCAST, CLAUDE));
        assert_eq!(s1["command"], json!("raycast://extensions/mattisssa/spotify-player/togglePlayPause"));
        assert_eq!((u2.len(), &k.release[0]), (8, &Action::LedsAuto));
        // второй запуск - переносить нечего
        assert_eq!(migrate_with(&mut cfg, true, true), 0);
    }

    #[test]
    fn plans() {
        assert_eq!(plan("1.0.0", None, false, true), Plan::Install);
        assert_eq!(plan("1.0.0", None, false, false), Plan::Skip("neither used on the keys nor its program found"));
        assert_eq!(plan("1.0.0", None, true, true), Plan::Skip("removed by the person"));
        assert_eq!(plan("1.1.0", Some("1.0.0"), true, false), Plan::Update("1.0.0".into()));
        assert_eq!(plan("1.0.0", Some("1.2.0"), true, true), Plan::Skip("already installed")); // из каталога новее
    }

    #[test]
    fn finds_builtins_on_keys() {
        let mut cfg = Config::default();
        assert!(!uses_builtin(&cfg, RAYCAST));
        cfg.pages[0].keys[2].hold.push(Action::Raycast { link: "raycast://confetti".into(), title: String::new() });
        assert!(uses_builtin(&cfg, RAYCAST) && !uses_builtin(&cfg, CLAUDE));
    }
}
