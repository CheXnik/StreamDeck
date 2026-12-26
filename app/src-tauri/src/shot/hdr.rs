// ================================================ // СКРИНШОТ: HDR
// Монитор с включённым HDR Windows собирает в 16-битных числах с плавающей точкой (scRGB): свет линейный, цвета BT.709,
// 1.0 = 80 нит. Окна и рабочий стол (SDR) светят до «белого SDR» (ползунок «Яркость SDR-содержимого» в параметрах HDR),
// игры и видео - ярче, до тысяч нит. Из такого кадра получаются два файла:
// - SDR (`to_sdr`) - обычный 8-битный PNG, его поймёт любая программа. Белый SDR становится белым (255), окна - такими же,
//   как на экране; блики ярче белого не обрезаются, а мягко сжимаются в него (кривая BT.2390, по самому яркому каналу
//   пикселя, чтобы не съезжали оттенки);
// - HDR (`write_png`) - PNG 16 бит в PQ и BT.2020 (как HDR10) с меткой cICP: всё, что было на экране, без потерь.
//   В HDR его показывают Chrome и Edge; программа, которая метку не читает, покажет его блёклым.
use super::Frame;
use std::fs;
use std::io::BufWriter;
use std::ops::Range;
use std::path::Path;
use std::sync::OnceLock;
use std::thread;

/// scRGB: 1.0 - это 80 нит
pub const SCRGB_NITS: f32 = 80.0;
/// Белый SDR, если Windows его не сказала: опорный белый BT.2408
#[cfg_attr(not(windows), allow(dead_code))] // кадр HDR пока снимает только Windows
pub const DEFAULT_WHITE: f32 = 203.0;
/// Самое яркое, что сжимается в белый SDR, - 99.9 % пикселей не ярче: солнце и искры в кадре
/// не должны затемнять всё остальное. Пиксели ярче становятся белыми
const TOP_SHARE: f64 = 0.999;

/// Кадр HDR, как его отдаёт Windows: RGBA в half float (binary16), scRGB, строки подряд
#[derive(Clone, Debug, PartialEq)]
pub struct HdrFrame {
    pub width: u32,
    pub height: u32,
    pub px: Vec<u16>, // по 4 числа на пиксель
    pub white: f32,   // белый SDR этого монитора, нит
    pub peak: f32,    // сколько монитор может показать, нит (EDID); 0 - неизвестно
}

/// Как кадр переведён в SDR - для журнала
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tone {
    pub top: f32,       // самое яркое в кадре (нит), что сжато в белый; ярче - белое
    pub squeezed: bool, // были блики ярче белого SDR - их сжимала кривая
}

/// Строки RGBA half float с шагом pitch байт (видеокарта выравнивает строки) -> числа подряд
#[cfg_attr(not(windows), allow(dead_code))]
pub fn half_rows(src: &[u8], width: u32, height: u32, pitch: usize) -> Vec<u16> {
    let row = width as usize * 8;
    let mut out = Vec::with_capacity(width as usize * height as usize * 4);
    for y in 0..height as usize {
        out.extend(src[y * pitch..y * pitch + row].chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])));
    }
    out
}

impl HdrFrame {
    /// Обычный кадр (8 бит, sRGB): белый SDR - белый, блики сжаты кривой BT.2390
    pub fn to_sdr(&self) -> (Frame, Tone) {
        let (w, h) = (self.width as usize, self.height as usize);
        let white = self.white;
        let top = self.top();
        let curve = Curve::new(top, white);
        let mut rgba = vec![0u8; w * h * 4];
        par_rows(&mut rgba, w * 4, h, |y0, out| {
            for (i, o) in out.chunks_exact_mut(4).enumerate() {
                let [mut r, mut g, mut b] = into_gamut(self.nits(y0 * w + i));
                let m = r.max(g).max(b);
                if m > curve.knee {
                    let k = curve.apply(m) / m;
                    (r, g, b) = (r * k, g * k, b * k);
                }
                o.copy_from_slice(&[srgb8(r / white), srgb8(g / white), srgb8(b / white), 255]);
            }
        });
        (Frame { width: self.width, height: self.height, rgba }, Tone { top, squeezed: curve.knee.is_finite() })
    }

