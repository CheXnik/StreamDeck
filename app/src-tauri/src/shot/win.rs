// ================================================ // СКРИНШОТ: WINDOWS
// DXGI Desktop Duplication: кадр берётся прямо у видеокарты - весь монитор, без рамки и без моргания экрана,
// быстро (десятки мс). Обычный GDI-снимок не годится: при включённом HDR он выходит блёклым.
// Монитор с HDR снимается 16-битным кадром (scRGB), как его собрала Windows: попросить у неё 8 бит - она сама
// отрежет всё, что ярче, и снимок выйдет пересвеченным. Обычный PNG из него делает shot/hdr.rs.
// Названия мониторов, их постоянные id и белый SDR - из DisplayConfig, как в «Параметрах → Дисплей».
use super::hdr::{half_rows, SCRGB_NITS};
use super::{bgra_to_rgba, rotate, rotate_px, Frame, HdrFrame, Monitor, Shot};
use crate::diag;
use std::collections::{BTreeMap, HashMap};
use std::mem::size_of;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use windows::core::Interface;
use windows::Win32::Devices::Display::{
    DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes, QueryDisplayConfig, DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL,
    DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME, DISPLAYCONFIG_DEVICE_INFO_HEADER,
    DISPLAYCONFIG_DEVICE_INFO_TYPE, DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO, DISPLAYCONFIG_SDR_WHITE_LEVEL, DISPLAYCONFIG_SOURCE_DEVICE_NAME,
    DISPLAYCONFIG_TARGET_DEVICE_NAME, QDC_ONLY_ACTIVE_PATHS,
};
use windows::Win32::Foundation::{E_ACCESSDENIED, ERROR_SUCCESS, HMODULE, LUID, POINT};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11Texture2D, D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ,
    D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020, DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_R16G16B16A16_FLOAT,
    DXGI_MODE_ROTATION_ROTATE180, DXGI_MODE_ROTATION_ROTATE270, DXGI_MODE_ROTATION_ROTATE90, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIAdapter1, IDXGIDevice, IDXGIFactory1, IDXGIOutput, IDXGIOutput1, IDXGIOutput5, IDXGIOutput6, IDXGIOutputDuplication, IDXGIResource,
    DXGI_ERROR_ACCESS_LOST, DXGI_ERROR_NOT_CURRENTLY_AVAILABLE, DXGI_ERROR_SESSION_DISCONNECTED, DXGI_ERROR_UNSUPPORTED,
    DXGI_ERROR_WAIT_TIMEOUT, DXGI_OUTDUPL_FRAME_INFO, DXGI_OUTPUT_DESC,
};
use windows::Win32::Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTONEAREST};
use windows::Win32::UI::HiDpi::{SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

/// Белый SDR, если Windows его не сказала: опорный белый BT.2408
const DEFAULT_WHITE: f32 = 203.0;

/// На время работы со снимком поток «знает масштаб каждого монитора» (Per-Monitor V2): без этого DuplicateOutput1
/// отказывает (DXGI_ERROR_UNSUPPORTED), а координаты и размеры приходят пересчитанными под 100 %.
/// Программе Tauri это и так ставит целиком; здесь - чтобы не зависеть от этого (и для тестов)
pub struct DpiAware(DPI_AWARENESS_CONTEXT);

impl DpiAware {
    pub fn new() -> Self {
        DpiAware(unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) })
    }
}

impl Drop for DpiAware {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe { SetThreadDpiAwarenessContext(self.0) };
        }
    }
}

/// Выход видеокарты, к которому подключён монитор рабочего стола
struct Output {
    adapter: IDXGIAdapter1,
    output: IDXGIOutput,
    desc: DXGI_OUTPUT_DESC,
    hdr: bool,
    peak: f32, // сколько монитор может показать, нит (EDID); 0 - не сказал
}

/// Монитор по данным DisplayConfig
#[derive(Clone, Default)]
struct Display {
    name: String,
    path: String, // путь устройства - постоянный id монитора на этом разъёме
    white: f32,   // белый SDR при включённом HDR, нит; 0 - не узнали
}

