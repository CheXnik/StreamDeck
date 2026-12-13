// ================================================ // ПРОТОКОЛ ПЛАТЫ
// Сообщения платы и команды ей - как в firmware/PROTOCOL.md: одна строка JSON на сообщение, в конце '\n'.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub const PROTOCOL_VERSION: u32 = 2; // должна совпадать с PROTOCOL_VERSION в прошивке
pub const USB_VID: u16 = 0x303A; // встроенный USB Serial/JTAG ESP32-C3
pub const USB_PID: u16 = 0x1001;

#[derive(Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "t", rename_all = "lowercase")]
pub enum FromDeck {
    State(DeckState),
    Key {
        k: u8, // кнопка с 1
        e: KeyEvent,
        p: u8, // страница с 0
        #[serde(default)]
        ms: u32,
        #[serde(default)]
        held: bool,
    },
    Page {
        p: u8,
        n: u8,
    },
    Pong,
    Err {
        e: String,
        #[serde(default)]
        cmd: Option<String>,
    },
}

#[derive(Deserialize, Debug, Clone, PartialEq)]
pub struct DeckState {
    pub name: String,
    pub id: String,
    pub proto: u32,
    pub keys: u8,
    pub leds: u8,
    pub max: u8, // максимум страниц
    pub p: u8,
    pub set: Value, // настройки платы, как в команде set
}

#[derive(Deserialize, Serialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum KeyEvent {
    Down,
    Hold,
    Up,
}

/// Строка из порта -> сообщение. Не JSON (при перезагрузке загрузчик чипа печатает текст) или незнакомое - None
pub fn parse(line: &str) -> Option<FromDeck> {
    let line = line.trim();
    if !line.starts_with('{') {
        return None;
    }
    serde_json::from_str(line).ok()
}

pub fn line(v: &Value) -> String {
    let mut s = v.to_string();
    s.push('\n');
    s
}

pub fn hello() -> Value {
    json!({"t": "hello"})
}
pub fn ping() -> Value {
    json!({"t": "ping"})
}
pub fn set(v: Value) -> Value {
    json!({"t": "set", "v": v})
}
pub fn page(p: u8) -> Value {
    json!({"t": "page", "p": p})
}
pub fn auto() -> Value {
    json!({"t": "auto"})
}
/// показать эффект нажатия, как будто нажали кнопку k
pub fn fx(k: u8) -> Value {
    json!({"t": "fx", "k": k})
}
/// i: None - все светодиоды
pub fn led(i: Option<u8>, c1: u32, c2: u32, pat: u8, ms: u16) -> Value {
    let mut v = json!({"t": "led", "c": [c1, c2], "pat": pat, "ms": ms});
    if let Some(i) = i {
        v["i"] = json!(i);
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_messages_from_protocol_md() {
        let s = parse(r#"{"t":"state","name":"StreamDeck","id":"A0B1C2D3E4F5","proto":1,"keys":6,"leds":5,"max":8,"p":0,"set":{"bright":80}}"#);
        assert!(matches!(s, Some(FromDeck::State(DeckState { max: 8, p: 0, .. }))));
        assert_eq!(
            parse(r#"{"t":"key","k":1,"e":"up","p":0,"ms":742,"held":true}"#),
            Some(FromDeck::Key { k: 1, e: KeyEvent::Up, p: 0, ms: 742, held: true })
        );
        assert_eq!(
            parse(r#"{"t":"key","k":6,"e":"down","p":2}"#),
            Some(FromDeck::Key { k: 6, e: KeyEvent::Down, p: 2, ms: 0, held: false })
        );
        assert_eq!(parse(r#"{"t":"page","p":1,"n":3}"#), Some(FromDeck::Page { p: 1, n: 3 }));
        assert_eq!(parse("{\"t\":\"pong\"}\r\n"), Some(FromDeck::Pong));
        assert_eq!(parse(r#"{"t":"err","e":"json"}"#), Some(FromDeck::Err { e: "json".into(), cmd: None }));
    }

    #[test]
    fn skips_boot_text_and_unknown() {
        assert_eq!(parse("ESP-ROM:esp32c3-api1-20210207"), None);
        assert_eq!(parse(""), None);
        assert_eq!(parse(r#"{"t":"future"}"#), None);
        assert_eq!(parse("{broken"), None);
    }

    #[test]
    fn led_command() {
        assert_eq!(led(Some(2), 0xFF0000, 0, 1, 500), json!({"t":"led","i":2,"c":[16711680,0],"pat":1,"ms":500}));
        assert!(led(None, 1, 2, 0, 1000).get("i").is_none());
        assert_eq!(line(&ping()), "{\"t\":\"ping\"}\n");
    }
}
