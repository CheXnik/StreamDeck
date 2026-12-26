// ================================================ // СКРИНШОТ: macOS
// ScreenCaptureKit (macOS 14+): SCScreenshotManager снимает дисплей целиком в настоящем разрешении (на Retina -
// в пикселях, а не в точках), без курсора. Нужно разрешение «Запись экрана»: macOS привязывает его к подписи
// программы, как «Универсальный доступ» (тот же сертификат StreamDeck Local Signing).
// Список дисплеев и курсор - из CoreGraphics (с любого потока), названия - из AppKit (только с главного потока).
// HDR (EDR) macOS при таком снимке сама переводит в SDR, поэтому здесь всегда обычный кадр: «… HDR.png» пока только на Windows.
use super::{Frame, Monitor, Shot};
use block2::RcBlock;
use objc2::{AnyThread, MainThreadMarker};
use objc2_app_kit::NSScreen;
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    kCGColorSpaceSRGB, CGBitmapContextCreate, CGColorSpace, CGContext, CGDirectDisplayID, CGDisplayBounds, CGDisplayCopyDisplayMode,
    CGDisplayIsMain, CGDisplayMode, CGDisplayModelNumber, CGDisplaySerialNumber, CGDisplayUnitNumber, CGDisplayVendorNumber, CGError,
    CGEvent, CGGetActiveDisplayList, CGGetDisplaysWithPoint, CGImage, CGImageAlphaInfo, CGImageByteOrderInfo,
    CGPreflightScreenCaptureAccess, CGRequestScreenCaptureAccess,
};
use objc2_foundation::{NSArray, NSError, NSNumber, NSString};
use objc2_screen_capture_kit::{
    SCCaptureResolutionType, SCContentFilter, SCScreenshotManager, SCShareableContent, SCStreamConfiguration,
};
use std::collections::HashMap;
use std::sync::mpsc;
use std::time::Duration;

const WAIT: Duration = Duration::from_secs(5);
const NO_PERMISSION: &str = "нет разрешения на запись экрана. Системные настройки → Конфиденциальность и безопасность → \
    Запись экрана и системного аудио: включи StreamDeck (при запуске из терминала - сам терминал) и перезапусти программу";
const USER_DECLINED: isize = -3801; // SCStreamErrorUserDeclined

pub fn monitors(names: bool) -> Result<Vec<Monitor>, String> {
    let screens = if names { screen_info() } else { HashMap::new() };
    Ok(ids()
        .into_iter()
        .map(|(d, id)| {
            let b = CGDisplayBounds(d); // в точках: нужно только для нумерации
            let mode = CGDisplayCopyDisplayMode(d);
            let (w, h) = match mode.as_deref() {
                Some(m) => (CGDisplayMode::pixel_width(Some(m)), CGDisplayMode::pixel_height(Some(m))),
                None => (b.size.width as usize, b.size.height as usize),
            };
            let (name, hdr) = screens.get(&d).cloned().unwrap_or_default();
            Monitor {
                id,
                n: 0,
                name,
                x: b.origin.x as i32,
                y: b.origin.y as i32,
                width: w as u32,
                height: h as u32,
                primary: CGDisplayIsMain(d),
                hdr,
            }
        })
        .collect())
}

/// id монитора, на котором сейчас курсор
pub fn cursor_monitor() -> Option<String> {
    let at = CGEvent::location(CGEvent::new(None).as_deref());
    let (mut d, mut n) = (0u32, 0u32);
    if unsafe { CGGetDisplaysWithPoint(at, 1, &mut d, &mut n) } != CGError::Success || n == 0 {
        return None;
    }
    ids().into_iter().find(|(x, _)| *x == d).map(|(_, id)| id)
}