pub fn monitors(_names: bool) -> Result<Vec<Monitor>, String> {
    let _dpi = DpiAware::new();
    let names = display_names();
    Ok(outputs()?.iter().map(|o| monitor(o, &names)).collect())
}

/// id монитора, на котором сейчас курсор
pub fn cursor_monitor() -> Option<String> {
    let _dpi = DpiAware::new();
    let mut pt = POINT::default();
    unsafe { GetCursorPos(&mut pt) }.ok()?;
    let at = unsafe { MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST) };
    let names = display_names();
    outputs().ok()?.iter().find(|o| o.desc.Monitor == at).map(|o| monitor(o, &names).id)
}

pub fn capture(m: &Monitor) -> Result<Shot, String> {
    capture_on(m, None)
}

/// То же на готовом устройстве видеокарты: завести своё - самая долгая часть снимка. Монитор подключён к другой видеокарте -
/// всё равно своё
pub fn capture_on(m: &Monitor, ready: Option<&ID3D11Device>) -> Result<Shot, String> {
    let _dpi = DpiAware::new();
    let names = display_names();
    let o = outputs()?.into_iter().find(|o| monitor(o, &names).id == m.id).ok_or("монитор отключился")?;
    let mut white = names.get(&wide(&o.desc.DeviceName)).map_or(0.0, |d| d.white);
    if white <= 0.0 {
        if o.hdr {
            diag::warn("shot", format!("{}: Windows did not tell the SDR white level, assuming {DEFAULT_WHITE} nits", m.title()));
        }
        white = DEFAULT_WHITE;
    }
    let d3d = match ready.filter(|d| is_of(d, &o.adapter)) {
        Some(d) => d.clone(),
        None => device(&o.adapter)?,
    };
    let turn = turn(&wide(&o.desc.DeviceName));
    let _mine = turn.lock().unwrap_or_else(PoisonError::into_inner);
    // Дубликат экрана теряется, когда меняется режим экрана (игра ушла на весь экран, окно UAC) - тогда ещё раз
    let mut last = String::new();
    for _ in 0..3 {
        match grab(&d3d, &o, white) {
            Ok(f) => return Ok(f),
            Err(Grab::Again(e)) => last = e,
            Err(Grab::Fail(e)) => return Err(e),
        }
    }
    Err(last)
}

/// Очередь к монитору. Windows даёт программе один дубликат экрана на монитор, а второму отказывает (E_INVALIDARG): снимок
/// монитора, пока открывается область, не удался бы - пусть подождёт (это миллисекунды)
fn turn(gdi: &str) -> Arc<Mutex<()>> {
    static ALL: Mutex<BTreeMap<String, Arc<Mutex<()>>>> = Mutex::new(BTreeMap::new());
    ALL.lock().unwrap_or_else(PoisonError::into_inner).entry(gdi.to_string()).or_default().clone()
}

fn device(adapter: &IDXGIAdapter1) -> Result<ID3D11Device, String> {
    let mut d3d = None;
    unsafe {
        D3D11CreateDevice(
            adapter,
            D3D_DRIVER_TYPE_UNKNOWN, // видеокарта задана сама (adapter)
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut d3d),
            None,
            None,
        )
    }
    .map_err(|e| format!("видеокарта не отвечает: {e}"))?;
    d3d.ok_or_else(|| "видеокарта не отвечает".into())
}

/// Устройство заведено на этой видеокарте
fn is_of(d3d: &ID3D11Device, adapter: &IDXGIAdapter1) -> bool {
    let its = || unsafe { d3d.cast::<IDXGIDevice>()?.GetAdapter()?.GetDesc() };
    matches!((its(), unsafe { adapter.GetDesc1() }), (Ok(a), Ok(b)) if a.AdapterLuid == b.AdapterLuid)
}

