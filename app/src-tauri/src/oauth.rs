// ================================================ // ВХОД OAUTH ДЛЯ ПЛАГИНОВ
// Поле oauth в настройках плагина - кнопка «Войти» на его карточке (../../sdk/PLUGINS.md, «Fields»). Вход - OAuth 2.0,
// код авторизации с PKCE (S256), без секрета приложения: его у программы на компьютере не сохранить.
// Браузер возвращается на постоянный адрес REDIRECT (решение 0.15.0: панель Spotify не всегда даёт сохранить адрес
// без порта, а другие сервисы требуют точного совпадения), программа слушает его только во время входа.
// Порт занят - вход идёт через любой свободный (listen): адрес 127.0.0.1 с PKCE сервисы принимают с любым портом
// (RFC 8252, 7.3; у Spotify - «Loopback addresses and port numbers»), совпасть должен путь.
// Токены - в Связке ключей (secrets.rs, учётная запись oauth:<ключ>), не в config.json. Код плагина берёт свежий
// токен sd.oauth.token(key): процесс плагина сам обновляет его refresh-токеном (token ниже), когда тот истекает.
use crate::net;
use crate::plugins::{self, Manifest};
use crate::secrets;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use url::Url;

pub const PORT: u16 = 47391;
/// Адрес, который человек вписывает в своё приложение у сервиса (Spotify: Redirect URIs). Один на все плагины
pub const REDIRECT: &str = "http://127.0.0.1:47391/callback";
const WAIT: Duration = Duration::from_secs(300); // столько ждём, пока человек войдёт в браузере
const TOKEN_WAIT: Duration = Duration::from_secs(15);
const EARLY: u64 = 60_000; // обновлять токен за минуту до конца

type R<T = ()> = Result<T, String>;

/// Токены входа в Связке ключей
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Tokens {
    pub access: String,
    #[serde(default)]
    pub refresh: Option<String>,
    #[serde(default)]
    pub expires: Option<u64>, // мс с 1970; None - срок не сказали
}

