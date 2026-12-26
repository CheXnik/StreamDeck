// ================================================ // СКРИНШОТ
// Снимок одного монитора: PNG без потерь в папку и/или картинка в буфер обмена. Снимают системные API -
// Windows: DXGI Desktop Duplication (shot/win.rs), macOS: ScreenCaptureKit (shot/mac.rs). Здесь общее и проверяемое
// тестами: номера мониторов, имя файла, перевод пикселей, поворот, PNG. Монитор с HDR Windows отдаёт кадром HDR,
// из него - обычный PNG и/или «… HDR.png» (shot/hdr.rs, настройка «Снимок HDR»).
//
// Снимок идёт в потоке действий (он быстрый), а PNG и буфер обмена - в своём потоке: кодирование кадра 4K занимает
// заметное время, а следующие действия ждать не должны.
use crate::config::{Screenshots, ShotHdr, ShotTo};
use crate::diag;
use serde::Serialize;
use ts_rs::TS;
use std::fs;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

mod hdr;
pub use hdr::HdrFrame;

#[cfg(windows)]
mod win;
#[cfg(windows)]
use win as os;
#[cfg(windows)]
pub use win::DpiAware;
#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "macos")]
use mac as os;

/// Монитор - для окна (список в действии «Скриншот») и журнала
#[derive(TS, Serialize, Clone, Debug, PartialEq)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Monitor {
    pub id: String,   // постоянный: не меняется, если мониторы переподключили или переставили
    pub n: usize,     // номер слева направо, с 1
    pub name: String, // «LG ULTRAGEAR»; "" - система не сказала
    pub x: i32,       // место на рабочем столе - для нумерации
    pub y: i32,
    pub width: u32, // размер рабочего стола монитора в пикселях
    pub height: u32,
    pub primary: bool,
    pub hdr: bool, // сейчас включён HDR
}

impl Monitor {
    /// «монитор 2 (LG ULTRAGEAR)» - для журнала
    pub fn title(&self) -> String {
        if self.name.is_empty() {
            format!("монитор {}", self.n)
        } else {
            format!("монитор {} ({})", self.n, self.name)
        }
    }
}

/// Кадр: 8 бит на канал, RGBA, строки подряд без промежутков
#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Снимок монитора: обычный кадр или, если у монитора включён HDR, кадр HDR (пока только Windows)
#[derive(Clone, Debug, PartialEq)]
pub enum Shot {
    Sdr(Frame),
    #[cfg_attr(not(windows), allow(dead_code))]
    Hdr(HdrFrame),
}

/// Что снимку нужно от программы: папка по умолчанию и буфер обмена (он у Tauri)
#[derive(Clone)]
pub struct Env {
    pub default_folder: PathBuf,
    pub clipboard: Arc<dyn Fn(Frame) -> Result<(), String> + Send + Sync>,
}

/// Время снимка для имени файла - по-местному
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

/// Все мониторы, слева направо (на macOS - вызывать с главного потока: названия даёт AppKit)
pub fn monitors() -> Result<Vec<Monitor>, String> {
    numbered(true)
}

/// Они же с номерами; names - узнать и названия
fn numbered(names: bool) -> Result<Vec<Monitor>, String> {
    let mut list = os::monitors(names)?;
    number(&mut list);
    Ok(list)
}

/// Снять монитор: id из списка, "" - тот, где сейчас курсор
pub fn capture(id: &str) -> Result<(Monitor, Shot), String> {
    let list = numbered(false)?;
    let want = if id.is_empty() { os::cursor_monitor().ok_or("не понять, на каком мониторе курсор")? } else { id.to_string() };
    let m = list.into_iter().find(|m| m.id == want).ok_or("этот монитор не подключён: выбери другой в действии «Скриншот»")?;
    let shot = os::capture(&m)?;
    Ok((m, shot))
}