    /// Свет пикселя i в нитах (BT.709; бывает меньше нуля - цвета шире BT.709)
    fn nits(&self, i: usize) -> [f32; 3] {
        let lut = halves();
        let p = &self.px[i * 4..i * 4 + 3];
        [lut[p[0] as usize] * SCRGB_NITS, lut[p[1] as usize] * SCRGB_NITS, lut[p[2] as usize] * SCRGB_NITS]
    }

    /// Что сжимать в белый: TOP_SHARE пикселей не ярче (по самому яркому каналу), но не ярче самого монитора
    /// и не темнее белого SDR. Считается по каждому второму пикселю в каждой второй строке - хватает с запасом
    fn top(&self) -> f32 {
        let (w, h) = (self.width as usize, self.height as usize);
        let hists = par_ranges(h.div_ceil(2), |rows| {
            // корзина - старшие 16 бит числа f32 (порядок и 7 бит мантиссы): шаг меньше 1 %
            let mut hist = vec![0u32; 1 << 15];
            for y in rows {
                for x in (0..w).step_by(2) {
                    let [r, g, b] = into_gamut(self.nits(y * 2 * w + x));
                    hist[(r.max(g).max(b).to_bits() >> 16) as usize & 0x7fff] += 1;
                }
            }
            hist
        });
        let mut hist = vec![0u64; 1 << 15];
        for part in hists {
            hist.iter_mut().zip(part).for_each(|(a, b)| *a += b as u64);
        }
        let need = (hist.iter().sum::<u64>() as f64 * TOP_SHARE).ceil() as u64;
        let (mut seen, mut top) = (0u64, 0.0f32);
        for (i, &n) in hist.iter().enumerate() {
            seen += n;
            if seen >= need && n > 0 {
                top = f32::from_bits(((i as u32) + 1) << 16); // верхняя граница корзины
                break;
            }
        }
        if self.peak > self.white {
            top = top.min(self.peak); // ярче монитор не покажет - и на снимке незачем
        }
        top.max(self.white)
    }
}

/// HDR-файл: PNG 16 бит, BT.2020, PQ (cICP 9/16/0/1, как HDR10) и яркость кадра (cLLI) - всё, что было на экране
pub fn write_png(path: &Path, f: &HdrFrame) -> Result<(), String> {
    let (w, h) = (f.width as usize, f.height as usize);
    let mut data = vec![0u8; w * h * 6];
    let stats = par_rows(&mut data, w * 6, h, |y0, out| {
        let (mut max, mut sum) = (0.0f32, 0.0f64);
        for (i, o) in out.chunks_exact_mut(6).enumerate() {
            let c = to_bt2020(f.nits(y0 * w + i)).map(|v| v.clamp(0.0, 10000.0));
            let m = c[0].max(c[1]).max(c[2]);
            max = max.max(m);
            sum += m as f64;
            for (k, v) in c.into_iter().enumerate() {
                let q = (pq(v as f64 / 10000.0) * 65535.0).round() as u16;
                o[k * 2..k * 2 + 2].copy_from_slice(&q.to_be_bytes());
            }
        }
        (max, sum)
    });
    let max_cll = stats.iter().fold(0.0f32, |a, s| a.max(s.0));
    let max_fall = stats.iter().map(|s| s.1).sum::<f64>() / (w * h).max(1) as f64;

    let result = (|| -> Result<(), Box<dyn std::error::Error>> {
        let mut enc = png::Encoder::new(BufWriter::new(fs::File::create(path)?), f.width, f.height);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Sixteen);
        enc.set_compression(png::Compression::Fast);
        let mut wr = enc.write_header()?;
        // метки - до данных (IDAT). cICP главнее sRGB/iCCP, поэтому тех здесь нет
        wr.write_chunk(png::chunk::cICP, &[9, 16, 0, 1])?; // BT.2020, PQ, RGB, полный диапазон
        let cll = |nits: f64| ((nits.clamp(0.0, 10000.0) * 10000.0).round() as u32).to_be_bytes(); // в 0.0001 нит
        wr.write_chunk(png::chunk::cLLI, &[cll(max_cll as f64), cll(max_fall)].concat())?;
        wr.write_image_data(&data)?;
        wr.finish()?;
        Ok(())
    })();
    result.map_err(|e| {
        let _ = fs::remove_file(path); // недописанный файл не оставляем
        format!("не удалось записать {}: {e}", path.display())
    })
}