/// Куда и с чем входить: поле oauth манифеста с подставленными {{полями}} настроек плагина
#[derive(Debug, Clone, PartialEq)]
pub struct Client {
    pub authorize: String,
    pub token: String,
    pub client_id: String,
    pub scopes: Vec<String>,
    pub params: Vec<(String, String)>,
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// {{ключ}} в clientId и params - значения других полей настроек плагина (Client ID, который вписал человек)
pub fn client(m: &Manifest, key: &str, settings: &Map<String, Value>) -> R<Client> {
    let f = m.settings.iter().find(|f| f.key == key && f.kind == "oauth").ok_or_else(|| format!("у плагина нет входа «{key}»"))?;
    let fill = |s: &str| -> R<String> {
        let mut out = String::new();
        let mut from = 0;
        for (i, j, k) in plugins::placeholders(s) {
            out.push_str(&s[from..i]);
            let field = m.settings.iter().find(|x| x.key == k);
            let v = settings.get(k).or(field.and_then(|x| x.default.as_ref()));
            let v = match v {
                Some(Value::String(s)) => s.trim().to_string(),
                Some(Value::Number(n)) => n.to_string(),
                Some(Value::Bool(b)) => b.to_string(),
                _ => String::new(),
            };
            if v.is_empty() {
                return Err(format!("заполни поле «{}» в настройках плагина", field.map_or(k.to_string(), |x| x.label.get().to_string())));
            }
            out.push_str(&v);
            from = j;
        }
        out.push_str(&s[from..]);
        Ok(out)
    };
    let client_id = fill(f.client_id.as_deref().unwrap_or(""))?;
    if client_id.is_empty() {
        return Err("у входа нет clientId".into());
    }
    let mut params = vec![];
    for (k, v) in f.params.iter().flatten() {
        params.push((k.clone(), fill(v)?));
    }
    Ok(Client {
        authorize: f.authorize_url.clone().unwrap_or_default(),
        token: f.token_url.clone().unwrap_or_default(),
        client_id,
        scopes: f.scopes.clone().unwrap_or_default(),
        params,
    })
}

/// Адрес токенов можно только по разрешению net: плагина (правило 8 проверено при установке; здесь - ещё раз)
fn token_allowed(m: &Manifest, u: &Url) -> R {
    let host = u.host_str().unwrap_or("");
    if u.scheme() == "https" && m.permissions.iter().filter_map(|p| p.strip_prefix("net:")).any(|p| plugins::net_covers(p, host)) {
        Ok(())
    } else {
        Err(format!("плагину не разрешено обращаться к {host}"))
    }
}

// ---------- PKCE ----------
fn random(n: usize) -> Vec<u8> {
    let mut b = vec![0u8; n];
    getrandom::fill(&mut b).expect("нет случайных чисел у системы");
    b
}

pub fn base64url(data: &[u8]) -> String {
    plugins::base64(data).trim_end_matches('=').replace('+', "-").replace('/', "_")
}

/// verifier (43-128 знаков из A-Z a-z 0-9 - . _ ~) и challenge = base64url(sha256(verifier)), RFC 7636
pub fn pkce() -> (String, String) {
    let verifier = base64url(&random(48)); // 64 знака
    let challenge = base64url(&Sha256::digest(verifier.as_bytes()));
    (verifier, challenge)
}

pub fn authorize_url(c: &Client, redirect: &str, challenge: &str, state: &str) -> R<Url> {
    let mut u = Url::parse(&c.authorize).map_err(|e| format!("неверный authorizeUrl: {e}"))?;
    {
        let mut q = u.query_pairs_mut();
        q.append_pair("response_type", "code")
            .append_pair("client_id", &c.client_id)
            .append_pair("redirect_uri", redirect)
            .append_pair("code_challenge_method", "S256")
            .append_pair("code_challenge", challenge)
            .append_pair("state", state);
        if !c.scopes.is_empty() {
            q.append_pair("scope", &c.scopes.join(" "));
        }
        for (k, v) in &c.params {
            q.append_pair(k, v);
        }
    }
    Ok(u)
}

// ---------- вход ----------
/// Вход, который идёт сейчас: новый отменяет старый (человек нажал «Войти» ещё раз или у другого плагина)
fn current() -> &'static Mutex<Option<Arc<AtomicBool>>> {
    static C: Mutex<Option<Arc<AtomicBool>>> = Mutex::new(None);
    &C
}

/// Войти: открыть браузер со страницей входа сервиса и дождаться, когда он вернётся на REDIRECT с кодом.
/// Долго (пока человек входит) - звать не с главного потока. open - открыть адрес в браузере
pub fn sign_in(plugin: &str, m: &Manifest, key: &str, settings: &Map<String, Value>, open: &dyn Fn(&str) -> R) -> R {
    let c = client(m, key, settings)?;
    let token_url = Url::parse(&c.token).map_err(|e| format!("неверный tokenUrl: {e}"))?;
    token_allowed(m, &token_url)?;
    let cancel = Arc::new(AtomicBool::new(false));
    // порт может быть ещё занят прошлым входом, который только что отменили: подождать его чуть-чуть
    let mut wait = Duration::ZERO;
    if let Some(old) = current().lock().unwrap_or_else(|e| e.into_inner()).replace(cancel.clone()) {
        old.store(true, Ordering::SeqCst);
        wait = Duration::from_millis(1500);
    }
    let listener = listen(PORT, wait)?;
    let redirect = redirect(&listener)?;
    let (verifier, challenge) = pkce();
    let state = base64url(&random(16));
    open(authorize_url(&c, &redirect, &challenge, &state)?.as_str())?;
    crate::diag::info("oauth", format!("{plugin}: sign-in «{key}» started, waiting for the browser on {redirect}"));
    let code = wait_code(&listener, &state, &cancel, m.name.get())?;
    drop(listener);
    let reply = exchange(m, &token_url, &[
        ("grant_type", "authorization_code"),
        ("code", &code),
        ("redirect_uri", &redirect),
        ("client_id", &c.client_id),
        ("code_verifier", &verifier),
    ])?;
    let tokens = tokens(&reply, None)?;
    save(plugin, key, &tokens)?;
    crate::diag::info("oauth", format!("{plugin}: signed in «{key}»"));
    Ok(())
}