pub fn capture(m: &Monitor) -> Result<Shot, String> {
    if !CGPreflightScreenCaptureAccess() {
        CGRequestScreenCaptureAccess(); // системный запрос: macOS покажет его сама, один раз
        return Err(NO_PERMISSION.into());
    }
    let id = ids().into_iter().find(|(_, id)| *id == m.id).map(|(d, _)| d).ok_or("монитор отключился")?;
    let (w, h) = (m.width as usize, m.height as usize);
    // Всё асинхронно: сначала список того, что можно снимать, потом сам снимок. Объекты ScreenCaptureKit
    // остаются в его потоке, сюда приходит только готовый кадр
    let (tx, rx) = mpsc::channel::<Result<Frame, String>>();
    let found = RcBlock::new(move |content: *mut SCShareableContent, error: *mut NSError| {
        let tx = tx.clone();
        let Some(content) = (unsafe { content.as_ref() }) else {
            let _ = tx.send(Err(ns_error(error)));
            return;
        };
        let Some(display) = unsafe { content.displays() }.iter().find(|d| unsafe { d.displayID() } == id) else {
            let _ = tx.send(Err("ScreenCaptureKit не видит этот монитор".into()));
            return;
        };
        let filter = unsafe { SCContentFilter::initWithDisplay_excludingWindows(SCContentFilter::alloc(), &display, &NSArray::new()) };
        let config = unsafe { SCStreamConfiguration::new() };
        unsafe {
            config.setWidth(w);
            config.setHeight(h);
            config.setShowsCursor(false);
            config.setCaptureResolution(SCCaptureResolutionType::Best);
        }
        let done = RcBlock::new(move |image: *mut CGImage, error: *mut NSError| {
            let _ = tx.send(match unsafe { image.as_ref() } {
                Some(img) => to_frame(img),
                None => Err(ns_error(error)),
            });
        });
        unsafe { SCScreenshotManager::captureImageWithFilter_configuration_completionHandler(&filter, &config, Some(&*done)) };
    });
    unsafe { SCShareableContent::getShareableContentWithCompletionHandler(&found) };
    rx.recv_timeout(WAIT).map_err(|_| "macOS не отдала снимок за 5 секунд".to_string())?.map(Shot::Sdr)
}

/// Дисплеи и их постоянные id. Номер дисплея (CGDirectDisplayID) меняется при переподключении, поэтому id -
/// производитель, модель и серийный номер; у двух одинаковых мониторов без серийного - ещё и номер в системе
fn ids() -> Vec<(CGDirectDisplayID, String)> {
    let mut list = [0u32; 16];
    let mut n = 0u32;
    if unsafe { CGGetActiveDisplayList(list.len() as u32, list.as_mut_ptr(), &mut n) } != CGError::Success {
        return vec![];
    }
    let list = &list[..n as usize];
    let base: Vec<String> = list
        .iter()
        .map(|&d| format!("{:x}-{:x}-{:x}", CGDisplayVendorNumber(d), CGDisplayModelNumber(d), CGDisplaySerialNumber(d)))
        .collect();
    list.iter()
        .zip(&base)
        .map(|(&d, b)| (d, if base.iter().filter(|x| *x == b).count() > 1 { format!("{b}-{}", CGDisplayUnitNumber(d)) } else { b.clone() }))
        .collect()
}

/// Названия мониторов и есть ли HDR (EDR) - из NSScreen. AppKit отвечает только на главном потоке; на другом - пусто
fn screen_info() -> HashMap<CGDirectDisplayID, (String, bool)> {
    let mut map = HashMap::new();
    let Some(mtm) = MainThreadMarker::new() else { return map };
    let key = NSString::from_str("NSScreenNumber");
    for s in NSScreen::screens(mtm).iter() {
        let desc = s.deviceDescription();
        let Some(num) = desc.objectForKey(&key) else { continue };
        let Some(num) = num.downcast_ref::<NSNumber>() else { continue };
        let hdr = s.maximumPotentialExtendedDynamicRangeColorComponentValue() > 1.0;
        map.insert(num.unsignedIntValue(), (s.localizedName().to_string(), hdr));
    }
    map
}

/// CGImage -> RGBA в sRGB: CoreGraphics сам переводит цвета из пространства дисплея (Display P3 и т.п.)
fn to_frame(img: &CGImage) -> Result<Frame, String> {
    let (w, h) = (CGImage::width(Some(img)), CGImage::height(Some(img)));
    let mut rgba = vec![0u8; w * h * 4];
    let space = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB })).ok_or("нет цветового пространства sRGB")?;
    let info = CGImageAlphaInfo::PremultipliedLast.0 | CGImageByteOrderInfo::Order32Big.0; // байты R, G, B, A
    let ctx = unsafe { CGBitmapContextCreate(rgba.as_mut_ptr().cast(), w, h, 8, w * 4, Some(&space), info) }
        .ok_or("не создать картинку в памяти")?;
    CGContext::draw_image(Some(&ctx), CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(w as f64, h as f64)), Some(img));
    drop(ctx); // контекст пишет прямо в rgba - отпустить до того, как отдать буфер
    Ok(Frame { width: w as u32, height: h as u32, rgba })
}

fn ns_error(error: *mut NSError) -> String {
    match unsafe { error.as_ref() } {
        Some(e) if e.code() == USER_DECLINED => NO_PERMISSION.into(),
        Some(e) => format!("macOS: {}", e.localizedDescription()),
        None => "macOS не отдала снимок".into(),
    }
}
