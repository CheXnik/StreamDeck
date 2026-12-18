// ================================================ // МАЛЕНЬКИЕ ЗНАЧКИ
// Значки пунктов списков из кода плагинов (PLUGINS.md, «Lists for fields»): окно показывает их по 20 px, а у программ
// они бывают 512×512 по 100+ КБ (значки расширений Raycast). Перед отправкой окну PNG уменьшается до ICON_PX.
// Раньше это делал список расширений Raycast в raycast.rs (до 0.17.0, когда Raycast стал плагином)
use std::io::Cursor;

/// Сторона значка пункта списка, px: в списке он 20 px, на Retina - 40
pub const ICON_PX: u32 = 64;

/// Уменьшить PNG, чтобы большая сторона была не больше size (меньше - как есть). Результат - PNG RGBA.
/// Усреднение по площади с яркостью, умноженной на прозрачность: иначе края на прозрачном фоне темнеют
fn thumb(bytes: &[u8], size: u32) -> Option<Vec<u8>> {
    let mut dec = png::Decoder::new(Cursor::new(bytes));
    dec.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = dec.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let (w, h) = (info.width as usize, info.height as usize);
    let ch = match info.color_type {
        png::ColorType::Grayscale => 1,
        png::ColorType::GrayscaleAlpha => 2,
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        png::ColorType::Indexed => return None, // normalize_to_color8 раскрывает палитру - сюда не попадём
    };
    if w == 0 || h == 0 {
        return None;
    }
    let rgba = |x: usize, y: usize| -> [f32; 4] {
        let p = &buf[y * info.line_size + x * ch..][..ch];
        match ch {
            1 => [p[0] as f32, p[0] as f32, p[0] as f32, 255.0],
            2 => [p[0] as f32, p[0] as f32, p[0] as f32, p[1] as f32],
            3 => [p[0] as f32, p[1] as f32, p[2] as f32, 255.0],
            _ => [p[0] as f32, p[1] as f32, p[2] as f32, p[3] as f32],
        }
    };
    let scale = (size as f64 / w.max(h) as f64).min(1.0);
    let tw = ((w as f64 * scale).round() as usize).max(1);
    let th = ((h as f64 * scale).round() as usize).max(1);
    let mut out = Vec::with_capacity(tw * th * 4);
    for ty in 0..th {
        let (y0, y1) = (ty * h / th, ((ty + 1) * h / th).max(ty * h / th + 1));
        for tx in 0..tw {
            let (x0, x1) = (tx * w / tw, ((tx + 1) * w / tw).max(tx * w / tw + 1));
            let mut s = [0f32; 4];
            for y in y0..y1 {
                for x in x0..x1 {
                    let [r, g, b, a] = rgba(x, y);
                    s[0] += r * a;
                    s[1] += g * a;
                    s[2] += b * a;
                    s[3] += a;
                }
            }
            let n = ((y1 - y0) * (x1 - x0)) as f32;
            let px = if s[3] > 0.0 { [s[0] / s[3], s[1] / s[3], s[2] / s[3], s[3] / n] } else { [0.0; 4] };
            out.extend(px.map(|v| v.round().clamp(0.0, 255.0) as u8));
        }
    }
    let mut png_out = Vec::new();
    let mut enc = png::Encoder::new(&mut png_out, tw as u32, th as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut wr = enc.write_header().ok()?;
    wr.write_image_data(&out).ok()?;
    wr.finish().ok()?;
    Some(png_out)
}

/// data:-картинка пункта списка: PNG больше ICON_PX - уменьшенная (уже маленькая, SVG и JPEG - как есть)
pub fn small(url: String) -> String {
    let Some(b64) = url.strip_prefix("data:image/png;base64,") else { return url };
    let Some(bytes) = unbase64(b64) else { return url };
    match thumb(&bytes, ICON_PX) {
        Some(png) if png.len() < bytes.len() => format!("data:image/png;base64,{}", crate::plugins::base64(&png)),
        _ => url,
    }
}

/// Обратно из base64 (data:-картинки от плагина); испорченная - None
fn unbase64(s: &str) -> Option<Vec<u8>> {
    let val = |c: u8| -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        } as u32)
    };
    let s = s.trim_end_matches('=').as_bytes();
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    for c in s.chunks(4) {
        if c.len() == 1 {
            return None;
        }
        let mut n = 0u32;
        for (i, &b) in c.iter().enumerate() {
            n |= val(b)? << (18 - 6 * i);
        }
        out.push((n >> 16) as u8);
        if c.len() > 2 {
            out.push((n >> 8) as u8);
        }
        if c.len() > 3 {
            out.push(n as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shrinks_icon() {
        // 4×2 RGB: левая половина красная, правая синяя -> 2×1 (сторона 2)
        let mut src = Vec::new();
        let mut enc = png::Encoder::new(&mut src, 4, 2);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        let mut w = enc.write_header().unwrap();
        let row = [255, 0, 0, 255, 0, 0, 0, 0, 255, 0, 0, 255];
        w.write_image_data(&[row, row].concat()).unwrap();
        w.finish().unwrap();
        let out = thumb(&src, 2).unwrap();
        let mut r = png::Decoder::new(Cursor::new(out)).read_info().unwrap();
        let mut buf = vec![0; r.output_buffer_size().unwrap()];
        let info = r.next_frame(&mut buf).unwrap();
        assert_eq!((info.width, info.height, info.color_type), (2, 1, png::ColorType::Rgba));
        assert_eq!(buf, [255, 0, 0, 255, 0, 0, 255, 255]);
        // маленький не увеличивается; не PNG - нет значка
        let same = thumb(&src, 64).unwrap();
        let r = png::Decoder::new(Cursor::new(same)).read_info().unwrap();
        assert_eq!((r.info().width, r.info().height), (4, 2));
        assert_eq!(thumb(b"not a png", 64), None);
    }

    #[test]
    fn small_icons() {
        let mut src = Vec::new();
        let mut enc = png::Encoder::new(&mut src, 128, 128);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut w = enc.write_header().unwrap();
        w.write_image_data(&vec![200; 128 * 128 * 4]).unwrap();
        w.finish().unwrap();
        let url = format!("data:image/png;base64,{}", crate::plugins::base64(&src));
        assert_eq!(unbase64(&crate::plugins::base64(&src)).unwrap(), src);
        let out = small(url.clone());
        let png = unbase64(out.strip_prefix("data:image/png;base64,").unwrap()).unwrap();
        let r = png::Decoder::new(Cursor::new(png)).read_info().unwrap();
        assert_eq!((r.info().width, r.info().height), (64, 64));
        // не PNG и испорченный - как есть
        assert_eq!(small("data:image/svg+xml;base64,PHN2Zy8+".into()), "data:image/svg+xml;base64,PHN2Zy8+");
        assert_eq!(small("data:image/png;base64,!!".into()), "data:image/png;base64,!!");
    }
}
