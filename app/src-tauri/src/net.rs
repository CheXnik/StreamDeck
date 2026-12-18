// ================================================ // HTTPS: sd.fetch И ВХОД OAUTH
// Запросы плагинов (sd.fetch в процессе плагина) и обмен кода входа на токены (oauth.rs) - крейтом ureq с системным TLS
// (Security.framework на macOS, SChannel на Windows) и корневыми сертификатами системы: как браузер.
// Перенаправления ureq сам не выполняет: каждое проверяется тем же правилом, что и первый адрес (разрешения net:).
use serde_json::{Map, Value};
use std::time::Duration;
use url::Url;

const MAX_REDIRECTS: usize = 10;

/// Ответ целиком: адрес после перенаправлений, код, заголовки (имена строчными, повторы - через «, »), тело
#[derive(Debug)]
pub struct Reply {
    pub url: String,
    pub status: u16,
    pub headers: Map<String, Value>,
    pub body: Vec<u8>,
}

/// Почему запроса не вышло
#[derive(Debug, PartialEq)]
pub enum Fail {
    Timeout,
    Network(String),  // нет ответа: нет сети, DNS, TLS
    TooBig(u64),      // ответ больше предела, байт
    Refused(String),  // адрес (или перенаправление на него) не разрешён
    Bad(String),      // неверный запрос
}

impl Fail {
    pub fn text(&self) -> String {
        match self {
            Fail::Timeout => "сервер не ответил вовремя".into(),
            Fail::Network(e) => format!("нет связи с сервером: {e}"),
            Fail::TooBig(n) => format!("ответ больше {} МБ", n >> 20),
            Fail::Refused(e) | Fail::Bad(e) => e.clone(),
        }
    }
}

fn agent(timeout: Duration) -> ureq::Agent {
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
    let tls = TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build();
    ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .max_redirects(0)
        .http_status_as_error(false)
        .tls_config(tls)
        .user_agent(format!("StreamDeck/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .into()
}

fn fail(e: ureq::Error) -> Fail {
    match e {
        ureq::Error::Timeout(_) => Fail::Timeout,
        ureq::Error::BodyExceedsLimit(n) => Fail::TooBig(n),
        ureq::Error::Http(e) => Fail::Bad(format!("неверный запрос: {e}")),
        ureq::Error::BadUri(e) => Fail::Bad(format!("неверный адрес: {e}")),
        ureq::Error::HostNotFound => Fail::Network("сервер не найден".into()),
        e => Fail::Network(e.to_string()),
    }
}

/// Запрос с проверкой каждого адреса (allowed) и пределом тела ответа (limit, байт).
/// 301/302/303 после POST становятся GET без тела, как в браузерах
pub fn request(
    method: &str,
    url: &Url,
    headers: &[(String, String)],
    body: Option<Vec<u8>>,
    timeout: Duration,
    limit: u64,
    allowed: &dyn Fn(&Url) -> Result<(), String>,
) -> Result<Reply, Fail> {
    let agent = agent(timeout);
    let (mut method, mut url, mut body) = (method.to_uppercase(), url.clone(), body);
    for _ in 0..=MAX_REDIRECTS {
        allowed(&url).map_err(Fail::Refused)?;
        let mut b = ureq::http::Request::builder().method(method.as_str()).uri(url.as_str());
        for (k, v) in headers {
            b = b.header(k.as_str(), v.as_str());
        }
        let res = match &body {
            Some(data) => agent.run(b.body(data.clone()).map_err(|e| Fail::Bad(format!("неверный запрос: {e}")))?),
            None => agent.run(b.body(()).map_err(|e| Fail::Bad(format!("неверный запрос: {e}")))?),
        };
        let mut res = res.map_err(fail)?;
        let status = res.status().as_u16();
        let location = res.headers().get("location").and_then(|v| v.to_str().ok()).map(str::to_string);
        if let (300..=399, Some(loc)) = (status, location) {
            url = url.join(&loc).map_err(|e| Fail::Bad(format!("неверное перенаправление {loc}: {e}")))?;
            if status == 303 || (matches!(status, 301 | 302) && method == "POST") {
                method = "GET".into();
                body = None;
            }
            continue;
        }
        let mut out = Map::new();
        for (k, v) in res.headers() {
            let v = String::from_utf8_lossy(v.as_bytes()).into_owned();
            match out.get_mut(k.as_str()) {
                Some(Value::String(s)) => {
                    s.push_str(", ");
                    s.push_str(&v);
                }
                _ => {
                    out.insert(k.as_str().to_string(), Value::String(v));
                }
            }
        }
        let data = res.body_mut().with_config().limit(limit).read_to_vec().map_err(fail)?;
        return Ok(Reply { url: url.to_string(), status, headers: out, body: data });
    }
    Err(Fail::Network(format!("больше {MAX_REDIRECTS} перенаправлений")))
}

/// Тело формы application/x-www-form-urlencoded (обмен кода OAuth на токены)
pub fn form(pairs: &[(&str, &str)]) -> Vec<u8> {
    url::form_urlencoded::Serializer::new(String::new()).extend_pairs(pairs).finish().into_bytes()
}