fn outputs() -> Result<Vec<Output>, String> {
    let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }.map_err(|e| format!("DXGI недоступен: {e}"))?;
    let mut list = vec![];
    for a in 0.. {
        let Ok(adapter) = (unsafe { factory.EnumAdapters1(a) }) else { break };
        for i in 0.. {
            let Ok(output) = (unsafe { adapter.EnumOutputs(i) }) else { break };
            let Ok(desc) = (unsafe { output.GetDesc() }) else { continue };
            if !desc.AttachedToDesktop.as_bool() {
                continue;
            }
            let desc1 = output.cast::<IDXGIOutput6>().ok().and_then(|o| unsafe { o.GetDesc1() }.ok());
            let hdr = desc1.as_ref().is_some_and(|d| d.ColorSpace == DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020);
            let peak = desc1.as_ref().map_or(0.0, |d| d.MaxLuminance);
            list.push(Output { adapter: adapter.clone(), output, desc, hdr, peak });
        }
    }
    Ok(list)
}

fn monitor(o: &Output, names: &HashMap<String, Display>) -> Monitor {
    let gdi = wide(&o.desc.DeviceName); // \\.\DISPLAY1 - может смениться после перезагрузки
    let r = o.desc.DesktopCoordinates;
    let Display { name, path, .. } = names.get(&gdi).cloned().unwrap_or_default();
    Monitor {
        id: if path.is_empty() { gdi } else { path },
        n: 0,
        name,
        x: r.left,
        y: r.top,
        width: (r.right - r.left) as u32,
        height: (r.bottom - r.top) as u32,
        primary: r.left == 0 && r.top == 0, // основной монитор всегда в начале координат
        hdr: o.hdr,
    }
}

/// Заголовок запроса к DisplayConfig: что узнать и о ком. T - структура ответа, её размер Windows сверяет
fn header<T>(kind: DISPLAYCONFIG_DEVICE_INFO_TYPE, adapter: LUID, id: u32) -> DISPLAYCONFIG_DEVICE_INFO_HEADER {
    DISPLAYCONFIG_DEVICE_INFO_HEADER { r#type: kind, size: size_of::<T>() as u32, adapterId: adapter, id }
}

/// GDI-имя выхода (\\.\DISPLAY1) -> название монитора, путь устройства и белый SDR
fn display_names() -> HashMap<String, Display> {
    let mut map = HashMap::new();
    let (mut np, mut nm) = (0u32, 0u32);
    unsafe {
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut np, &mut nm) != ERROR_SUCCESS {
            return map;
        }
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); np as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); nm as usize];
        if QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut np, paths.as_mut_ptr(), &mut nm, modes.as_mut_ptr(), None) != ERROR_SUCCESS {
            return map;
        }
        for p in &paths[..np as usize] {
            let (from, to) = (&p.sourceInfo, &p.targetInfo);
            let mut src = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
                header: header::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>(DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, from.adapterId, from.id),
                ..Default::default()
            };
            let mut tgt = DISPLAYCONFIG_TARGET_DEVICE_NAME {
                header: header::<DISPLAYCONFIG_TARGET_DEVICE_NAME>(DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME, to.adapterId, to.id),
                ..Default::default()
            };
            if DisplayConfigGetDeviceInfo(&mut src.header) != 0 || DisplayConfigGetDeviceInfo(&mut tgt.header) != 0 {
                continue;
            }
            // белый SDR: насколько ярко окна светят на HDR-экране («Яркость SDR-содержимого»); 1000 = 80 нит
            let mut white = DISPLAYCONFIG_SDR_WHITE_LEVEL {
                header: header::<DISPLAYCONFIG_SDR_WHITE_LEVEL>(DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL, to.adapterId, to.id),
                ..Default::default()
            };
            let white = if DisplayConfigGetDeviceInfo(&mut white.header) == 0 { white.SDRWhiteLevel as f32 / 1000.0 * SCRGB_NITS } else { 0.0 };
            let d = Display { name: wide(&tgt.monitorFriendlyDeviceName), path: wide(&tgt.monitorDevicePath), white };
            map.insert(wide(&src.viewGdiDeviceName), d);
        }
    }
    map
}

fn wide(s: &[u16]) -> String {
    String::from_utf16_lossy(&s[..s.iter().position(|&c| c == 0).unwrap_or(s.len())])
}

enum Grab {
    Again(String), // попробовать ещё раз
    Fail(String),
}

