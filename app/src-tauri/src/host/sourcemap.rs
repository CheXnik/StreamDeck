// ================================================ // КАРТА ИСХОДНИКОВ plugin.js
// deckling build кладёт в конец plugin.js карту исходников (source map v3: строка //# sourceMappingURL=data:…;base64,…,
// без самих исходников). Хост переводит по ней места из стека ошибок QuickJS - «at show (plugin.js:41:13)» становится
// «at show (src/plugin.ts:27:9)»: журнал плагина показывает строки его TypeScript, а не собранного файла.
// Нет карты или место не нашлось - текст остаётся как был.
use serde_json::Value;

pub struct SourceMap {
    sources: Vec<String>,
    lines: Vec<Vec<Seg>>, // по строкам plugin.js: куски, по столбцу
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Seg {
    col: u32,  // столбец в plugin.js, с 0
    src: u32,  // номер исходника
    line: u32, // строка в нём, с 0
    scol: u32, // столбец в нём, с 0
}

/// Числа одного куска mappings (Base64 VLQ): по 5 бит на знак, шестой - «дальше ещё», младший бит числа - знак
fn vlq(s: &str) -> Option<Vec<i64>> {
    let mut out = vec![];
    let (mut value, mut shift) = (0i64, 0u32);
    for c in s.bytes() {
        let d = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        } as i64;
        if shift > 60 {
            return None;
        }
        value += (d & 31) << shift;
        if d & 32 != 0 {
            shift += 5;
        } else {
            out.push(if value & 1 == 1 { -(value >> 1) } else { value >> 1 });
            (value, shift) = (0, 0);
        }
    }
    (shift == 0).then_some(out)
}

impl SourceMap {
    /// Карта из текста кода: последняя строка «//# sourceMappingURL=data:application/json;base64,…»
    pub fn from_code(code: &str) -> Option<SourceMap> {
        const MARK: &str = "//# sourceMappingURL=";
        let at = code.rfind(MARK)?;
        let url = code[at + MARK.len()..].lines().next()?.trim();
        let b64 = url.strip_prefix("data:")?.split_once(";base64,")?.1;
        let json = super::unbase64(b64)?;
        Self::parse(&serde_json::from_slice(&json).ok()?)
    }

    fn parse(v: &Value) -> Option<SourceMap> {
        let root = v["sourceRoot"].as_str().unwrap_or("");
        let sources = v["sources"].as_array()?.iter().map(|s| format!("{root}{}", s.as_str().unwrap_or("?"))).collect();
        let (mut src, mut line, mut scol) = (0i64, 0i64, 0i64);
        let mut lines = vec![];
        for l in v["mappings"].as_str()?.split(';') {
            let mut col = 0i64;
            let mut segs = vec![];
            for seg in l.split(',').filter(|s| !s.is_empty()) {
                let f = vlq(seg)?;
                col += *f.first()?;
                if f.len() >= 4 {
                    (src, line, scol) = (src + f[1], line + f[2], scol + f[3]);
                    let n = |x: i64| u32::try_from(x).ok();
                    segs.push(Seg { col: n(col)?, src: n(src)?, line: n(line)?, scol: n(scol)? });
                }
            }
            segs.sort_by_key(|s| s.col);
            lines.push(segs);
        }
        Some(SourceMap { sources, lines })
    }

    /// Место в исходнике для строки и столбца собранного файла (оба с 1, как в стеке QuickJS): файл, строка, столбец с 1
    pub fn lookup(&self, line: u32, col: u32) -> Option<(&str, u32, u32)> {
        let segs = self.lines.get(line.checked_sub(1)? as usize)?;
        let c = col.saturating_sub(1);
        let i = segs.partition_point(|s| s.col <= c);
        let s = if i == 0 { segs.first()? } else { &segs[i - 1] };
        Some((self.sources.get(s.src as usize)?.as_str(), s.line + 1, s.scol + 1))
    }

