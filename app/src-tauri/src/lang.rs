// ================================================ // ЯЗЫК ВВОДА
// Раскладки и методы ввода macOS (Text Input Sources из Carbon): какие включены и переключение на нужную.
// Надёжнее, чем нажимать ⌃Space: работает при любом сочетании в настройках и при переключении клавишей 🌐.
// Вызывать только с главного потока: с другого macOS 14+ роняет программу.
use serde::Serialize;
use ts_rs::TS;
use std::time::{Duration, Instant};

#[derive(TS, Serialize, Clone, Debug, PartialEq)]
#[ts(export, rename = "InputSource")]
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

/// Включённый язык и то, по чему его узнать в истории macOS
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Known {
    pub id: String,             // com.apple.keylayout.RussianWin
    pub bundle: Option<String>, // у методов ввода: com.apple.inputmethod.Kotoeri.RomajiTyping
    pub mode: Option<String>,   // у режимов метода ввода: com.apple.inputmethod.Japanese
}

/// Запись истории языков macOS (AppleInputSourceHistory в com.apple.HIToolbox): самый недавний - первый.
/// Раскладка там записана именем («RussianWin», «U.S.»), метод ввода - своим id, режим - id режима
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Used {
    pub layout: Option<String>,
    pub bundle: Option<String>,
    pub mode: Option<String>,
}

/// Имя раскладки в истории и конец её id пишутся чуть по-разному («U.S.» и com.apple.keylayout.US,
/// «U.S. International - PC» и USInternational-PC): сравниваем только буквы и цифры, без регистра
fn same_name(a: &str, b: &str) -> bool {
    let norm = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    norm(a) == norm(b)
}

fn is_used(u: &Used, k: &Known) -> bool {
    if let Some(mode) = &u.mode {
        return k.mode.as_ref() == Some(mode) && (u.bundle.is_none() || k.bundle == u.bundle);
    }
    if let Some(layout) = &u.layout {
        return k.id.rsplit('.').next().is_some_and(|n| same_name(n, layout));
    }
    u.bundle.as_ref().is_some_and(|b| k.bundle.as_ref() == Some(b) || &k.id == b)
}

/// Включённые языки от самого недавнего: текущий, потом по истории macOS, потом те, которых в истории нет
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn recent_order(known: &[Known], current: &str, history: &[Used]) -> Vec<String> {
    let mut out = vec![current.to_string()];
    let mut add = |id: &str| {
        if !out.iter().any(|x| x == id) {
            out.push(id.to_string());
        }
    };
    for u in history {
        if let Some(k) = known.iter().find(|k| is_used(u, k)) {
            add(&k.id);
        }
    }
    for k in known {
        add(&k.id);
    }
    out
}

/// Сколько ждать следующего нажатия, чтобы оно считалось «подряд» (как Space, пока держишь ⌃)
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub const SERIES_GAP: Duration = Duration::from_millis(1000);

/// Какие языки выбрать на step-м нажатии подряд (индексы в recent_order; включённым останется последний).
/// Выбранный язык macOS ставит первым в историю. Чтобы после серии история была как после ⌃Space -
/// выбранный, потом исходный и дальше по-старому - выбираем языки в обратном порядке этой истории
/// (иначе следующее одиночное нажатие вернуло бы на промежуточный язык, а не на исходный)
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn series_picks(n: usize, step: usize) -> Vec<usize> {
    if n < 2 || step == 0 {
        return vec![];
    }
    if step == 1 {
        return vec![1]; // первое нажатие: просто предыдущий, история и так станет правильной
    }
    let t = step % n; // по кругу: после последнего - снова исходный
    let mut want: Vec<usize> = if t == 0 { (0..n).collect() } else { std::iter::once(t).chain((0..n).filter(|&i| i != t)).collect() };
    want.reverse();
    want
}