fn fail(what: &'static str) -> impl Fn(windows::core::Error) -> Grab {
    move |e| Grab::Fail(format!("{what}: {e}"))
}

fn grab(d3d: &ID3D11Device, o: &Output, white: f32) -> Result<Shot, Grab> {
    unsafe {
        // Output5 (Windows 10 1703+) - с выбором формата: монитор с HDR - 16 бит, как его собрала Windows (8 бит она
        // сделала бы сама, обрезав всё яркое). Отказал - старый DuplicateOutput (только 8 бит)
        let formats: &[DXGI_FORMAT] =
            if o.hdr { &[DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_FORMAT_B8G8R8A8_UNORM] } else { &[DXGI_FORMAT_B8G8R8A8_UNORM] };
        let new = o.output.cast::<IDXGIOutput5>().ok().map(|o5| o5.DuplicateOutput1(d3d, 0, formats));
        let dup = match new {
            Some(Ok(d)) => d,
            _ => o.output.cast::<IDXGIOutput1>().map_err(fail("снимок экрана не поддерживается"))?.DuplicateOutput(d3d).map_err(dxgi_error)?,
        };

        let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut res: Option<IDXGIResource> = None;
        let skipped = wait_picture(FRAME_WAIT, |ms| match dup.AcquireNextFrame(ms, &mut info, &mut res) {
            Ok(()) if info.LastPresentTime != 0 => Ok(Some(true)),
            Ok(()) => {
                res = None;
                let _ = dup.ReleaseFrame();
                Ok(Some(false))
            }
            Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => Ok(None),
            Err(e) => Err(dxgi_error(e)),
        })?;
        if skipped > 1 {
            diag::debug("shot", format!("{}: {skipped} frames without a picture skipped", wide(&o.desc.DeviceName)));
        }
        let tex: ID3D11Texture2D = res.ok_or(Grab::Again("экран не отдал кадр".into()))?.cast().map_err(fail("кадр"))?;
        // Повёрнутый в настройках монитор отдаёт кадр в положении матрицы: возвращаем его как на экране.
        // Rotation - насколько повёрнуто изображение, поэтому крутим обратно (не проверено на повёрнутом мониторе)
        let back = match dup.GetDesc().Rotation {
            r if r == DXGI_MODE_ROTATION_ROTATE90 => 270,
            r if r == DXGI_MODE_ROTATION_ROTATE180 => 180,
            r if r == DXGI_MODE_ROTATION_ROTATE270 => 90,
            _ => 0,
        };
        read(d3d, &dup, &tex, |src, pitch, desc| {
            let (w, h) = (desc.Width, desc.Height);
            if desc.Format != DXGI_FORMAT_R16G16B16A16_FLOAT {
                return Shot::Sdr(rotate(Frame { width: w, height: h, rgba: bgra_to_rgba(src, w, h, pitch) }, back));
            }
            let (px, width, height) = rotate_px(half_rows(src, w, h, pitch), w, h, 4, back);
            if o.hdr {
                Shot::Hdr(HdrFrame { width, height, px, white, peak: o.peak })
            } else {
                // 16 бит бывает и без HDR: Windows так собирает экран, когда сама следит за цветом (ACM). Белый там - 1.0
                Shot::Sdr(HdrFrame { width, height, px, white: SCRGB_NITS, peak: 0.0 }.to_sdr().0)
            }
        })
    }
}