pub fn sign_out(plugin: &str, key: &str) -> R {
    secrets::delete(plugin, &secrets::oauth_account(key))
}

pub fn signed_in(plugin: &str, key: &str) -> bool {
    secrets::has(plugin, &secrets::oauth_account(key))
}

/// Слушать порт port, а не освободился за wait - любой свободный. Занят он не обязательно программой: на Windows
/// бывает закрыт целый диапазон, 44620-48715, хотя в нём никто не слушает (os error 10048)
fn listen(port: u16, wait: Duration) -> R<TcpListener> {
    let until = Instant::now() + wait;
    let l = loop {
        match TcpListener::bind(("127.0.0.1", port)) {
            Ok(l) => break l,
            Err(_) if Instant::now() < until => std::thread::sleep(Duration::from_millis(100)),
            Err(e) => {
                crate::diag::warn("oauth", format!("port {port} is not available ({e}): signing in through a free one"));
                break TcpListener::bind(("127.0.0.1", 0)).map_err(|e| format!("не открылся порт для ответа браузера: {e}"))?;
            }
        }
    };
    l.set_nonblocking(true).map_err(|e| e.to_string())?;
    Ok(l)
}

/// Адрес, на который вернётся браузер: REDIRECT, только порт - тот, что слушаем
fn redirect(l: &TcpListener) -> R<String> {
    let port = l.local_addr().map_err(|e| e.to_string())?.port();
    Ok(format!("http://127.0.0.1:{port}/callback"))
}

/// Ждать браузер на REDIRECT: ?code=…&state=… (или ?error=…). Другие запросы (значок страницы) - 404
fn wait_code(l: &TcpListener, state: &str, cancel: &AtomicBool, name: &str) -> R<String> {
    let until = Instant::now() + WAIT;
    loop {
        if cancel.load(Ordering::SeqCst) {
            return Err("вход отменён: начат новый".into());
        }
        if Instant::now() > until {
            return Err(format!("вход не закончен за {} минут", WAIT.as_secs() / 60));
        }
        let mut s = match l.accept() {
            Ok((s, _)) => s,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
            Err(e) => return Err(format!("вход: {e}")),
        };
        let _ = s.set_nonblocking(false);
        let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
        let Some(target) = request_target(&s) else { continue };
        let Ok(u) = Url::parse(&format!("http://127.0.0.1{target}")) else { continue };
        if u.path() != "/callback" {
            respond(&mut s, "404 Not Found", "Не то");
            continue;
        }
        let q: Map<String, Value> = u.query_pairs().map(|(k, v)| (k.into_owned(), Value::String(v.into_owned()))).collect();
        let get = |k: &str| q.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        if !get("error").is_empty() {
            let why = if get("error") == "access_denied" { "вход отменён".to_string() } else { format!("сервис отказал: {}", get("error")) };
            respond(&mut s, "200 OK", &format!("{name}: {why}. Вкладку можно закрыть"));
            return Err(why);
        }
        if get("state") != state {
            respond(&mut s, "400 Bad Request", "Это ответ на другой вход: начни вход заново в StreamDeck");
            continue;
        }
        respond(&mut s, "200 OK", &format!("Готово: StreamDeck вошёл в {name}. Вкладку можно закрыть"));
        return Ok(get("code"));
    }
}

/// Первая строка запроса: GET /callback?… HTTP/1.1 -> /callback?…
fn request_target(s: &TcpStream) -> Option<String> {
    let mut line = String::new();
    BufReader::new(s).read_line(&mut line).ok()?;
    let mut parts = line.split_whitespace();
    (parts.next()? == "GET").then(|| parts.next().map(str::to_string)).flatten()
}

fn respond(s: &mut TcpStream, status: &str, text: &str) {
    let html = format!(
        "<!doctype html><meta charset=utf-8><title>StreamDeck</title>\
         <body style=\"font:16px -apple-system,system-ui,sans-serif;background:#111;color:#eee;display:grid;place-items:center;height:90vh\">\
         <p>{}</p>",
        text.replace('&', "&amp;").replace('<', "&lt;")
    );
    let _ = write!(s, "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{html}", html.len());
}