// ================================================ // ЦВЕТ И КРИВЫЕ
/// half float -> f32 для всех 65536 значений: таблица быстрее, чем разбирать биты каждого пикселя 4K
fn halves() -> &'static [f32] {
    static LUT: OnceLock<Vec<f32>> = OnceLock::new();
    LUT.get_or_init(|| (0..=u16::MAX).map(half).collect())
}

fn half(h: u16) -> f32 {
    let sign = if h & 0x8000 != 0 { -1.0 } else { 1.0 };
    let (e, m) = ((h >> 10) & 0x1f, (h & 0x3ff) as f32);
    match e {
        0 => sign * m * (1.0 / 16_777_216.0),                  // субнормальные: m * 2^-24
        31 if m == 0.0 => sign * 10000.0 / SCRGB_NITS,          // бесконечность - предел PQ, 10000 нит
        31 => 0.0,                                               // NaN
        _ => sign * (1.0 + m / 1024.0) * 2f32.powi(e as i32 - 15),
    }
}

/// Цвет шире BT.709 (отрицательный канал) - к серому той же яркости, пока канал не станет нулём: оттенок
/// остаётся, а не переворачивается, как при обрезке канала
fn into_gamut(c: [f32; 3]) -> [f32; 3] {
    let lo = c[0].min(c[1]).min(c[2]);
    if lo >= 0.0 {
        return c;
    }
    let y = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
    if y <= 0.0 {
        return [0.0; 3];
    }
    let t = y / (y - lo);
    c.map(|v| (y + t * (v - y)).max(0.0))
}

/// Линейный BT.709 -> линейный BT.2020 (BT.2087)
fn to_bt2020([r, g, b]: [f32; 3]) -> [f32; 3] {
    [
        0.627_404 * r + 0.329_283 * g + 0.043_313 * b,
        0.069_097 * r + 0.919_540 * g + 0.011_362 * b,
        0.016_391 * r + 0.088_013 * g + 0.895_595 * b,
    ]
}

/// Линейный 0..1 -> sRGB 0..255 (кусочная кривая sRGB: ею же Windows переводит окна в HDR - так белое остаётся 255)
fn srgb8(v: f32) -> u8 {
    let v = v.clamp(0.0, 1.0);
    let e = if v <= 0.003_130_8 { 12.92 * v } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
    (e * 255.0 + 0.5) as u8
}

// PQ (SMPTE ST 2084): свет 0..1 (доля от 10000 нит) <-> сигнал 0..1
const M1: f64 = 2610.0 / 16384.0;
const M2: f64 = 2523.0 / 4096.0 * 128.0;
const C1: f64 = 3424.0 / 4096.0;
const C2: f64 = 2413.0 / 4096.0 * 32.0;
const C3: f64 = 2392.0 / 4096.0 * 32.0;

fn pq(y: f64) -> f64 {
    let p = y.max(0.0).powf(M1);
    ((C1 + C2 * p) / (1.0 + C3 * p)).powf(M2)
}

fn pq_inv(e: f64) -> f64 {
    let p = e.max(0.0).powf(1.0 / M2);
    ((p - C1).max(0.0) / (C2 - C3 * p)).powf(1.0 / M1)
}