/// Нажатия «Предыдущий» подряд, как ⌃Space с зажатым ⌃: первое - на предыдущий язык,
/// следующие - дальше по недавним, по кругу. Порядок запоминается на первом нажатии серии
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
#[derive(Debug, Default)]
pub struct Series {
    order: Vec<String>,     // языки от самого недавнего, как были в начале серии
    step: usize,            // какое по счёту нажатие
    at: Option<Instant>,    // когда было последнее
    expect: Option<String>, // что включили последним: язык сменили иначе - серия начинается заново
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
impl Series {
    /// Нажали «Предыдущий». order - языки от самого недавнего (нужны, только если серия начинается заново).
    /// Вернёт id языков, которые выбрать по очереди
    pub fn press(&mut self, now: Instant, current: &str, order: impl FnOnce() -> Vec<String>) -> Vec<String> {
        let goes_on = self.at.is_some_and(|t| now.saturating_duration_since(t) <= SERIES_GAP) && self.expect.as_deref() == Some(current);
        if goes_on {
            self.step += 1;
        } else {
            self.order = order();
            self.step = 1;
        }
        let picks: Vec<String> = series_picks(self.order.len(), self.step).into_iter().map(|i| self.order[i].clone()).collect();
        self.at = Some(now);
        self.expect = Some(picks.last().cloned().unwrap_or_else(|| current.to_string()));
        picks
    }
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
    use super::{next_index, recent_order, Known, Series, Source, Used};
    use std::ffi::{c_char, c_void, CStr};
    use std::sync::Mutex;
    use std::time::Instant;

    /// Серия нажатий «Предыдущий»: select зовётся только с главного потока, но Mutex проще, чем доказывать это
    static SERIES: Mutex<Option<Series>> = Mutex::new(None);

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
        static kTISPropertyBundleID: CFRef;
        static kTISPropertyInputModeID: CFRef;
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
        fn CFStringCreateWithBytes(alloc: CFRef, bytes: *const u8, len: isize, encoding: u32, external: u8) -> CFRef;
        fn CFGetTypeID(x: CFRef) -> usize;
        fn CFArrayGetTypeID() -> usize;
        fn CFDictionaryGetTypeID() -> usize;
        fn CFStringGetTypeID() -> usize;
        fn CFDictionaryGetValue(d: CFRef, key: CFRef) -> CFRef;
        fn CFPreferencesCopyAppValue(key: CFRef, app: CFRef) -> CFRef;
        fn CFPreferencesAppSynchronize(app: CFRef) -> u8;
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

    fn some(s: String) -> Option<String> {
        (!s.is_empty()).then_some(s)
    }

    fn known_of(s: CFRef) -> Known {
        unsafe {
            Known {
                id: id(s),
                bundle: some(text(TISGetInputSourceProperty(s, kTISPropertyBundleID))),
                mode: some(text(TISGetInputSourceProperty(s, kTISPropertyInputModeID))),
            }
        }
    }

    /// Строка CoreFoundation, которую мы создали сами: освобождается при выходе из области
    struct CfStr(CFRef);

    impl CfStr {
        fn new(s: &str) -> CfStr {
            CfStr(unsafe { CFStringCreateWithBytes(std::ptr::null(), s.as_ptr(), s.len() as isize, UTF8, 0) })
        }
    }