/// Кадр живёт в памяти видеокарты: скопировать туда, где его прочитает процессор, отпустить экран (dup) и отдать пиксели f -
/// (байты, шаг строки, размер и формат)
fn read<R>(d3d: &ID3D11Device, dup: &IDXGIOutputDuplication, tex: &ID3D11Texture2D, f: impl FnOnce(&[u8], usize, &D3D11_TEXTURE2D_DESC) -> R) -> Result<R, Grab> {
    unsafe {
        let ctx = d3d.GetImmediateContext().map_err(fail("видеокарта не отвечает"))?;
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        tex.GetDesc(&mut desc);
        let copy_desc = D3D11_TEXTURE2D_DESC {
            MipLevels: 1,
            ArraySize: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            MiscFlags: 0,
            ..desc
        };
        let mut copy: Option<ID3D11Texture2D> = None;
        d3d.CreateTexture2D(&copy_desc, None, Some(&mut copy)).map_err(fail("нет памяти под кадр"))?;
        let copy = copy.ok_or(Grab::Fail("нет памяти под кадр".into()))?;
        ctx.CopyResource(&copy, tex);
        let _ = dup.ReleaseFrame();

        let mut map = D3D11_MAPPED_SUBRESOURCE::default();
        ctx.Map(&copy, 0, D3D11_MAP_READ, 0, Some(&mut map)).map_err(fail("кадр не читается"))?;
        let pitch = map.RowPitch as usize;
        let r = f(std::slice::from_raw_parts(map.pData as *const u8, pitch * desc.Height as usize), pitch, &desc);
        ctx.Unmap(&copy, 0);
        Ok(r)
    }
}

const FRAME_WAIT: Duration = Duration::from_millis(700);

/// Дождаться кадра с картинкой; ответ - сколько кадров без неё пропущено. next(мс) - следующий кадр: true - с картинкой,
/// false - без неё, None - за это время ничего не пришло.
/// Без картинки (LastPresentTime = 0) приходит самый первый кадр - чёрная пустышка, и каждый, где сдвинулась только мышь.
/// Их бывает сколько угодно: в игре мышь двигается чаще, чем рисуется экран. До 0.21.3 брали третий по счёту, какой есть, -
/// и снимок выходил чёрным, а при управлении цветом (ACM) ещё и «HDR»: пустышка там 16-битная
fn wait_picture(limit: Duration, mut next: impl FnMut(u32) -> Result<Option<bool>, Grab>) -> Result<u32, Grab> {
    let end = Instant::now() + limit;
    let mut skipped = 0;
    loop {
        let left = end.saturating_duration_since(Instant::now()).as_millis() as u32;
        if left == 0 {
            return Err(Grab::Again("экран не отдал картинку".into()));
        }
        match next(left)? {
            Some(true) => return Ok(skipped),
            Some(false) => skipped += 1,
            None => {}
        }
    }
}

fn dxgi_error(e: windows::core::Error) -> Grab {
    let c = e.code();
    if c == DXGI_ERROR_ACCESS_LOST || c == DXGI_ERROR_WAIT_TIMEOUT {
        Grab::Again(format!("экран менял режим, снимок не удался: {e}"))
    } else if c == E_ACCESSDENIED || c == DXGI_ERROR_SESSION_DISCONNECTED {
        Grab::Fail("экран сейчас недоступен: заблокирован, окно UAC или удалённый рабочий стол".into())
    } else if c == DXGI_ERROR_NOT_CURRENTLY_AVAILABLE {
        Grab::Fail("экран уже снимают слишком много программ".into())
    } else if c == DXGI_ERROR_UNSUPPORTED {
        Grab::Fail("этот монитор снимать не даёт (DXGI_ERROR_UNSUPPORTED)".into())
    } else {
        Grab::Fail(format!("снимок не удался: {e}"))
    }
}


#[cfg(test)]
mod tests {
    use super::super::{hdr, write_png};
    use super::*;
    use std::path::PathBuf;

    // Мышь двигается быстрее, чем рисуется экран: сколько бы пустых кадров ни пришло, берётся только кадр с картинкой
    #[test]
    fn takes_only_a_frame_with_a_picture() {
        let limit = Duration::from_millis(60);
        let mut frames = vec![Some(false), Some(false), None, Some(false), Some(false), Some(false), Some(true), Some(false)].into_iter();
        assert!(matches!(wait_picture(limit, |_| Ok(frames.next().unwrap())), Ok(5)));
        assert_eq!(frames.len(), 1, "после картинки больше не ждём");
        // картинки так и не было - попробовать ещё раз, а не отдать чёрное
        let r = wait_picture(limit, |_| {
            std::thread::sleep(Duration::from_millis(5));
            Ok(Some(false))
        });
        assert!(matches!(r, Err(Grab::Again(_))));
        assert!(matches!(wait_picture(limit, |_| Err(Grab::Fail("x".into()))), Err(Grab::Fail(_))));
    }