/// Кривая BT.2390 (EETF): свет от 0 до top сжимается в 0..white. Тёмное и средние тона не меняются (до knee),
/// выше - сплайн в сигнале PQ, который приходит в white ровно на top
struct Curve {
    knee: f32, // нит; ниже - как есть. INFINITY - сжимать нечего
    lw: f64,   // PQ самого яркого (top)
    max_lum: f64,
    ks: f64,
}

impl Curve {
    fn new(top: f32, white: f32) -> Curve {
        if top <= white * 1.01 {
            return Curve { knee: f32::INFINITY, lw: 1.0, max_lum: 1.0, ks: 1.0 };
        }
        let lw = pq(top as f64 / 10000.0);
        let max_lum = pq(white as f64 / 10000.0) / lw;
        let ks = (1.5 * max_lum - 0.5).max(0.0);
        Curve { knee: (pq_inv(ks * lw) * 10000.0) as f32, lw, max_lum, ks }
    }

    fn apply(&self, nits: f32) -> f32 {
        if nits <= self.knee {
            return nits;
        }
        let e = (pq(nits as f64 / 10000.0) / self.lw).min(1.0);
        let t = (e - self.ks) / (1.0 - self.ks);
        let (t2, t3) = (t * t, t * t * t);
        let p = (2.0 * t3 - 3.0 * t2 + 1.0) * self.ks + (t3 - 2.0 * t2 + t) * (1.0 - self.ks) + (-2.0 * t3 + 3.0 * t2) * self.max_lum;
        (pq_inv(p * self.lw) * 10000.0) as f32
    }
}


// ================================================ // ПОТОКИ
// Кадр 4K - 8 млн пикселей со степенями в каждом: по всем ядрам это десятки мс, в одном потоке - около секунды
fn threads() -> usize {
    thread::available_parallelism().map_or(4, |n| n.get()).clamp(1, 32)
}

/// Строки 0..height по потокам: f(строки) -> итог каждого куска
fn par_ranges<R: Send>(height: usize, f: impl Fn(Range<usize>) -> R + Sync) -> Vec<R> {
    let per = height.div_ceil(threads()).max(1);
    thread::scope(|s| {
        let f = &f;
        let jobs: Vec<_> = (0..height).step_by(per).map(|y| s.spawn(move || f(y..(y + per).min(height)))).collect();
        jobs.into_iter().map(|j| j.join().expect("поток снимка упал")).collect()
    })
}

/// Выход по строкам (row значений в строке) по потокам: f(первая строка, кусок выхода) -> итог каждого куска
fn par_rows<T: Send, R: Send>(out: &mut [T], row: usize, height: usize, f: impl Fn(usize, &mut [T]) -> R + Sync) -> Vec<R> {
    let per = height.div_ceil(threads()).max(1);
    if out.is_empty() {
        return vec![];
    }
    thread::scope(|s| {
        let f = &f;
        let jobs: Vec<_> = out.chunks_mut(per * row).enumerate().map(|(i, part)| s.spawn(move || f(i * per, part))).collect();
        jobs.into_iter().map(|j| j.join().expect("поток снимка упал")).collect()
    })
}


#[cfg(test)]
mod tests {
    use super::*;

    /// f32 -> half (к ближайшему): так кадр делает видеокарта
    fn to_half(v: f32) -> u16 {
        let bits = v.to_bits();
        let sign = ((bits >> 16) & 0x8000) as u16;
        let a = v.abs();
        if a < 6.103_515_6e-5 {
            return sign | (a * 16_777_216.0).round() as u16; // субнормальные
        }
        let e = ((a.to_bits() >> 23) as i32) - 127 + 15;
        let m = a.to_bits() & 0x7f_ffff;
        let mut h = ((e as u32) << 10) | (m >> 13);
        let rest = m & 0x1fff;
        if rest > 0x1000 || (rest == 0x1000 && h & 1 == 1) {
            h += 1;
        }
        sign | h as u16
    }