// ---------- токены ----------
fn exchange(m: &Manifest, url: &Url, form: &[(&str, &str)]) -> R<Value> {
    let headers = [("content-type".to_string(), "application/x-www-form-urlencoded".to_string()), ("accept".to_string(), "application/json".to_string())];
    let allowed = |u: &Url| token_allowed(m, u);
    let r = net::request("POST", url, &headers, Some(net::form(form)), TOKEN_WAIT, 1 << 20, &allowed).map_err(|e| e.text())?;
    let v: Value = serde_json::from_slice(&r.body).unwrap_or(Value::Null);
    if !(200..300).contains(&r.status) {
        let err = v.get("error_description").or(v.get("error")).and_then(Value::as_str).unwrap_or("");
        return Err(format!("сервис не выдал токен ({}{})", r.status, if err.is_empty() { String::new() } else { format!(": {err}") }));
    }
    Ok(v)
}

/// Ответ сервиса -> токены. old_refresh - прежний refresh-токен: при обновлении сервис может не прислать новый
pub fn tokens(v: &Value, old_refresh: Option<String>) -> R<Tokens> {
    let access = v.get("access_token").and_then(Value::as_str).filter(|s| !s.is_empty()).ok_or("сервис не прислал access_token")?;
    let refresh = v.get("refresh_token").and_then(Value::as_str).map(str::to_string).or(old_refresh);
    let expires = v.get("expires_in").and_then(Value::as_u64).map(|s| now_ms() + s * 1000);
    Ok(Tokens { access: access.to_string(), refresh, expires })
}

fn save(plugin: &str, key: &str, t: &Tokens) -> R {
    secrets::set(plugin, &secrets::oauth_account(key), &serde_json::to_string(t).map_err(|e| e.to_string())?)
}

