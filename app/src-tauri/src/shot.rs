// ================================================ // СКРИНШОТ
// Снимок одного монитора: PNG без потерь в папку и/или картинка в буфер обмена. Снимают системные API -
// Windows: DXGI Desktop Duplication (shot/win.rs), macOS: ScreenCaptureKit (shot/mac.rs). Здесь общее и проверяемое
// тестами: номера мониторов, имя файла, перевод пикселей, поворот, PNG.
//
// Снимок идёт в потоке действий (он быстрый), а PNG и буфер обмена - в своём потоке: кодирование кадра 4K занимает
// заметное время, а следующие действия ждать не должны.
use crate::config::{Screenshots, ShotTo};
use serde::Serialize;
use ts_rs::TS;
use std::fs;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[cfg(windows)]
mod win;
#[cfg(windows)]
use win as os;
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
    let mut list = os::monitors(true)?;
    number(&mut list);
    Ok(list)
}

/// Снять монитор: id из списка, "" - тот, где сейчас курсор
pub fn capture(id: &str) -> Result<(Monitor, Frame), String> {
    let mut list = os::monitors(false)?;
    number(&mut list);
    let want = if id.is_empty() { os::cursor_monitor().ok_or("не понять, на каком мониторе курсор")? } else { id.to_string() };
    let m = list.into_iter().find(|m| m.id == want).ok_or("этот монитор не подключён: выбери другой в действии «Скриншот»")?;
    let frame = os::capture(&m)?;
    Ok((m, frame))
}

pub fn now() -> Stamp {
    os_time::local()
}

/// Отдать снимок: PNG в папку dir и/или в буфер обмена. Вернёт, куда отдано, - для журнала
pub fn deliver(m: &Monitor, frame: Frame, to: ShotTo, cfg: &Screenshots, dir: &Path, env: &Env, at: Stamp) -> Result<String, String> {
    let mut done = vec![];
    if matches!(to, ShotTo::File | ShotTo::Both) {
        fs::create_dir_all(dir).map_err(|e| format!("не создать папку {}: {e}", dir.display()))?;
        let path = free_path(dir, &file_name(&cfg.name, at, m.n));
        write_png(&path, &frame)?;
        done.push(path.display().to_string());
    }
    if matches!(to, ShotTo::Clipboard | ShotTo::Both) {
        (env.clipboard)(frame).map_err(|e| format!("не удалось положить в буфер обмена: {e}"))?;
        done.push("буфер обмена".to_string());
    }
    Ok(done.join(" и "))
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

/// Свободное имя: «имя.png», занято - «имя (2).png» и т.д. (два снимка в одну секунду)
pub fn free_path(dir: &Path, base: &str) -> PathBuf {
    let first = dir.join(format!("{base}.png"));
    if !first.exists() {
        return first;
    }
    (2..).map(|i| dir.join(format!("{base} ({i}).png"))).find(|p| !p.exists()).expect("свободное имя найдётся")
}


// ================================================ // ПИКСЕЛИ И PNG
/// Строки BGRA с шагом pitch байт (видеокарта выравнивает строки) -> RGBA подряд, непрозрачный
#[cfg_attr(not(windows), allow(dead_code))] // кадр BGRA отдаёт DXGI; macOS сразу рисует в RGBA
pub fn bgra_to_rgba(src: &[u8], width: u32, height: u32, pitch: usize) -> Vec<u8> {
    let row = width as usize * 4;
    let mut out = Vec::with_capacity(row * height as usize);
    for y in 0..height as usize {
        for px in src[y * pitch..y * pitch + row].chunks_exact(4) {
            out.extend_from_slice(&[px[2], px[1], px[0], 255]);
        }
    }
    out
}

/// Повернуть кадр по часовой стрелке на 90, 180 или 270 градусов
#[cfg_attr(not(windows), allow(dead_code))] // поворачивает только DXGI; ScreenCaptureKit отдаёт кадр как на экране
pub fn rotate(f: Frame, degrees: u32) -> Frame {
    let (w, h) = (f.width as usize, f.height as usize);
    let (nw, nh) = match degrees % 360 {
        0 => return f,
        180 => (w, h),
        _ => (h, w),
    };
    let mut out = vec![0u8; f.rgba.len()];
    for y in 0..h {
        for x in 0..w {
            let (nx, ny) = match degrees % 360 {
                90 => (h - 1 - y, x),
                180 => (w - 1 - x, h - 1 - y),
                _ => (y, w - 1 - x), // 270
            };
            let (s, d) = ((y * w + x) * 4, (ny * nw + nx) * 4);
            out[d..d + 4].copy_from_slice(&f.rgba[s..s + 4]);
        }
    }
    Frame { width: nw as u32, height: nh as u32, rgba: out }
}

/// PNG без потерь: 8 бит, RGB (прозрачности у экрана нет), помечен как sRGB
pub fn write_png(path: &Path, f: &Frame) -> Result<(), String> {
    let result = (|| -> Result<(), Box<dyn std::error::Error>> {
        let mut enc = png::Encoder::new(BufWriter::new(fs::File::create(path)?), f.width, f.height);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
        enc.set_compression(png::Compression::Fast); // без потерь при любом сжатии; Fast - быстро и не сильно больше
        let mut w = enc.write_header()?;
        let rgb: Vec<u8> = f.rgba.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
        w.write_image_data(&rgb)?;
        w.finish()?;
        Ok(())
    })();
    result.map_err(|e| {
        let _ = fs::remove_file(path); // недописанный файл не оставляем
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
    use super::{Frame, Monitor};
    const NO: &str = "скриншоты пока умеют только Windows и macOS";

    pub fn monitors(_names: bool) -> Result<Vec<Monitor>, String> {
        Err(NO.into())
    }
    pub fn cursor_monitor() -> Option<String> {
        None
    }
    pub fn capture(_m: &Monitor) -> Result<Frame, String> {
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
        let first = free_path(&dir, "s");
        assert_eq!(first, dir.join("s.png"));
        fs::write(&first, b"x").unwrap();
        assert_eq!(free_path(&dir, "s"), dir.join("s (2).png"));
        let _ = fs::remove_dir_all(&dir);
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
    // PNG кладутся в папку из SHOT_DIR (или во временную)
    #[test]
    #[ignore]
    fn real_capture() {
        let dir = std::env::var("SHOT_DIR").map(PathBuf::from).unwrap_or_else(|_| std::env::temp_dir().join("streamdeck-real"));
        fs::create_dir_all(&dir).unwrap();
        let list = monitors().unwrap();
        assert!(!list.is_empty());
        for m in &list {
            let t = std::time::Instant::now();
            let (got, f) = capture(&m.id).unwrap();
            let grab = t.elapsed();
            let path = dir.join(format!("monitor-{}.png", m.n));
            write_png(&path, &f).unwrap();
            println!("{} {}x{} hdr={} id={} | кадр {}x{} за {grab:?}, PNG за {:?}", got.title(), m.width, m.height, m.hdr, m.id, f.width, f.height, t.elapsed() - grab);
            assert_eq!(got.id, m.id);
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