/// Снять все мониторы сразу, обычными кадрами (HDR переведён в SDR) - для выделения области (snip.rs).
/// Не снялся один (его целиком заняла игра) - остаются остальные; ни одного - ошибка первого.
/// d3d - устройство видеокарты, на котором потом рисует выделение: заводить своё каждому монитору долго
#[cfg(windows)]
pub fn capture_all(d3d: &windows::Win32::Graphics::Direct3D11::ID3D11Device) -> Result<Vec<(Monitor, Frame)>, String> {
    let list = numbered(false)?;
    std::thread::scope(|s| {
        let jobs: Vec<_> = list
            .into_iter()
            .map(|m| {
                s.spawn(move || {
                    let f = match win::capture_on(&m, Some(d3d)) {
                        Ok(Shot::Sdr(f)) => f,
                        Ok(Shot::Hdr(h)) => to_sdr(&m, &h),
                        Err(e) => {
                            diag::warn("shot", format!("{}: not captured: {e}", m.title()));
                            return Err(e);
                        }
                    };
                    Ok((m, f))
                })
            })
            .collect();
        any_of(jobs.into_iter().map(|j| j.join().unwrap_or_else(|_| Err("снимок экрана не удался".into()))))
    })
}

/// Всё, что получилось; не получилось ничего - первая ошибка
#[cfg_attr(not(windows), allow(dead_code))]
fn any_of<T>(all: impl Iterator<Item = Result<T, String>>) -> Result<Vec<T>, String> {
    let (mut good, mut bad) = (vec![], None);
    for r in all {
        match r {
            Ok(x) => good.push(x),
            Err(e) => bad = bad.or(Some(e)),
        }
    }
    if good.is_empty() { Err(bad.unwrap_or_else(|| "мониторов не видно".into())) } else { Ok(good) }
}

pub fn now() -> Stamp {
    os_time::local()
}

/// Что сделать из снимка: (обычный PNG в папку, «… HDR.png» в папку). Буфер обмена - всегда обычный кадр
fn files(shot: &Shot, to: ShotTo, hdr: ShotHdr) -> (bool, bool) {
    let file = matches!(to, ShotTo::File | ShotTo::Both);
    match shot {
        Shot::Sdr(_) => (file, false),
        Shot::Hdr(_) => (file && hdr != ShotHdr::Hdr, file && hdr != ShotHdr::Sdr),
    }
}

/// Отдать снимок: PNG в папку dir и/или в буфер обмена. Вернёт, куда отдано, - для журнала. Буфер обмена - первым: папка бывает
/// медленной или недоступной, а картинку уже вставляют. Не вышло одно - остальное всё равно делается
pub fn deliver(m: &Monitor, shot: Shot, to: ShotTo, cfg: &Screenshots, dir: &Path, env: &Env, at: Stamp) -> Result<String, String> {
    let (sdr_file, hdr_file) = files(&shot, to, cfg.hdr);
    let clip = matches!(to, ShotTo::Clipboard | ShotTo::Both);
    let (sdr, hdr) = match shot {
        Shot::Sdr(f) => (Some(f), None),
        Shot::Hdr(h) => (if sdr_file || clip { Some(to_sdr(m, &h)) } else { None }, Some(h)),
    };
    let (mut done, mut bad) = (vec![], vec![]);
    let mut note = |what: String, r: Result<(), String>| match r {
        Ok(()) => done.push(what),
        Err(e) => bad.push(e),
    };
    if let (true, Some(f)) = (clip, &sdr) {
        note("буфер обмена".into(), (env.clipboard)(f.clone()).map_err(|e| format!("не удалось положить в буфер обмена: {e}")));
    }
    if !(sdr_file || hdr_file) {
        // файлы не нужны
    } else if let Err(e) = fs::create_dir_all(dir) {
        note(String::new(), Err(format!("не создать папку {}: {e}", dir.display())));
    } else {
        let ends: Vec<&str> = [(sdr_file, ".png"), (hdr_file, HDR_END)].into_iter().filter(|e| e.0).map(|e| e.1).collect();
        let base = reserve(dir, &file_name(&cfg.name, at, m.n), &ends);
        if let (true, Some(f)) = (sdr_file, &sdr) {
            let path = dir.join(format!("{base}.png"));
            note(path.display().to_string(), write_png(&path, f));
        }
        if let (true, Some(h)) = (hdr_file, &hdr) {
            let (path, t) = (dir.join(format!("{base}{HDR_END}")), Instant::now());
            let r = hdr::write_png(&path, h);
            if r.is_ok() {
                diag::info("shot", format!("{}: HDR PNG written in {} ms", m.title(), t.elapsed().as_millis()));
            }
            note(path.display().to_string(), r);
        }
    }
    let (done, bad) = (done.join(" и "), bad.join("; "));
    match (bad.is_empty(), done.is_empty()) {
        (true, _) => Ok(done),
        (false, true) => Err(bad),
        (false, false) => Err(format!("{bad}. Получилось: {done}")),
    }
}