    /// Текст, где «file:строка:столбец» заменены местами в исходниках
    pub fn rewrite(&self, text: &str, file: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(i) = rest.find(file) {
            let before_ok = rest[..i].chars().next_back().is_none_or(|c| !(c.is_alphanumeric() || "/\\._-".contains(c)));
            let after = &rest[i + file.len()..];
            let place = before_ok.then(|| numbers(after)).flatten().and_then(|(l, c, len)| self.lookup(l, c).map(|p| (p, len)));
            out.push_str(&rest[..i]);
            match place {
                Some(((src, l, c), len)) => {
                    out.push_str(&format!("{src}:{l}:{c}"));
                    rest = &after[len..];
                }
                None => {
                    out.push_str(file);
                    rest = after;
                }
            }
        }
        out.push_str(rest);
        out
    }
}

/// «:12:5…» в начале строки -> (12, 5, сколько знаков заняло)
fn numbers(s: &str) -> Option<(u32, u32, usize)> {
    let digits = |t: &str| t.bytes().take_while(u8::is_ascii_digit).count();
    let a = s.strip_prefix(':')?;
    let la = digits(a);
    let b = a[la..].strip_prefix(':')?;
    let lb = digits(b);
    if la == 0 || lb == 0 {
        return None;
    }
    Some((a[..la].parse().ok()?, b[..lb].parse().ok()?, 1 + la + 1 + lb))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn vlq_numbers() {
        assert_eq!(vlq("AAAA"), Some(vec![0, 0, 0, 0]));
        assert_eq!(vlq("SAAS"), Some(vec![9, 0, 0, 9]));
        assert_eq!(vlq("D"), Some(vec![-1]));
        assert_eq!(vlq("gB"), Some(vec![16]));
        assert_eq!(vlq("2H"), Some(vec![123]));
        assert_eq!(vlq("g"), None, "оборвано на середине числа");
    }

    // карта, как от esbuild: строка 1 plugin.js - строка 1 src/a.ts; строка 2 со столбца 2 - src/a.ts:5:3;
    // строка 3 со столбца 4 - src/b.ts:10:1
    fn map() -> SourceMap {
        SourceMap::parse(&json!({"version": 3, "sources": ["src/a.ts", "src/b.ts"], "mappings": "AAAA;EAIE;ICKF"})).unwrap()
    }

    #[test]
    fn places_in_sources() {
        let m = map();
        assert_eq!(m.lookup(1, 1), Some(("src/a.ts", 1, 1)));
        assert_eq!(m.lookup(2, 3), Some(("src/a.ts", 5, 3)));
        assert_eq!(m.lookup(2, 9), Some(("src/a.ts", 5, 3)), "между кусками - ближайший слева");
        assert_eq!(m.lookup(3, 7), Some(("src/b.ts", 10, 1)));
        assert_eq!(m.lookup(9, 1), None);
        assert_eq!(m.lookup(0, 1), None);
    }

    #[test]
    fn stack_lines_rewritten() {
        let m = map();
        let stack = "Error: boom\n    at show (plugin.js:2:7)\n    at <anonymous> (plugin.js:3:5)\n    at x (my-plugin.js:2:7)\n    at y (plugin.js)";
        assert_eq!(m.rewrite(stack, "plugin.js"),
            "Error: boom\n    at show (src/a.ts:5:3)\n    at <anonymous> (src/b.ts:10:1)\n    at x (my-plugin.js:2:7)\n    at y (plugin.js)");
    }

    #[test]
    fn map_from_code() {
        let json = r#"{"version":3,"sources":["src/plugin.ts"],"mappings":"AAAA;AACA"}"#;
        let code = format!("let a = 1;\nlet b = 2;\n//# sourceMappingURL=data:application/json;base64,{}\n", crate::plugins::base64(json.as_bytes()));
        let m = SourceMap::from_code(&code).unwrap();
        assert_eq!(m.lookup(2, 1), Some(("src/plugin.ts", 2, 1)));
        assert!(SourceMap::from_code("let a = 1;").is_none());
    }
}
