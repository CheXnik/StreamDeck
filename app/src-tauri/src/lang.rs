// ================================================ // ЯЗЫК ВВОДА
// Раскладки и методы ввода macOS (Text Input Sources из Carbon): какие включены и переключение на нужную.
// Надёжнее, чем нажимать ⌃Space: работает при любом сочетании в настройках и при переключении клавишей 🌐.
// Вызывать только с главного потока: с другого macOS 14+ роняет программу.
use serde::Serialize;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Source {
    pub id: String,   // com.apple.keylayout.Russian
    pub name: String, // «Русская» - как в меню ввода
}

/// Какой включить следующим: после текущего по кругу. Текущего в списке нет - первый
#[cfg_attr(not(target_os = "macos"), allow(dead_code))] // на других ОС - только в тестах
pub fn next_index(ids: &[String], current: &str) -> Option<usize> {
    if ids.is_empty() {
        return None;
    }
    Some(ids.iter().position(|x| x == current).map_or(0, |i| (i + 1) % ids.len()))
}

#[cfg(target_os = "macos")]
pub use mac::{select, sources};

#[cfg(not(target_os = "macos"))]
pub fn sources() -> Vec<Source> {
    vec![]
}

#[cfg(not(target_os = "macos"))]
pub fn select(_to: &str) -> Result<String, String> {
    Err("переключать язык умеет только macOS".into())
}

#[cfg(target_os = "macos")]
mod mac {
    use super::{next_index, Source};
    use std::ffi::{c_char, c_void, CStr};

    type CFRef = *const c_void;

    #[link(name = "Carbon", kind = "framework")]
    extern "C" {
        fn TISCreateInputSourceList(properties: CFRef, include_all_installed: u8) -> CFRef;
        fn TISCopyCurrentKeyboardInputSource() -> CFRef;
        fn TISGetInputSourceProperty(source: CFRef, key: CFRef) -> CFRef;
        fn TISSelectInputSource(source: CFRef) -> i32;
        static kTISPropertyInputSourceID: CFRef;
        static kTISPropertyLocalizedName: CFRef;
        static kTISPropertyInputSourceCategory: CFRef;
        static kTISPropertyInputSourceIsSelectCapable: CFRef;
        static kTISCategoryKeyboardInputSource: CFRef;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFArrayGetCount(a: CFRef) -> isize;
        fn CFArrayGetValueAtIndex(a: CFRef, i: isize) -> CFRef;
        fn CFRelease(x: CFRef);
        fn CFEqual(a: CFRef, b: CFRef) -> u8;
        fn CFBooleanGetValue(b: CFRef) -> u8;
        fn CFStringGetCString(s: CFRef, buf: *mut c_char, size: isize, encoding: u32) -> u8;
    }

    const UTF8: u32 = 0x0800_0100; // kCFStringEncodingUTF8

    fn text(s: CFRef) -> String {
        let mut buf = [0 as c_char; 256];
        if s.is_null() || unsafe { CFStringGetCString(s, buf.as_mut_ptr(), buf.len() as isize, UTF8) } == 0 {
            return String::new();
        }
        unsafe { CStr::from_ptr(buf.as_ptr()) }.to_string_lossy().into_owned()
    }

    fn id(s: CFRef) -> String {
        text(unsafe { TISGetInputSourceProperty(s, kTISPropertyInputSourceID) })
    }

    fn name(s: CFRef) -> String {
        text(unsafe { TISGetInputSourceProperty(s, kTISPropertyLocalizedName) })
    }

    /// Включённые источники ввода. Источники живут, пока жив список
    struct List(CFRef);

    impl List {
        fn new() -> Result<List, String> {
            let a = unsafe { TISCreateInputSourceList(std::ptr::null(), 0) };
            if a.is_null() {
                return Err("macOS не отдала список языков".into());
            }
            Ok(List(a))
        }

        /// Раскладки и режимы методов ввода - то, между чем переключает меню ввода (без эмодзи, диктовки и т.п.)
        fn keyboard(&self) -> Vec<CFRef> {
            unsafe {
                (0..CFArrayGetCount(self.0))
                    .map(|i| CFArrayGetValueAtIndex(self.0, i))
                    .filter(|&s| {
                        let cat = TISGetInputSourceProperty(s, kTISPropertyInputSourceCategory);
                        let can = TISGetInputSourceProperty(s, kTISPropertyInputSourceIsSelectCapable);
                        !cat.is_null() && CFEqual(cat, kTISCategoryKeyboardInputSource) != 0 && !can.is_null() && CFBooleanGetValue(can) != 0
                    })
                    .collect()
            }
        }
    }

    impl Drop for List {
        fn drop(&mut self) {
            unsafe { CFRelease(self.0) }
        }
    }

    pub fn sources() -> Vec<Source> {
        match List::new() {
            Ok(list) => list.keyboard().into_iter().map(|s| Source { id: id(s), name: name(s) }).collect(),
            Err(_) => vec![],
        }
    }

    fn current_id() -> String {
        unsafe {
            let cur = TISCopyCurrentKeyboardInputSource();
            if cur.is_null() {
                return String::new();
            }
            let i = id(cur);
            CFRelease(cur);
            i
        }
    }

    /// to: "next" - следующий по кругу, иначе id. Вернёт название включённого
    pub fn select(to: &str) -> Result<String, String> {
        let list = List::new()?;
        let all = list.keyboard();
        let ids: Vec<String> = all.iter().map(|&s| id(s)).collect();
        let i = match to {
            "next" => next_index(&ids, &current_id()).ok_or("в системе не включено ни одного языка")?,
            want => ids.iter().position(|x| x == want).ok_or_else(|| {
                format!("язык {want} не включён: Системные настройки → Клавиатура → Источники ввода")
            })?,
        };
        if unsafe { TISSelectInputSource(all[i]) } != 0 {
            return Err("macOS не переключила язык".into());
        }
        Ok(name(all[i]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn next_goes_round() {
        let ids: Vec<String> = ["en", "ru", "uk"].iter().map(|s| s.to_string()).collect();
        assert_eq!(next_index(&ids, "en"), Some(1));
        assert_eq!(next_index(&ids, "uk"), Some(0));
        assert_eq!(next_index(&ids, "jp"), Some(0)); // текущего нет в списке - первый
        assert_eq!(next_index(&[], "en"), None);
    }
}