/// Конец имени файла с HDR: «Скриншот … HDR.png» рядом с обычным «Скриншот ….png»
pub const HDR_END: &str = " HDR.png";

/// Кадр HDR -> обычный; как перевели - в технический журнал (по нему видно, если снимок вышел не таким)
fn to_sdr(m: &Monitor, h: &HdrFrame) -> Frame {
    let t = Instant::now();
    let (f, squeezed) = h.to_sdr();
    diag::info(
        "shot",
        format!(
            "{}: HDR frame {}x{}, SDR white {:.0} nits, display peak {:.0} nits, {} in {} ms",
            m.title(),
            h.width,
            h.height,
            h.white,
            h.peak,
            squeezed.map_or("nothing brighter than white".into(), |top| format!("highlights up to {top:.0} nits squeezed into white")),
            t.elapsed().as_millis()
        ),
    );
    f
}

/// Номера слева направо (при равенстве - сверху вниз): так их видно на столе
fn number(list: &mut [Monitor]) {
    list.sort_by_key(|m| (m.x, m.y));
    for (i, m) in list.iter_mut().enumerate() {
        m.n = i + 1;
    }
}


// ================================================ // ИМЯ ФАЙЛА
/// Имя по шаблону: %Y %m %d - дата, %H %M %S - время, %N - номер монитора, %% - сам знак %.
/// Знаки, которые нельзя в именах файлов (Windows строже всех), заменяются дефисом
pub fn file_name(pattern: &str, t: Stamp, n: usize) -> String {
    let mut out = String::new();
    let mut it = pattern.chars();
    while let Some(c) = it.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('Y') => out += &format!("{:04}", t.year),
            Some('m') => out += &format!("{:02}", t.month),
            Some('d') => out += &format!("{:02}", t.day),
            Some('H') => out += &format!("{:02}", t.hour),
            Some('M') => out += &format!("{:02}", t.minute),
            Some('S') => out += &format!("{:02}", t.second),
            Some('N') => out += &n.to_string(),
            Some('%') => out.push('%'),
            Some(o) => {
                out.push('%');
                out.push(o);
            }
            None => out.push('%'),
        }
    }
    let clean: String = out.chars().map(|c| if c.is_control() || "\\/:*?\"<>|".contains(c) { '-' } else { c }).collect();
    // точки и пробелы в конце имени Windows молча отрезает - лучше сразу без них
    let clean = clean.trim().trim_end_matches(['.', ' ']).to_string();
    if clean.is_empty() {
        "Скриншот".into()
    } else {
        clean
    }
}

/// Свободное имя без конца: «имя», а если «имя.png» (или «имя HDR.png» - все концы из ends) занято - «имя (2)» и т.д.
/// (два снимка в одну секунду). Пара обычный + HDR получает одно имя
pub fn free_base(dir: &Path, base: &str, ends: &[&str]) -> String {
    let free = |b: &str| ends.iter().all(|e| !dir.join(format!("{b}{e}")).exists());
    if free(base) {
        return base.to_string();
    }
    (2..).map(|i| format!("{base} ({i})")).find(|b| free(b)).expect("свободное имя найдётся")
}