    // Много снимков подряд на этом компьютере: ни одного чёрного, а HDR - только у монитора с HDR. Картинки не пишет.
    // Вручную, пока идёт игра и двигается мышь: cargo test real_no_black -- --ignored --nocapture
    #[test]
    #[ignore]
    fn real_no_black() {
        for m in super::super::monitors().unwrap() {
            let (mut black, mut wrong, mut worst) = (0, 0, 0);
            for _ in 0..12 {
                let t = Instant::now();
                let shot = capture(&m).unwrap();
                worst = worst.max(t.elapsed().as_millis());
                wrong += (matches!(shot, Shot::Hdr(_)) != m.hdr) as u32;
                let f = match shot {
                    Shot::Sdr(f) => f,
                    Shot::Hdr(h) => h.to_sdr().0,
                };
                black += f.rgba.chunks_exact(4).step_by(97).all(|p| p[..3].iter().all(|c| *c <= 2)) as u32;
            }
            println!("{}: чёрных {black} из 12, не того вида {wrong}, самый долгий {worst} мс", m.title());
            assert_eq!((black, wrong), (0, 0));
        }
    }

    // Область и снимок монитора почти одновременно: на монитор программе положен один дубликат экрана. Картинки не пишет.
    // Вручную: cargo test real_two_at_once -- --ignored --nocapture
    #[test]
    #[ignore]
    fn real_two_at_once() {
        // устройство готово заранее: иначе потоки разошлись бы, пока каждый заводит своё
        let d3d = device(&outputs().unwrap()[0].adapter).unwrap();
        for m in super::super::monitors().unwrap() {
            for _ in 0..5 {
                let got = std::thread::scope(|s| [(); 3].map(|_| s.spawn(|| capture_on(&m, Some(&d3d)).map(|_| ()))).map(|j| j.join().unwrap()));
                assert_eq!(got, [Ok(()), Ok(()), Ok(())], "{}", m.title());
            }
        }
    }

    // Что Windows отдаёт прямо сейчас: режим монитора, формат и время кадров, сколько в них чёрного. Картинки не пишет.
    // Вручную, когда снимок странный (игра на весь экран): cargo test real_probe -- --ignored --nocapture; PROBE_SEC - сколько секунд
    #[test]
    #[ignore]
    fn real_probe() {
        let _dpi = DpiAware::new();
        let sec: u64 = std::env::var("PROBE_SEC").ok().and_then(|s| s.parse().ok()).unwrap_or(5);
        let end = std::time::Instant::now() + std::time::Duration::from_secs(sec);
        while std::time::Instant::now() < end {
            for (i, o) in outputs().unwrap().iter().enumerate() {
                let d1 = o.output.cast::<IDXGIOutput6>().ok().and_then(|x| unsafe { x.GetDesc1() }.ok());
                let space = d1.as_ref().map_or((-1, 0), |d| (d.ColorSpace.0, d.BitsPerColor));
                println!("монитор {i}: ColorSpace {} ({} бит), hdr={}", space.0, space.1, o.hdr);
                for (name, formats) in [("BGRA8", &[DXGI_FORMAT_B8G8R8A8_UNORM][..]), ("F16+BGRA8", &[DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_FORMAT_B8G8R8A8_UNORM][..]), ("старый", &[][..])] {
                    println!("  {name}: {}", probe(o, formats));
                }
            }
            println!("---");
            std::thread::sleep(std::time::Duration::from_millis(1500));
        }
    }

