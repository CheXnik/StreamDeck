// ================================================ // СКРИНШОТ: WINDOWS
// DXGI Desktop Duplication: кадр берётся прямо у видеокарты - весь монитор, без рамки и без моргания экрана,
// быстро (десятки мс). Обычный GDI-снимок не годится: при включённом HDR он выходит блёклым.
// Названия мониторов и их постоянные id - из DisplayConfig, как в «Параметрах → Дисплей».
use super::{bgra_to_rgba, rotate, Frame, Monitor};
use std::collections::HashMap;
use std::mem::size_of;
use windows::core::Interface;
use windows::Win32::Devices::Display::{
    DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes, QueryDisplayConfig, DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
    DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME, DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO,
    DISPLAYCONFIG_SOURCE_DEVICE_NAME, DISPLAYCONFIG_TARGET_DEVICE_NAME, QDC_ONLY_ACTIVE_PATHS,
};
use windows::Win32::Foundation::{E_ACCESSDENIED, ERROR_SUCCESS, HMODULE, POINT};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Texture2D, D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ,
    D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_MODE_ROTATION_ROTATE180, DXGI_MODE_ROTATION_ROTATE270,
    DXGI_MODE_ROTATION_ROTATE90, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIAdapter1, IDXGIFactory1, IDXGIOutput, IDXGIOutput1, IDXGIOutput5, IDXGIOutput6, IDXGIResource,
    DXGI_ERROR_ACCESS_LOST, DXGI_ERROR_NOT_CURRENTLY_AVAILABLE, DXGI_ERROR_SESSION_DISCONNECTED, DXGI_ERROR_UNSUPPORTED,
    DXGI_ERROR_WAIT_TIMEOUT, DXGI_OUTDUPL_FRAME_INFO, DXGI_OUTPUT_DESC,
};
use windows::Win32::Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTONEAREST};
use windows::Win32::UI::HiDpi::{SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

/// На время работы со снимком поток «знает масштаб каждого монитора» (Per-Monitor V2): без этого DuplicateOutput1
/// отказывает (DXGI_ERROR_UNSUPPORTED), а координаты и размеры приходят пересчитанными под 100 %.
/// Программе Tauri это и так ставит целиком; здесь - чтобы не зависеть от этого (и для тестов)
struct DpiAware(DPI_AWARENESS_CONTEXT);

impl DpiAware {
    fn new() -> Self {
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

pub fn capture(m: &Monitor) -> Result<Frame, String> {
    let _dpi = DpiAware::new();
    let names = display_names();
    let o = outputs()?.into_iter().find(|o| monitor(o, &names).id == m.id).ok_or("монитор отключился")?;
    // Дубликат экрана теряется, когда меняется режим экрана (игра ушла на весь экран, окно UAC) - тогда ещё раз
    let mut last = String::new();
    for _ in 0..3 {
        match grab(&o) {
            Ok(f) => return Ok(f),
            Err(Grab::Again(e)) => last = e,
            Err(Grab::Fail(e)) => return Err(e),
        }
    }
    Err(last)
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
            let hdr = output
                .cast::<IDXGIOutput6>()
                .ok()
                .and_then(|o| unsafe { o.GetDesc1() }.ok())
                .is_some_and(|d| d.ColorSpace == DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020);
            list.push(Output { adapter: adapter.clone(), output, desc, hdr });
        }
    }
    Ok(list)
}

fn monitor(o: &Output, names: &HashMap<String, (String, String)>) -> Monitor {
    let gdi = wide(&o.desc.DeviceName); // \\.\DISPLAY1 - может смениться после перезагрузки
    let r = o.desc.DesktopCoordinates;
    let (name, path) = names.get(&gdi).cloned().unwrap_or_default();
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

/// GDI-имя выхода (\\.\DISPLAY1) -> (название монитора, путь устройства - постоянный id монитора на этом разъёме)
fn display_names() -> HashMap<String, (String, String)> {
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
            let mut src = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
                header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                    r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                    size: size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
                    adapterId: p.sourceInfo.adapterId,
                    id: p.sourceInfo.id,
                },
                ..Default::default()
            };
            let mut tgt = DISPLAYCONFIG_TARGET_DEVICE_NAME {
                header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                    r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
                    size: size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32,
                    adapterId: p.targetInfo.adapterId,
                    id: p.targetInfo.id,
                },
                ..Default::default()
            };
            if DisplayConfigGetDeviceInfo(&mut src.header) != 0 || DisplayConfigGetDeviceInfo(&mut tgt.header) != 0 {
                continue;
            }
            map.insert(wide(&src.viewGdiDeviceName), (wide(&tgt.monitorFriendlyDeviceName), wide(&tgt.monitorDevicePath)));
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