/// Свободное имя, и сразу занять его пустыми файлами: снимки пишутся каждый в своём потоке, и пока первый кодируется,
/// второй в ту же секунду увидел бы имя свободным. Не записался снимок - пустой файл уберёт png_file
fn reserve(dir: &Path, base: &str, ends: &[&str]) -> String {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    let base = free_base(dir, base, ends);
    for e in ends {
        let _ = fs::File::create(dir.join(format!("{base}{e}"))); // не вышло - об этом скажет сама запись
    }
    base
}


// ================================================ // ПИКСЕЛИ И PNG
/// Строки BGRA с шагом pitch байт (видеокарта выравнивает строки) -> RGBA подряд, непрозрачный
#[cfg_attr(not(windows), allow(dead_code))] // кадр BGRA отдаёт DXGI; macOS сразу рисует в RGBA
pub fn bgra_to_rgba(src: &[u8], width: u32, height: u32, pitch: usize) -> Vec<u8> {
    let row = width as usize * 4;
    let mut out = vec![0; row * height as usize];
    // место уже есть - компилятор переставляет байты пачками: кадр 4K в разы быстрее, чем дописывать по пикселю
    for (y, line) in out.chunks_exact_mut(row.max(1)).enumerate() {
        for (o, px) in line.chunks_exact_mut(4).zip(src[y * pitch..y * pitch + row].chunks_exact(4)) {
            o.copy_from_slice(&[px[2], px[1], px[0], 255]);
        }
    }
    out
}

/// Повернуть кадр по часовой стрелке на 90, 180 или 270 градусов
#[cfg_attr(not(windows), allow(dead_code))] // поворачивает только DXGI; ScreenCaptureKit отдаёт кадр как на экране
pub fn rotate(f: Frame, degrees: u32) -> Frame {
    let (rgba, width, height) = rotate_px(f.rgba, f.width, f.height, 4, degrees);
    Frame { width, height, rgba }
}

/// То же для любых пикселей (по n чисел на пиксель: RGBA 8 бит или HDR): (пиксели, ширина, высота)
#[cfg_attr(not(windows), allow(dead_code))]
pub fn rotate_px<T: Copy + Default>(px: Vec<T>, width: u32, height: u32, n: usize, degrees: u32) -> (Vec<T>, u32, u32) {
    let (w, h) = (width as usize, height as usize);
    let (nw, nh) = match degrees % 360 {
        0 => return (px, width, height),
        180 => (w, h),
        _ => (h, w),
    };
    let mut out = vec![T::default(); px.len()];
    for y in 0..h {
        for x in 0..w {
            let (nx, ny) = match degrees % 360 {
                90 => (h - 1 - y, x),
                180 => (w - 1 - x, h - 1 - y),
                _ => (y, w - 1 - x), // 270
            };
            let (s, d) = ((y * w + x) * n, (ny * nw + nx) * n);
            out[d..d + n].copy_from_slice(&px[s..s + n]);
        }
    }
    (out, nw as u32, nh as u32)
}

/// PNG без потерь: 8 бит, RGB (прозрачности у экрана нет), помечен как sRGB
pub fn write_png(path: &Path, f: &Frame) -> Result<(), String> {
    png_file(path, f.width, f.height, |mut enc| {
        enc.set_depth(png::BitDepth::Eight);
        enc.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
        let mut w = enc.write_header()?;
        let rgb: Vec<u8> = f.rgba.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
        w.write_image_data(&rgb)?;
        Ok(w.finish()?)
    })
}

type PngEncoder = png::Encoder<'static, BufWriter<fs::File>>;

/// Файл PNG (RGB): write дописывает своё - глубину, метки, пиксели. Не вышло - недописанный файл не остаётся
fn png_file(path: &Path, width: u32, height: u32, write: impl FnOnce(PngEncoder) -> Result<(), Box<dyn std::error::Error>>) -> Result<(), String> {
    let made = fs::File::create(path).map_err(Into::into).and_then(|f| {
        let mut enc = png::Encoder::new(BufWriter::new(f), width, height);
        enc.set_color(png::ColorType::Rgb);
        enc.set_compression(png::Compression::Fast); // без потерь при любом сжатии; Fast - быстро и не сильно больше
        write(enc)
    });
    made.map_err(|e| {
        let _ = fs::remove_file(path);
        format!("не удалось записать {}: {e}", path.display())
    })
}


