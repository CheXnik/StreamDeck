// ================================================ // СОЧЕТАНИЯ КЛАВИШ
// Разбор строки вида "cmd+shift+4" в модификаторы и клавишу. Чистая логика без enigo - проверяется тестами.
//
// Буквы, цифры и знаки нажимаются по коду клавиши, а не по символу (macOS - физический код, Windows - виртуальный):
// так "cmd+c" работает и при русской раскладке (символа 'c' в ней нет, и нажатие по символу просто не находит клавишу).
// По той же причине можно писать и русскими или украинскими буквами: "cmd+с" - это та же клавиша C.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mod {
    Cmd, // ⌘ на Mac, Win на Windows
    Ctrl,
    Alt, // ⌥ Option на Mac
    Shift,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyName {
    Char(char), // буква, цифра или знак из CHARS
    F(u8),      // F1..F20
    Enter,
    Tab,
    Space,
    Escape,
    Backspace,
    Delete,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Combo {
    pub mods: Vec<Mod>,
    pub key: Option<KeyName>, // None - только модификаторы (например, "ctrl" для push-to-talk)
}

/// Клавиши-символы, которые можно указывать одной буквой
pub const CHARS: &str = "abcdefghijklmnopqrstuvwxyz0123456789-=[]\\;',./`";

// Русская раскладка (и украинские і, ї, є на месте ы, ъ, э) -> те же физические клавиши в латинской
const RU: &str = "йцукенгшщзхъфывапролджэячсмитьбюёіїє";
const EN: &str = "qwertyuiop[]asdfghjkl;'zxcvbnm,.`s]'";

pub fn parse(s: &str) -> Result<Combo, String> {
    let s = s.trim();
    if s.is_empty() {
        return Err("сочетание не задано".into());
    }
    let mut mods = Vec::new();
    let mut key = None;
    for part in s.split('+') {
        let p = part.trim().to_lowercase();
        if p.is_empty() {
            return Err(format!("лишний «+» в «{s}»"));
        }
        if let Some(m) = modifier(&p) {
            if !mods.contains(&m) {
                mods.push(m);
            }
            continue;
        }
        if key.is_some() {
            return Err(format!("в «{s}» две клавиши: можно одну и модификаторы"));
        }
        key = Some(key_name(&p).ok_or_else(|| format!("не знаю клавишу «{}»", part.trim()))?);
    }
    Ok(Combo { mods, key })
}

fn modifier(p: &str) -> Option<Mod> {
    Some(match p {
        "cmd" | "command" | "meta" | "super" | "win" | "⌘" => Mod::Cmd,
        "ctrl" | "control" | "⌃" => Mod::Ctrl,
        "alt" | "option" | "opt" | "⌥" => Mod::Alt,
        "shift" | "⇧" => Mod::Shift,
        _ => return None,
    })
}

fn key_name(p: &str) -> Option<KeyName> {
    use KeyName::*;
    Some(match p {
        "enter" | "return" => Enter,
        "tab" => Tab,
        "space" => Space,
        "esc" | "escape" => Escape,
        "backspace" => Backspace,
        "delete" | "del" => Delete,
        "up" => Up,
        "down" => Down,
        "left" => Left,
        "right" => Right,
        "home" => Home,
        "end" => End,
        "pageup" | "pgup" => PageUp,
        "pagedown" | "pgdn" => PageDown,
        _ => {
            if let Some(n) = p.strip_prefix('f').and_then(|n| n.parse::<u8>().ok()) {
                return (1..=20).contains(&n).then_some(F(n));
            }
            let mut it = p.chars();
            let c = it.next()?;
            if it.next().is_some() {
                return None;
            }
            if CHARS.contains(c) {
                return Some(Char(c));
            }
            let i = RU.chars().position(|r| r == c)?;
            Char(EN.chars().nth(i)?)
        }
    })
}

/// Физический код клавиши на macOS (kVK_* из Carbon). Не зависит от раскладки
#[cfg_attr(not(target_os = "macos"), allow(dead_code))] // на других ОС - только в тестах
pub fn mac_keycode(k: KeyName) -> Option<u16> {
    use KeyName::*;
    Some(match k {
        Char(c) => match c {
            'a' => 0x00, 's' => 0x01, 'd' => 0x02, 'f' => 0x03, 'h' => 0x04, 'g' => 0x05, 'z' => 0x06,
            'x' => 0x07, 'c' => 0x08, 'v' => 0x09, 'b' => 0x0B, 'q' => 0x0C, 'w' => 0x0D, 'e' => 0x0E,
            'r' => 0x0F, 'y' => 0x10, 't' => 0x11, '1' => 0x12, '2' => 0x13, '3' => 0x14, '4' => 0x15,
            '6' => 0x16, '5' => 0x17, '=' => 0x18, '9' => 0x19, '7' => 0x1A, '-' => 0x1B, '8' => 0x1C,
            '0' => 0x1D, ']' => 0x1E, 'o' => 0x1F, 'u' => 0x20, '[' => 0x21, 'i' => 0x22, 'p' => 0x23,
            'l' => 0x25, 'j' => 0x26, '\'' => 0x27, 'k' => 0x28, ';' => 0x29, '\\' => 0x2A, ',' => 0x2B,
            '/' => 0x2C, 'n' => 0x2D, 'm' => 0x2E, '.' => 0x2F, '`' => 0x32,
            _ => return None,
        },
        F(n) => *[
            0x7A, 0x78, 0x63, 0x76, 0x60, 0x61, 0x62, 0x64, 0x65, 0x6D, // F1..F10
            0x67, 0x6F, 0x69, 0x6B, 0x71, 0x6A, 0x40, 0x4F, 0x50, 0x5A, // F11..F20
        ]
        .get((n as usize).checked_sub(1)?)?,
        Enter => 0x24,
        Tab => 0x30,
        Space => 0x31,
        Backspace => 0x33,
        Escape => 0x35,
        Delete => 0x75,
        Home => 0x73,
        End => 0x77,
        PageUp => 0x74,
        PageDown => 0x79,
        Left => 0x7B,
        Right => 0x7C,
        Down => 0x7D,
        Up => 0x7E,
    })
}

/// Виртуальный код клавиши-символа на Windows (VK_*). У букв, цифр и знаков он один и тот же в латинской,
/// русской и украинской раскладках (клавиша С/C - всегда VK_C), поэтому Ctrl+C срабатывает при любой из них
#[cfg_attr(not(target_os = "windows"), allow(dead_code))] // на других ОС - только в тестах
pub fn win_vk(c: char) -> Option<u16> {
    Some(match c {
        'a'..='z' => c.to_ascii_uppercase() as u16, // VK_A..VK_Z - это коды 'A'..'Z'
        '0'..='9' => c as u16,                       // VK_0..VK_9 - это коды '0'..'9'
        ';' => 0xBA,  // VK_OEM_1
        '=' => 0xBB,  // VK_OEM_PLUS
        ',' => 0xBC,  // VK_OEM_COMMA
        '-' => 0xBD,  // VK_OEM_MINUS
        '.' => 0xBE,  // VK_OEM_PERIOD
        '/' => 0xBF,  // VK_OEM_2
        '`' => 0xC0,  // VK_OEM_3
        '[' => 0xDB,  // VK_OEM_4
        '\\' => 0xDC, // VK_OEM_5
        ']' => 0xDD,  // VK_OEM_6
        '\'' => 0xDE, // VK_OEM_7
        _ => return None,
    })
}

/// Сочетание -> как его нажимает плата, Bluetooth-клавиатура: модификаторы (биты HID) и код клавиши HID.
/// Коды HID - это физические клавиши, как у любой USB- или Bluetooth-клавиатуры: раскладка не важна
pub fn hid(c: &Combo) -> Result<(u8, Option<u8>), String> {
    let mods = c.mods.iter().fold(0, |m, x| m | hid_mod(*x));
    let key = c.key.map(|k| hid_key(k).ok_or_else(|| format!("клавишу {k:?} плата нажать не умеет"))).transpose()?;
    Ok((mods, key))
}

/// Бит модификатора в отчёте клавиатуры HID (левые клавиши). Win на Windows и ⌘ на Mac - это одна клавиша (GUI)
pub fn hid_mod(m: Mod) -> u8 {
    match m {
        Mod::Ctrl => 0x01,
        Mod::Shift => 0x02,
        Mod::Alt => 0x04,
        Mod::Cmd => 0x08,
    }
}

/// Код клавиши HID (страница 7, Keyboard/Keypad)
pub fn hid_key(k: KeyName) -> Option<u8> {
    use KeyName::*;
    Some(match k {
        Char(c) => match c {
            'a'..='z' => 0x04 + (c as u8 - b'a'),
            '1'..='9' => 0x1E + (c as u8 - b'1'),
            '0' => 0x27,
            '-' => 0x2D,
            '=' => 0x2E,
            '[' => 0x2F,
            ']' => 0x30,
            '\\' => 0x31,
            ';' => 0x33,
            '\'' => 0x34,
            '`' => 0x35,
            ',' => 0x36,
            '.' => 0x37,
            '/' => 0x38,
            _ => return None,
        },
        F(n @ 1..=12) => 0x3A + (n - 1),
        F(n @ 13..=24) => 0x68 + (n - 13),
        F(_) => return None,
        Enter => 0x28,
        Escape => 0x29,
        Backspace => 0x2A,
        Tab => 0x2B,
        Space => 0x2C,
        Home => 0x4A,
        PageUp => 0x4B,
        Delete => 0x4C,
        End => 0x4D,
        PageDown => 0x4E,
        Right => 0x4F,
        Left => 0x50,
        Down => 0x51,
        Up => 0x52,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use KeyName::*;

    #[test]
    fn modifiers_and_key() {
        let c = parse("cmd+shift+4").unwrap();
        assert_eq!(c.mods, vec![Mod::Cmd, Mod::Shift]);
        assert_eq!(c.key, Some(Char('4')));
        let c = parse(" Ctrl + Alt + T ").unwrap();
        assert_eq!(c.mods, vec![Mod::Ctrl, Mod::Alt]);
        assert_eq!(c.key, Some(Char('t')));
    }

    #[test]
    fn named_keys() {
        assert_eq!(parse("f13").unwrap().key, Some(F(13)));
        assert_eq!(parse("option+space").unwrap().key, Some(Space));
        assert_eq!(parse("esc").unwrap().key, Some(Escape));
        assert_eq!(parse("cmd+pagedown").unwrap().key, Some(PageDown));
        assert!(parse("f21").is_err());
    }

    #[test]
    fn only_modifiers() {
        let c = parse("ctrl").unwrap();
        assert_eq!(c.mods, vec![Mod::Ctrl]);
        assert_eq!(c.key, None);
    }

    #[test]
    fn russian_letters_are_same_keys() {
        assert_eq!(parse("cmd+с").unwrap().key, Some(Char('c'))); // кириллическая «с»
        assert_eq!(parse("cmd+я").unwrap().key, Some(Char('z')));
        assert_eq!(parse("ж").unwrap().key, Some(Char(';')));
        assert_eq!(parse("ctrl+і").unwrap().key, Some(Char('s'))); // украинская «і»
        assert_eq!(parse("ї").unwrap().key, Some(Char(']')));
    }

    // все «Готовые сочетания» из окна (SYS_KEYS в src/lib/hotkeys.ts)
    #[test]
    fn ready_made_combos_parse() {
        for k in [
            "cmd+shift+4", "cmd+shift+3", "cmd+shift+5", "cmd+ctrl+shift+4", "cmd+space", "ctrl+up", "ctrl+space",
            "cmd+ctrl+q", "cmd+tab", "win+shift+s", "win+d", "win+l", "alt+tab",
        ] {
            let c = parse(k).unwrap_or_else(|e| panic!("{k}: {e}"));
            assert!(c.key.and_then(mac_keycode).is_some(), "{k}: нет кода клавиши");
        }
        assert_eq!(parse("cmd+ctrl+shift+4").unwrap().mods, vec![Mod::Cmd, Mod::Ctrl, Mod::Shift]);
    }

    #[test]
    fn errors() {
        assert!(parse("").is_err());
        assert!(parse("cmd++c").is_err());
        assert!(parse("a+b").is_err());
        assert!(parse("cmd+foo").is_err());
    }

    #[test]
    fn every_char_has_mac_keycode() {
        for c in CHARS.chars() {
            assert!(mac_keycode(Char(c)).is_some(), "нет кода для {c}");
        }
        for n in 1..=20 {
            assert!(mac_keycode(F(n)).is_some());
        }
        assert_eq!(mac_keycode(Char('c')), Some(0x08));
        assert_eq!(mac_keycode(F(13)), Some(0x69));
    }

    #[test]
    fn every_key_has_hid_code() {
        for c in CHARS.chars() {
            assert!(hid_key(Char(c)).is_some(), "нет кода HID для {c}");
        }
        for n in 1..=20 {
            assert!(hid_key(F(n)).is_some());
        }
        assert_eq!(hid_key(Char('a')), Some(0x04));
        assert_eq!(hid_key(Char('z')), Some(0x1D));
        assert_eq!(hid_key(Char('1')), Some(0x1E));
        assert_eq!(hid_key(Char('0')), Some(0x27));
        assert_eq!(hid_key(F(1)), Some(0x3A));
        assert_eq!(hid_key(F(12)), Some(0x45));
        assert_eq!(hid_key(F(13)), Some(0x68));
        assert_eq!(hid_key(Up), Some(0x52));
    }

    #[test]
    fn combos_for_the_board() {
        assert_eq!(hid(&parse("cmd+ctrl").unwrap()), Ok((0x09, None))); // push-to-talk в Discord
        assert_eq!(hid(&parse("cmd+shift+4").unwrap()), Ok((0x0A, Some(0x21))));
        assert_eq!(hid(&parse("ctrl+alt+с").unwrap()), Ok((0x05, Some(0x06)))); // русская «с» - та же клавиша C
        assert_eq!(hid(&parse("f13").unwrap()), Ok((0, Some(0x68))));
    }

    #[test]
    fn every_char_has_win_vk() {
        for c in CHARS.chars() {
            assert!(win_vk(c).is_some(), "нет кода для {c}");
        }
        assert_eq!(win_vk('c'), Some(0x43)); // VK_C
        assert_eq!(win_vk('7'), Some(0x37)); // VK_7
        assert_eq!(win_vk(';'), Some(0xBA)); // VK_OEM_1 - там «ж»
    }
}