fn grab(o: &Output) -> Result<Frame, Grab> {
    unsafe {
        let (mut device, mut ctx) = (None, None);
        D3D11CreateDevice(
            &o.adapter,
            D3D_DRIVER_TYPE_UNKNOWN, // видеокарта задана сама (adapter)
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut ctx),
        )
        .map_err(fail("видеокарта не отвечает"))?;
        let (device, ctx) = device.zip(ctx).ok_or(Grab::Fail("видеокарта не отвечает".into()))?;

        // Output5 (Windows 10 1703+) - с выбором формата; на HDR-мониторах этапы 2-3 попросят ещё и 16-битный.
        // Отказал - старый DuplicateOutput (только 8 бит)
        let new = o.output.cast::<IDXGIOutput5>().ok().map(|o5| o5.DuplicateOutput1(&device, 0, &[DXGI_FORMAT_B8G8R8A8_UNORM]));
        let dup = match new {
            Some(Ok(d)) => d,
            _ => o.output.cast::<IDXGIOutput1>().map_err(fail("снимок экрана не поддерживается"))?.DuplicateOutput(&device).map_err(dxgi_error)?,
        };

        // Первый кадр после создания - текущее изображение экрана. Кадр, где сдвинулся только курсор
        // (LastPresentTime = 0), на всякий случай пропускаем - но не больше пары раз
        let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut res: Option<IDXGIResource> = None;
        let mut tries = 0;
        loop {
            match dup.AcquireNextFrame(500, &mut info, &mut res) {
                Ok(()) if info.LastPresentTime != 0 || tries >= 2 => break,
                Ok(()) => {
                    res = None;
                    let _ = dup.ReleaseFrame();
                }
                Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT && tries < 2 => {}
                Err(e) => return Err(dxgi_error(e)),
            }
            tries += 1;
        }
        let tex: ID3D11Texture2D = res.ok_or(Grab::Again("экран не отдал кадр".into()))?.cast().map_err(fail("кадр"))?;
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        tex.GetDesc(&mut desc);
        // кадр живёт в памяти видеокарты - копия, которую можно прочитать процессором
        let staging_desc = D3D11_TEXTURE2D_DESC {
            MipLevels: 1,
            ArraySize: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            MiscFlags: 0,
            ..desc
        };
        let mut staging: Option<ID3D11Texture2D> = None;
        device.CreateTexture2D(&staging_desc, None, Some(&mut staging)).map_err(fail("нет памяти под кадр"))?;
        let staging = staging.ok_or(Grab::Fail("нет памяти под кадр".into()))?;
        ctx.CopyResource(&staging, &tex);
        let _ = dup.ReleaseFrame();

        let mut map = D3D11_MAPPED_SUBRESOURCE::default();
        ctx.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut map)).map_err(fail("кадр не читается"))?;
        let pitch = map.RowPitch as usize;
        let src = std::slice::from_raw_parts(map.pData as *const u8, pitch * desc.Height as usize);
        let rgba = bgra_to_rgba(src, desc.Width, desc.Height, pitch);
        ctx.Unmap(&staging, 0);

        // Повёрнутый в настройках монитор отдаёт кадр в положении матрицы: возвращаем его как на экране.
        // Rotation - насколько повёрнуто изображение, поэтому крутим обратно (не проверено на повёрнутом мониторе)
        let back = match dup.GetDesc().Rotation {
            r if r == DXGI_MODE_ROTATION_ROTATE90 => 270,
            r if r == DXGI_MODE_ROTATION_ROTATE180 => 180,
            r if r == DXGI_MODE_ROTATION_ROTATE270 => 90,
            _ => 0,
        };
        Ok(rotate(Frame { width: desc.Width, height: desc.Height, rgba }, back))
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