// ================================================ // МЕСТНОЕ ВРЕМЯ
#[cfg(windows)]
mod os_time {
    pub fn local() -> super::Stamp {
        let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
        super::Stamp {
            year: t.wYear,
            month: t.wMonth as u8,
            day: t.wDay as u8,
            hour: t.wHour as u8,
            minute: t.wMinute as u8,
            second: t.wSecond as u8,
        }
    }
}

#[cfg(unix)]
mod os_time {
    use std::ffi::{c_char, c_int, c_long};

    #[repr(C)]
    struct Tm {
        sec: c_int,
        min: c_int,
        hour: c_int,
        mday: c_int,
        mon: c_int,
        year: c_int,
        wday: c_int,
        yday: c_int,
        isdst: c_int,
        gmtoff: c_long,
        zone: *const c_char,
    }
    extern "C" {
        fn time(t: *mut c_long) -> c_long;
        fn localtime_r(t: *const c_long, out: *mut Tm) -> *mut Tm;
    }

    pub fn local() -> super::Stamp {
        let mut tm: Tm = unsafe { std::mem::zeroed() };
        unsafe {
            let t = time(std::ptr::null_mut());
            localtime_r(&t, &mut tm);
        }
        super::Stamp {
            year: (tm.year + 1900) as u16,
            month: (tm.mon + 1) as u8,
            day: tm.mday as u8,
            hour: tm.hour as u8,
            minute: tm.min as u8,
            second: tm.sec as u8,
        }
    }
}


// ================================================ // ДРУГИЕ ОС
#[cfg(not(any(windows, target_os = "macos")))]
mod os {
    use super::{Monitor, Shot};
    const NO: &str = "скриншоты пока умеют только Windows и macOS";