    impl Drop for CfStr {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { CFRelease(self.0) }
            }
        }
    }

    /// Строка из словаря истории; нет её или там не строка - None
    fn field(dict: CFRef, key: &str) -> Option<String> {
        let key = CfStr::new(key);
        let v = unsafe { CFDictionaryGetValue(dict, key.0) };
        if v.is_null() || unsafe { CFGetTypeID(v) != CFStringGetTypeID() } {
            return None;
        }
        some(text(v))
    }

    /// Недавние языки, самый свежий первым: по этому списку macOS переключает на предыдущий быстрым ⌃Space.
    /// macOS дописывает его сразу при любом переключении - клавишами, из меню ввода или нашим TISSelectInputSource
    pub(super) fn history() -> Vec<Used> {
        let domain = CfStr::new("com.apple.HIToolbox");
        let key = CfStr::new("AppleInputSourceHistory");
        unsafe {
            CFPreferencesAppSynchronize(domain.0); // иначе можно прочитать устаревшую копию
            let list = CFPreferencesCopyAppValue(key.0, domain.0);
            if list.is_null() {
                return vec![];
            }
            let mut out = vec![];
            if CFGetTypeID(list) == CFArrayGetTypeID() {
                for i in 0..CFArrayGetCount(list) {
                    let d = CFArrayGetValueAtIndex(list, i);
                    if !d.is_null() && CFGetTypeID(d) == CFDictionaryGetTypeID() {
                        out.push(Used {
                            layout: field(d, "KeyboardLayout Name"),
                            bundle: field(d, "Bundle ID"),
                            mode: field(d, "Input Mode"),
                        });
                    }
                }
            }
            CFRelease(list);
            out
        }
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

    /// to: "last" - как ⌃Space (предыдущий, подряд - дальше по недавним), "next" - следующий по кругу, иначе id.
    /// Вернёт название включённого
    pub fn select(to: &str) -> Result<String, String> {
        let list = List::new()?;
        let all = list.keyboard();
        let ids: Vec<String> = all.iter().map(|&s| id(s)).collect();
        let pick = |i: usize| -> Result<String, String> {
            if unsafe { TISSelectInputSource(all[i]) } != 0 {
                return Err("macOS не переключила язык".into());
            }
            Ok(name(all[i]))
        };
        match to {
            "next" => pick(next_index(&ids, &current_id()).ok_or("в системе не включено ни одного языка")?),
            "last" => {
                let current = current_id();
                let picks = SERIES.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(Series::default).press(
                    Instant::now(),
                    &current,
                    || recent_order(&all.iter().map(|&s| known_of(s)).collect::<Vec<Known>>(), &current, &history()),
                );
                let mut last = None;
                // языка из истории может уже не быть среди включённых - его пропускаем
                for i in picks.iter().filter_map(|p| ids.iter().position(|x| x == p)) {
                    last = Some(pick(i)?);
                }
                last.ok_or_else(|| "включён только один язык: переключать не на что".into())
            }
            want => pick(ids.iter().position(|x| x == want).ok_or_else(|| {
                format!("язык {want} не включён: Системные настройки → Клавиатура → Источники ввода")
            })?),
        }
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

    fn layout(id: &str) -> Known {
        Known { id: id.into(), ..Default::default() }
    }
    fn used(name: &str) -> Used {
        Used { layout: Some(name.into()), ..Default::default() }
    }

    // порядок для серии: текущий, потом по истории macOS, потом включённые, которых в истории нет
    #[test]
    fn recent_order_from_history() {
        let known = [layout("com.apple.keylayout.ABC"), layout("com.apple.keylayout.RussianWin"), layout("com.apple.keylayout.Ukrainian-PC")];
        let history = [used("RussianWin"), used("Ukrainian-PC"), used("ABC")];
        let ids = |v: &[&str]| v.iter().map(|x| format!("com.apple.keylayout.{x}")).collect::<Vec<_>>();
        assert_eq!(recent_order(&known, "com.apple.keylayout.RussianWin", &history), ids(&["RussianWin", "Ukrainian-PC", "ABC"]));
        // украинскую выключили, а в истории она осталась; ABC в истории нет
        let known = [layout("com.apple.keylayout.ABC"), layout("com.apple.keylayout.RussianWin")];
        let history = [used("RussianWin"), used("Ukrainian-PC")];
        assert_eq!(recent_order(&known, "com.apple.keylayout.RussianWin", &history), ids(&["RussianWin", "ABC"]));
        // истории нет совсем - текущий и остальные по списку
        assert_eq!(recent_order(&known, "com.apple.keylayout.ABC", &[]), ids(&["ABC", "RussianWin"]));
    }

    /// Как macOS ведёт историю: выбранный язык встаёт первым
    fn apply(history: &mut Vec<String>, picks: &[String]) {
        for p in picks {
            history.retain(|x| x != p);
            history.insert(0, p.clone());
        }
    }

    fn strs(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    /// Нажать «Предыдущий» через ms после начала: вернёт, какой язык теперь включён
    fn press(s: &mut Series, t0: Instant, ms: u64, history: &mut Vec<String>) -> String {
        let current = history[0].clone();
        let picks = s.press(t0 + Duration::from_millis(ms), &current, || history.clone());
        apply(history, &picks);
        history[0].clone()
    }

    // как ⌃Space с зажатым ⌃: подряд - дальше по недавним, по кругу; история после серии - как у macOS
    #[test]
    fn presses_in_a_row_go_through_recent() {
        let t0 = Instant::now();
        let mut s = Series::default();
        let mut h = strs(&["ru", "uk", "en"]);
        assert_eq!(press(&mut s, t0, 0, &mut h), "uk"); // одно нажатие - предыдущий
        assert_eq!(press(&mut s, t0, 300, &mut h), "en"); // второе подряд - следующий по недавним
        assert_eq!(h, strs(&["en", "ru", "uk"])); // выбранный, потом исходный - как после ⌃Space
        assert_eq!(press(&mut s, t0, 600, &mut h), "ru"); // по кругу - снова исходный
        assert_eq!(h, strs(&["ru", "uk", "en"])); // история как до серии
        assert_eq!(press(&mut s, t0, 900, &mut h), "uk");
    }

    #[test]
    fn single_press_after_series_returns_to_start() {
        let t0 = Instant::now();
        let mut s = Series::default();
        let mut h = strs(&["ru", "uk", "en", "de"]);
        press(&mut s, t0, 0, &mut h);
        press(&mut s, t0, 300, &mut h);
        assert_eq!(press(&mut s, t0, 600, &mut h), "de"); // три подряд - четвёртый язык
        assert_eq!(h, strs(&["de", "ru", "uk", "en"]));
        // пауза больше SERIES_GAP - новая серия: одно нажатие возвращает на исходный, как ⌃Space
        assert_eq!(press(&mut s, t0, 600 + SERIES_GAP.as_millis() as u64 + 1, &mut h), "ru");
        assert_eq!(press(&mut s, t0, 5000, &mut h), "de"); // и обратно
    }

    // язык сменили клавиатурой между нажатиями - серия начинается заново от него
    #[test]
    fn series_restarts_when_language_changed_elsewhere() {
        let t0 = Instant::now();
        let mut s = Series::default();
        let mut h = strs(&["ru", "uk", "en"]);
        assert_eq!(press(&mut s, t0, 0, &mut h), "uk");
        apply(&mut h, &strs(&["en"])); // человек сам включил английский
        assert_eq!(press(&mut s, t0, 300, &mut h), "uk"); // предыдущий для английского, а не третий в серии
    }

    #[test]
    fn two_languages_just_toggle() {
        let t0 = Instant::now();
        let mut s = Series::default();
        let mut h = strs(&["ru", "en"]);
        assert_eq!(press(&mut s, t0, 0, &mut h), "en");
        assert_eq!(press(&mut s, t0, 300, &mut h), "ru");
        assert_eq!(press(&mut s, t0, 600, &mut h), "en");
        let mut one = Series::default();
        assert!(one.press(t0, "ru", || strs(&["ru"])).is_empty()); // один язык - переключать не на что
    }

    // в истории имя раскладки, а не id: «U.S.» - это com.apple.keylayout.US
    #[test]
    fn layout_names_match_ids() {
        assert!(is_used(&used("U.S."), &layout("com.apple.keylayout.US")));
        assert!(is_used(&used("U.S. International - PC"), &layout("com.apple.keylayout.USInternational-PC")));
        assert!(!is_used(&used("Russian"), &layout("com.apple.keylayout.RussianWin")));
    }

    // настоящая история языков этого Mac: только читает, ничего не переключает.
    // cargo test real_history -- --ignored --nocapture
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore]
    fn real_history() {
        let h = mac::history();
        println!("история языков: {h:#?}");
        assert!(h.iter().any(|u| u.layout.is_some() || u.mode.is_some() || u.bundle.is_some()), "история пустая или не разобралась");
    }

    // методы ввода (японский и т.п.) записаны в истории id режима и id метода
    #[test]
    fn input_modes_match() {
        let romaji = Known {
            id: "com.apple.inputmethod.Kotoeri.RomajiTyping.Japanese".into(),
            bundle: Some("com.apple.inputmethod.Kotoeri.RomajiTyping".into()),
            mode: Some("com.apple.inputmethod.Japanese".into()),
        };
        let mode = |m: &str| Used {
            bundle: Some("com.apple.inputmethod.Kotoeri.RomajiTyping".into()),
            mode: Some(m.into()),
            ..Default::default()
        };
        assert!(is_used(&mode("com.apple.inputmethod.Japanese"), &romaji));
        assert!(!is_used(&mode("com.apple.inputmethod.Japanese.Katakana"), &romaji));
        let method = Used { bundle: Some("com.example.inputmethod".into()), ..Default::default() };
        assert!(is_used(&method, &layout("com.example.inputmethod")));
    }
}