    fn srgb_to_linear(k: u8) -> f32 {
        let v = k as f32 / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    }

    /// Кадр из пикселей в нитах (BT.709)
    fn frame(px: &[[f32; 3]], width: u32, white: f32, peak: f32) -> HdrFrame {
        let height = px.len() as u32 / width;
        let px = px.iter().flat_map(|c| [to_half(c[0] / SCRGB_NITS), to_half(c[1] / SCRGB_NITS), to_half(c[2] / SCRGB_NITS), to_half(1.0)]).collect();
        HdrFrame { width, height, px, white, peak }
    }

    #[test]
    fn halves_decode() {
        assert_eq!(half(0x3c00), 1.0);
        assert_eq!(half(0xc000), -2.0);
        assert_eq!(half(0x7bff), 65504.0);
        assert_eq!(half(0x0001), 1.0 / 16_777_216.0);
        assert_eq!(half(0x7e00), 0.0); // NaN
        for v in [0.0f32, 0.5, 1.0, 2.5, 12.5, -0.25, 0.000_976_562_5] {
            assert_eq!(half(to_half(v)), v);
        }
    }

    #[test]
    fn rows_with_padding() {
        // 1x2, строка 12 байт: 8 байт пикселя + 4 выравнивания
        let src = [0x00, 0x3c, 0, 0, 0, 0, 0, 0, 9, 9, 9, 9, 0, 0, 0x00, 0x3c, 0, 0, 0, 0, 9, 9, 9, 9];
        assert_eq!(half_rows(&src, 1, 2, 12), [0x3c00, 0, 0, 0, 0, 0x3c00, 0, 0]);
    }

    // Окна на HDR-экране (SDR) Windows переводит кривой sRGB и умножает на белый SDR. Без бликов снимок должен
    // вернуть ровно те же 8-битные цвета - при любом белом
    #[test]
    fn sdr_content_round_trips() {
        for white in [80.0, 203.0, 240.0, 480.0] {
            let px: Vec<[f32; 3]> = (0..=255u8).map(|k| [srgb_to_linear(k) * white, srgb_to_linear(255 - k) * white, srgb_to_linear(k / 2) * white]).collect();
            let (f, tone) = frame(&px, 256, white, 1000.0).to_sdr();
            assert!(!tone.squeezed, "белый {white}: сжимать нечего");
            for k in 0..=255u8 {
                assert_eq!(&f.rgba[k as usize * 4..k as usize * 4 + 4], &[k, 255 - k, k / 2, 255], "белый {white}, k {k}");
            }
        }
    }

    #[test]
    fn highlights_squeezed_not_clipped() {
        // ступени от 0 до 1000 нит, белый 200, монитор 1000: блики различимы, яркое - белое, тени не тронуты
        let px: Vec<[f32; 3]> = (0..=1000).map(|n| [n as f32; 3]).collect();
        let (f, tone) = frame(&px, 1001, 200.0, 1000.0).to_sdr();
        assert!(tone.squeezed);
        let v: Vec<u8> = f.rgba.chunks_exact(4).map(|p| p[0]).collect();
        assert!(v.windows(2).all(|w| w[0] <= w[1]), "не убывает");
        assert_eq!(v[1000], 255);
        assert!(v[400] < 255 && v[600] < v[1000], "блики не обрезаны: 400 нит {}, 600 нит {}", v[400], v[600]);
        assert_eq!(v[50], srgb8(50.0 / 200.0), "тени как есть");
        // оттенок не съезжает: каналы сжимаются одинаково
        let (f, _) = frame(&[[800.0, 400.0, 100.0], [1000.0; 3]], 2, 200.0, 1000.0).to_sdr();
        let lin = |k: u8| srgb_to_linear(k);
        let (r, g, b) = (lin(f.rgba[0]), lin(f.rgba[1]), lin(f.rgba[2]));
        assert!((r / g - 2.0).abs() < 0.03 && (r / b - 8.0).abs() < 0.4, "{r} {g} {b}");
    }