    pub fn monitors(_names: bool) -> Result<Vec<Monitor>, String> {
        Err(NO.into())
    }
    pub fn cursor_monitor() -> Option<String> {
        None
    }
    pub fn capture(_m: &Monitor) -> Result<Shot, String> {
        Err(NO.into())
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    const T: Stamp = Stamp { year: 2026, month: 12, day: 3, hour: 9, minute: 5, second: 7 };

    #[test]
    fn names_from_pattern() {
        assert_eq!(file_name("Скриншот %Y-%m-%d %H-%M-%S", T, 1), "Скриншот 2026-12-03 09-05-07");
        assert_eq!(file_name("%N_%H%M%S", T, 2), "2_090507");
        assert_eq!(file_name("100%% %x %", T, 1), "100% %x %"); // неизвестное - как есть
        assert_eq!(file_name("a/b:c*?\"<>|d", T, 1), "a-b-c------d"); // запрещённые в именах знаки
        assert_eq!(file_name("снимок. ", T, 1), "снимок");
        assert_eq!(file_name("  ", T, 1), "Скриншот");
    }

    #[test]
    fn same_second_gets_number() {
        let dir = std::env::temp_dir().join(format!("streamdeck-shot-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let both = [".png", HDR_END];
        assert_eq!(free_base(&dir, "s", &both), "s");
        fs::write(dir.join("s.png"), b"x").unwrap();
        assert_eq!(free_base(&dir, "s", &[".png"]), "s (2)");
        assert_eq!(free_base(&dir, "s", &[HDR_END]), "s");
        // пара получает одно имя: занят любой из двух - дальше
        fs::write(dir.join("s (2) HDR.png"), b"x").unwrap();
        assert_eq!(free_base(&dir, "s", &both), "s (3)");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn shots_at_once_get_their_own_names() {
        let dir = std::env::temp_dir().join(format!("streamdeck-names-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let mut names = std::thread::scope(|s| [(); 8].map(|_| s.spawn(|| reserve(&dir, "s", &[HDR_END]))).map(|j| j.join().unwrap()));
        names.sort();
        assert_eq!(names, ["s", "s (2)", "s (3)", "s (4)", "s (5)", "s (6)", "s (7)", "s (8)"]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn hdr_setting_picks_files() {
        let sdr = Shot::Sdr(Frame { width: 1, height: 1, rgba: vec![0; 4] });
        let hdr = Shot::Hdr(HdrFrame { width: 1, height: 1, px: vec![0; 4], white: 200.0, peak: 0.0 });
        // обычный монитор: настройка HDR ни при чём
        assert_eq!(files(&sdr, ShotTo::File, ShotHdr::Hdr), (true, false));
        assert_eq!(files(&hdr, ShotTo::Both, ShotHdr::Both), (true, true));
        assert_eq!(files(&hdr, ShotTo::File, ShotHdr::Sdr), (true, false));
        assert_eq!(files(&hdr, ShotTo::File, ShotHdr::Hdr), (false, true));
        assert_eq!(files(&hdr, ShotTo::Clipboard, ShotHdr::Both), (false, false));
    }

    #[test]
    fn broken_folder_does_not_lose_the_picture() {
        let dir = std::env::temp_dir().join(format!("streamdeck-deliver-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let busy = dir.join("файл, а не папка");
        fs::write(&busy, b"x").unwrap();
        let m = Monitor { id: "m".into(), n: 1, name: String::new(), x: 0, y: 0, width: 1, height: 1, primary: true, hdr: false };
        let f = Frame { width: 1, height: 1, rgba: vec![1, 2, 3, 255] };
        let got = Arc::new(Mutex::new(vec![]));
        let put = got.clone();
        let mut env = Env { default_folder: dir.clone(), clipboard: Arc::new(move |f| Ok(put.lock().unwrap().push(f))) };
        let go = |env: &Env, to, folder: &Path| deliver(&m, Shot::Sdr(f.clone()), to, &Screenshots::default(), folder, env, T);
        // папки нет и не создать - картинка всё равно в буфере обмена
        let e = go(&env, ShotTo::Both, &busy).unwrap_err();
        assert!(e.starts_with("не создать папку") && e.ends_with("Получилось: буфер обмена"), "{e}");
        assert_eq!(*got.lock().unwrap(), [f.clone()]);
        // буфер обмена занят - файл всё равно записан
        env.clipboard = Arc::new(|_| Err("занят".into()));
        let e = go(&env, ShotTo::Both, &dir).unwrap_err();
        assert!(e.starts_with("не удалось положить в буфер обмена: занят") && e.ends_with(".png"), "{e}");
        assert_eq!(fs::read_dir(&dir).unwrap().filter(|x| x.as_ref().unwrap().path().extension().is_some_and(|x| x == "png")).count(), 1);
        assert_eq!(go(&env, ShotTo::Clipboard, &busy), Err("не удалось положить в буфер обмена: занят".into()));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn one_busy_monitor_does_not_stop_the_rest() {
        assert_eq!(any_of([Err("занят".to_string()), Ok(2)].into_iter()), Ok(vec![2]));
        assert_eq!(any_of::<u8>([Err("занят".to_string()), Err("другой".into())].into_iter()), Err("занят".into()));
        assert!(any_of::<u8>(std::iter::empty()).is_err());
    }

    #[test]
    fn monitors_numbered_left_to_right() {
        let m = |id: &str, x, y| Monitor { id: id.into(), n: 0, name: String::new(), x, y, width: 1, height: 1, primary: false, hdr: false };
        let mut list = vec![m("right", 3840, 9), m("left", 0, 0), m("far-left", -1920, 200)];
        number(&mut list);
        let order: Vec<(&str, usize)> = list.iter().map(|m| (m.id.as_str(), m.n)).collect();
        assert_eq!(order, [("far-left", 1), ("left", 2), ("right", 3)]);
        assert_eq!(list[0].title(), "монитор 1");
    }

    #[test]
    fn bgra_rows_with_padding() {
        // 2x2, строка 12 байт: 8 байт пикселей + 4 байта выравнивания
        let src = [1, 2, 3, 0, 4, 5, 6, 0, 9, 9, 9, 9, 7, 8, 9, 0, 10, 11, 12, 0, 9, 9, 9, 9];
        assert_eq!(bgra_to_rgba(&src, 2, 2, 12), [3, 2, 1, 255, 6, 5, 4, 255, 9, 8, 7, 255, 12, 11, 10, 255]);
    }

    #[test]
    fn rotations() {
        // 2x1: [A B] -> 90° по часовой: столбец A над B
        let px = |v: u8| [v, v, v, 255];
        let f = Frame { width: 2, height: 1, rgba: [px(1), px(2)].concat() };
        let r90 = rotate(f.clone(), 90);
        assert_eq!((r90.width, r90.height), (1, 2));
        assert_eq!(r90.rgba, [px(1), px(2)].concat());
        let r180 = rotate(f.clone(), 180);
        assert_eq!(r180.rgba, [px(2), px(1)].concat());
        let r270 = rotate(f.clone(), 270);
        assert_eq!(r270.rgba, [px(2), px(1)].concat());
        assert_eq!(rotate(rotate(f.clone(), 90), 270), f);
    }

    // Настоящий снимок всех мониторов этого компьютера - вручную: cargo test real_capture -- --ignored --nocapture
    // PNG кладутся в папку из SHOT_DIR (или во временную); монитор с HDR - два файла, обычный и HDR
    #[test]
    #[ignore]
    fn real_capture() {
        let dir = std::env::var("SHOT_DIR").map(PathBuf::from).unwrap_or_else(|_| std::env::temp_dir().join("streamdeck-real"));
        fs::create_dir_all(&dir).unwrap();
        let list = monitors().unwrap();
        assert!(!list.is_empty());
        for m in &list {
            let t = Instant::now();
            let (got, shot) = capture(&m.id).unwrap();
            let grab = t.elapsed();
            let f = match &shot {
                Shot::Sdr(f) => f.clone(),
                Shot::Hdr(h) => {
                    let (f, squeezed) = h.to_sdr();
                    println!("  HDR: белый SDR {} нит, монитор до {} нит, сжато до {squeezed:?}, в SDR за {:?}", h.white, h.peak, t.elapsed() - grab);
                    hdr::write_png(&dir.join(format!("monitor-{}{HDR_END}", m.n)), h).unwrap();
                    f
                }
            };
            write_png(&dir.join(format!("monitor-{}.png", m.n)), &f).unwrap();
            println!("{} {}x{} hdr={} id={} | кадр {}x{} за {grab:?}, PNG за {:?}", got.title(), m.width, m.height, m.hdr, m.id, f.width, f.height, t.elapsed() - grab);
            assert_eq!(got.id, m.id);
            assert_eq!(matches!(shot, Shot::Hdr(_)), m.hdr && cfg!(windows), "кадр HDR - у монитора с HDR");
            assert!(f.rgba.chunks_exact(4).any(|p| p[0] > 16 || p[1] > 16 || p[2] > 16), "кадр чёрный");
        }
        let (m, _) = capture("").unwrap();
        println!("под курсором: {}", m.title());
    }

    #[test]
    fn png_roundtrip() {
        let dir = std::env::temp_dir().join(format!("streamdeck-png-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("t.png");
        let f = Frame { width: 2, height: 1, rgba: vec![255, 0, 0, 255, 0, 0, 255, 255] };
        write_png(&path, &f).unwrap();
        let dec = png::Decoder::new(std::io::BufReader::new(fs::File::open(&path).unwrap()));
        let mut r = dec.read_info().unwrap();
        let mut buf = vec![0; r.output_buffer_size().unwrap()];
        r.next_frame(&mut buf).unwrap();
        assert_eq!(&buf[..6], &[255, 0, 0, 0, 0, 255]); // RGB, без прозрачности
        let _ = fs::remove_dir_all(&dir);
    }
}