/// Свежий токен доступа (sd.oauth.token в процессе плагина): истёк - обновить refresh-токеном.
/// None - не вошли (или сервис отказался обновлять: вход нужен заново)
pub fn token(plugin: &str, m: &Manifest, key: &str, settings: &Map<String, Value>) -> R<Option<String>> {
    let Some(raw) = secrets::get(plugin, &secrets::oauth_account(key))? else { return Ok(None) };
    let Ok(t) = serde_json::from_str::<Tokens>(&raw) else { return Ok(None) };
    if t.expires.is_none_or(|e| e > now_ms() + EARLY) {
        return Ok(Some(t.access));
    }
    let Some(refresh) = t.refresh.clone() else { return Ok(None) };
    let c = client(m, key, settings)?;
    let url = Url::parse(&c.token).map_err(|e| format!("неверный tokenUrl: {e}"))?;
    match exchange(m, &url, &[("grant_type", "refresh_token"), ("refresh_token", &refresh), ("client_id", &c.client_id)]) {
        Ok(v) => {
            let fresh = tokens(&v, Some(refresh))?;
            save(plugin, key, &fresh)?;
            Ok(Some(fresh.access))
        }
        // отказ сервиса (refresh-токен отозван) - войти заново; нет сети - ошибка, вход остаётся
        Err(e) if e.starts_with("сервис не выдал токен (4") => {
            crate::diag::warn("oauth", format!("{plugin}: refresh of «{key}» refused, sign-in needed: {e}"));
            sign_out(plugin, key)?;
            Ok(None)
        }
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::Read;

    fn manifest() -> Manifest {
        let v = json!({"id": "x.y", "name": "Сервис", "version": "1.0.0", "api": 1, "os": ["mac"], "icon": "i.svg",
            "permissions": ["net:accounts.example.com"],
            "settings": [{"key": "cid", "type": "text", "label": "Client ID"},
                {"key": "acc", "type": "oauth", "label": "Аккаунт", "authorizeUrl": "https://accounts.example.com/authorize",
                 "tokenUrl": "https://accounts.example.com/api/token", "clientId": "{{cid}}", "scopes": ["a", "b c"], "params": {"show_dialog": "true"}}],
            "actions": [{"id": "a", "name": "A", "run": [{"type": "ledsAuto"}]}]});
        serde_json::from_value(v).unwrap()
    }

    #[test]
    fn pkce_is_rfc7636() {
        let (v, c) = pkce();
        assert_eq!(v.len(), 64);
        assert!(v.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'));
        assert_eq!(c, base64url(&Sha256::digest(v.as_bytes())));
        // пример из RFC 7636, приложение B
        let rfc = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert_eq!(base64url(&Sha256::digest(rfc.as_bytes())), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    }

    #[test]
    fn client_takes_settings() {
        let m = manifest();
        assert_eq!(client(&m, "acc", &Map::new()).unwrap_err(), "заполни поле «Client ID» в настройках плагина");
        let s = json!({"cid": " abc "}).as_object().unwrap().clone();
        let c = client(&m, "acc", &s).unwrap();
        assert_eq!(c.client_id, "abc");
        let u = authorize_url(&c, REDIRECT, "CH", "ST").unwrap();
        assert_eq!(
            u.as_str(),
            "https://accounts.example.com/authorize?response_type=code&client_id=abc&redirect_uri=http%3A%2F%2F127.0.0.1%3A47391%2Fcallback\
             &code_challenge_method=S256&code_challenge=CH&state=ST&scope=a+b+c&show_dialog=true"
        );
        assert!(client(&m, "nope", &s).is_err());
    }

    // порт занят - вход идёт через другой, и браузер возвращается именно на него
    #[test]
    fn busy_port_does_not_stop_sign_in() {
        let busy = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = busy.local_addr().unwrap().port();
        let l = listen(port, Duration::ZERO).unwrap();
        let to = Url::parse(&redirect(&l).unwrap()).unwrap();
        assert_eq!((to.host_str(), to.path()), (Some("127.0.0.1"), "/callback"));
        let free = to.port().unwrap();
        assert_ne!(free, port);
        let browser = std::thread::spawn(move || {
            let mut s = TcpStream::connect(("127.0.0.1", free)).unwrap();
            s.write_all(b"GET /callback?code=C&state=ST HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").unwrap();
            let mut page = String::new();
            s.read_to_string(&mut page).unwrap();
            page
        });
        assert_eq!(wait_code(&l, "ST", &AtomicBool::new(false), "Сервис").unwrap(), "C");
        assert!(browser.join().unwrap().starts_with("HTTP/1.1 200"));
    }

    #[test]
    fn token_reply() {
        let t = tokens(&json!({"access_token": "A", "expires_in": 3600, "refresh_token": "R"}), None).unwrap();
        assert_eq!((t.access.as_str(), t.refresh.as_deref()), ("A", Some("R")));
        assert!(t.expires.unwrap() > now_ms() + 3_500_000);
        // при обновлении refresh-токен может не прийти - остаётся прежний
        let t = tokens(&json!({"access_token": "B"}), Some("R".into())).unwrap();
        assert_eq!((t.refresh.as_deref(), t.expires), (Some("R"), None));
        assert!(tokens(&json!({"error": "x"}), None).is_err());
    }

    #[test]
    fn stored_token_without_refresh() {
        let m = manifest();
        let p = "test.oauth.stored";
        assert_eq!(token(p, &m, "acc", &Map::new()).unwrap(), None);
        save(p, "acc", &Tokens { access: "A".into(), refresh: None, expires: Some(now_ms() + 3_600_000) }).unwrap();
        assert_eq!(token(p, &m, "acc", &Map::new()).unwrap().as_deref(), Some("A"));
        assert!(signed_in(p, "acc"));
        // истёк, а обновить нечем - вход нужен заново
        save(p, "acc", &Tokens { access: "A".into(), refresh: None, expires: Some(1) }).unwrap();
        assert_eq!(token(p, &m, "acc", &Map::new()).unwrap(), None);
        sign_out(p, "acc").unwrap();
        assert!(!signed_in(p, "acc"));
    }
}