    fn probe(o: &Output, formats: &[DXGI_FORMAT]) -> String {
        let d3d = device(&o.adapter).unwrap();
        unsafe {
            let dup = if formats.is_empty() { o.output.cast::<IDXGIOutput1>().unwrap().DuplicateOutput(&d3d) } else { o.output.cast::<IDXGIOutput5>().unwrap().DuplicateOutput1(&d3d, 0, formats) };
            let dup = match dup {
                Ok(d) => d,
                Err(e) => return format!("не даёт: {e}"),
            };
            let mut out = format!("режим {} |", dup.GetDesc().ModeDesc.Format.0);
            for _ in 0..4 {
                let (mut info, mut res) = (DXGI_OUTDUPL_FRAME_INFO::default(), None::<IDXGIResource>);
                if let Err(e) = dup.AcquireNextFrame(120, &mut info, &mut res) {
                    out += if e.code() == DXGI_ERROR_WAIT_TIMEOUT { " нет нового;" } else { " ошибка;" };
                    continue;
                }
                let tex: ID3D11Texture2D = res.unwrap().cast().unwrap();
                let seen = read(&d3d, &dup, &tex, |src, pitch, desc| {
                    let bpp = if desc.Format == DXGI_FORMAT_R16G16B16A16_FLOAT { 8 } else { 4 };
                    let (mut black, mut all) = (0u32, 0u32);
                    for y in (0..desc.Height as usize).step_by(24) {
                        for px in src[y * pitch..][..desc.Width as usize * bpp].chunks_exact(bpp).step_by(24) {
                            all += 1;
                            // альфа не в счёт: последний канал
                            black += px[..bpp * 3 / 4].iter().all(|b| *b <= 2) as u32;
                        }
                    }
                    (desc.Format.0, black * 100 / all)
                });
                let Ok((format, black)) = seen else { panic!("кадр не прочитался") };
                out += &format!(" формат {format} present={} накоплено={} чёрного {black}%;", (info.LastPresentTime != 0) as u8, info.AccumulatedFrames);
            }
            out
        }
    }

    // Монитор с HDR (включить его в Windows): наш перевод в SDR против 8 бит, которые делает сама Windows (так снимала 0.19).
    // Вручную: cargo test real_hdr_vs_windows -- --ignored --nocapture; PNG - в SHOT_DIR (или во временную папку)
    #[test]
    #[ignore]
    fn real_hdr_vs_windows() {
        let _dpi = DpiAware::new();
        let dir = std::env::var("SHOT_DIR").map(PathBuf::from).unwrap_or_else(|_| std::env::temp_dir().join("streamdeck-real"));
        std::fs::create_dir_all(&dir).unwrap();
        let names = display_names();
        let list: Vec<Output> = outputs().unwrap().into_iter().filter(|o| o.hdr).collect();
        assert!(!list.is_empty(), "ни у одного монитора не включён HDR");
        for (i, o) in list.iter().enumerate() {
            let white = names.get(&wide(&o.desc.DeviceName)).map_or(0.0, |d| d.white);
            let d3d = device(&o.adapter).unwrap();
            let Ok(Shot::Hdr(h)) = grab(&d3d, o, white) else { panic!("монитор {i}: нет кадра HDR") };
            let as_old = Output { adapter: o.adapter.clone(), output: o.output.clone(), desc: o.desc, hdr: false, peak: o.peak };
            let Ok(Shot::Sdr(old)) = grab(&d3d, &as_old, white) else { panic!("монитор {i}: нет 8-битного кадра") };
            let (ours, squeezed) = h.to_sdr();
            write_png(&dir.join(format!("hdr-{i}-ours.png")), &ours).unwrap();
            write_png(&dir.join(format!("hdr-{i}-windows.png")), &old).unwrap();
            hdr::write_png(&dir.join(format!("hdr-{i} HDR.png")), &h).unwrap();
            let px = |f: &Frame| f.rgba.len() as f64 / 4.0;
            let mean = |f: &Frame| f.rgba.chunks_exact(4).map(|p| p[0] as f64 + p[1] as f64 + p[2] as f64).sum::<f64>() / px(f) / 3.0;
            let clipped = |f: &Frame| f.rgba.chunks_exact(4).filter(|p| p[..3].contains(&255)).count() as f64 * 100.0 / px(f);
            println!("монитор {i}: белый SDR {white} нит, монитор до {} нит, сжато до {squeezed:?}", o.peak);
            println!("  наш перевод:   средняя яркость {:.1}, канал в 255 у {:.1} % пикселей", mean(&ours), clipped(&ours));
            println!("  Windows 8 бит: средняя яркость {:.1}, канал в 255 у {:.1} % пикселей", mean(&old), clipped(&old));
        }
    }
}