    #[test]
    fn rare_sparks_dont_darken_frame() {
        // две искры на 20000 пикселей (и в тех, что считаются): меньше 0.1 % - кадр сжимается под остальное, искры белые
        let mut px = vec![[400.0f32; 3]; 20000];
        px[16] = [5000.0; 3];
        px[200 * 30 + 2] = [5000.0; 3];
        let (f, tone) = frame(&px, 200, 200.0, 0.0).to_sdr();
        assert!(tone.squeezed && tone.top < 410.0, "top {}", tone.top);
        assert_eq!(f.rgba[16 * 4], 255);
        assert!(f.rgba[0] >= 253, "400 нит - самое яркое после искр: белое, а не {}", f.rgba[0]);
    }

    #[test]
    fn wide_gamut_stays_in_range() {
        let c = into_gamut([-0.2, 1.0, 0.1]);
        assert!(c.iter().all(|&v| v >= 0.0) && c[1] > c[2]);
        assert_eq!(into_gamut([-1.0, -1.0, 0.1]), [0.0; 3]);
        let (f, _) = frame(&[[-20.0, 150.0, 10.0]], 1, 200.0, 0.0).to_sdr();
        assert!(f.rgba[1] > f.rgba[0] && f.rgba[1] > 200);
    }

    #[test]
    fn pq_points() {
        assert!(pq(0.0) < 1e-6);
        assert!((pq(1.0) - 1.0).abs() < 1e-9);
        assert!((pq(0.01) - 0.508).abs() < 0.001); // 100 нит
        for y in [0.0001, 0.01, 0.0203, 0.1, 0.5, 1.0] {
            assert!((pq_inv(pq(y)) - y).abs() < y * 1e-6);
        }
    }

    #[test]
    fn hdr_png_has_pq_tags() {
        let dir = std::env::temp_dir().join(format!("streamdeck-hdr-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("t.png");
        write_png(&path, &frame(&[[100.0, 0.0, 0.0], [0.0, 0.0, 10000.0], [0.0; 3]], 3, 200.0, 1000.0)).unwrap();
        let bytes = fs::read(&path).unwrap();
        let tag = |name: &[u8]| bytes.windows(4).position(|w| w == name);
        let (cicp, idat) = (tag(b"cICP").unwrap(), tag(b"IDAT").unwrap());
        assert!(cicp < idat && tag(b"cLLI").unwrap() < idat && tag(b"sRGB").is_none());
        assert_eq!(&bytes[cicp + 4..cicp + 8], &[9, 16, 0, 1]);
        let mut r = png::Decoder::new(std::io::BufReader::new(fs::File::open(&path).unwrap())).read_info().unwrap();
        assert_eq!(r.info().bit_depth, png::BitDepth::Sixteen);
        let mut buf = vec![0; r.output_buffer_size().unwrap()];
        r.next_frame(&mut buf).unwrap();
        let v = |i: usize| u16::from_be_bytes([buf[i * 2], buf[i * 2 + 1]]);
        // 100 нит красного BT.709 в BT.2020: красный 62.7 нит, зелёный 6.9, синий 1.6; синий 10000 нит BT.709 - 8956 нит синего BT.2020
        assert!((v(0) as f64 / 65535.0 - pq(0.006274)).abs() < 0.0005, "красный {}", v(0));
        assert!((v(1) as f64 / 65535.0 - pq(0.000691)).abs() < 0.0005, "зелёный {}", v(1));
        assert!((v(5) as f64 / 65535.0 - pq(0.8956)).abs() < 0.0005, "синий {}", v(5));
        assert_eq!((v(6), v(7), v(8)), (0, 0, 0));
        let _ = fs::remove_dir_all(&dir);
    }
}
