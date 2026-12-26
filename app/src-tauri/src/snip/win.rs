// ================================================ // ОБЛАСТЬ ЭКРАНА: ОКНА WINDOWS
// На каждый монитор - окно без рамки поверх всех, в нём снимок этого монитора. Рисует Direct2D: экран, затемнение,
// пометки, панель. Готовую картинку рисует он же теми же функциями - на ней ровно то, что было видно.
// Что значит щелчок или клавиша, решает Editor (snip.rs), здесь - только окна, ввод и рисование.
//
// Всё живёт в своём потоке «snip» и вместе с ним исчезает: окна, видеопамять, кадры. Открыто одновременно одно выделение.
use super::{crop, left, mosaic, pt, Act, Area, Ask, Btn, Editor, Key, Mark, Pointer, Pt, Shape, Tool, COLORS};
use crate::config::ShotTo;
use crate::diag;
use crate::shot::{self, DpiAware, Frame, Monitor};
use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
use std::mem::{size_of, ManuallyDrop};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};
use windows::core::{w, Interface, PCWSTR};
use windows::Win32::Foundation::{HMODULE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_IGNORE, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED,
    D2D1_FIGURE_END_OPEN, D2D1_PIXEL_FORMAT, D2D_RECT_F, D2D_SIZE_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D11::{D3D11CreateDevice, ID3D11Device, ID3D11Multithread, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION};
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_CLOAK, DWMWA_TRANSITIONS_FORCEDISABLED};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_ALPHA_MODE_IGNORE, DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{
    IDXGIAdapter, IDXGIDevice, IDXGIFactory2, IDXGISurface, IDXGISwapChain1, DXGI_MWA_NO_ALT_ENTER, DXGI_PRESENT, DXGI_SWAP_CHAIN_DESC1,
    DXGI_SWAP_EFFECT_FLIP_DISCARD, DXGI_USAGE_RENDER_TARGET_OUTPUT,
};
use windows::Win32::Graphics::Gdi::{InvalidateRect, ValidateRect};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemServices::MK_SHIFT;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_numerics::{Matrix3x2, Vector2};

const TEXT: u32 = 0xf5f5f7;
const PANEL: u32 = 0x1c1c20;
const ACCENT: u32 = 0xff6a2b; // как в окне программы (--acc)
const CHOSEN: u32 = 0xe2561a; // --hl: выбранный инструмент
const FONT: PCWSTR = w!("Segoe UI");
const HINT: &str = "Выдели область мышью   ·   Ctrl+A — весь монитор   ·   Esc — закрыть";
const ESC_HOTKEY: i32 = 1;
/// Сколько ждать после смены режима экрана, прежде чем открыть заново: игра сворачивается не сразу
const MODE_SETTLE: Duration = Duration::from_millis(700);

// Свои сообщения циклу talk (см. proc)
const WM_FOCUS: u32 = WM_APP; // фокус пришёл или ушёл
const WM_MODE: u32 = WM_APP + 1; // сменился режим экрана
const WM_SHUT: u32 = WM_APP + 2; // окно закрывают (Alt+F4)

static OPEN: AtomicBool = AtomicBool::new(false);

/// Пока жив - выделение на экране. Снимается вместе с окнами (Windows), при ошибке и при панике: кнопка не должна «залипнуть»,
/// даже если буфер обмена, звук или папка потом отвечают долго
struct Opened;

impl Opened {
    fn take() -> Option<Opened> {
        (!OPEN.swap(true, Ordering::SeqCst)).then_some(Opened)
    }
}

impl Drop for Opened {
    fn drop(&mut self) {
        OPEN.store(false, Ordering::SeqCst);
    }
}

pub fn open(ask: Ask) -> Result<(), String> {
    let Some(opened) = Opened::take() else {
        diag::info("shot", "area: already open, ignored");
        return Ok(());
    };
    thread::Builder::new()
        .name("snip".into())
        .spawn(move || {
            let (mut opened, mut again) = (opened, 2);
            loop {
                match session(&ask, opened, false, |_| {}) {
                    Ok(End::Picture { m, frame, to, there }) => (ask.done)(m, frame, left(to, there)),
                    Ok(End::Cancel) => {}
                    // игра на весь экран свернулась под нашими окнами, и разрешение сменилось: снимок уже не тот. Ничего
                    // не выделили - открыть заново, когда экран успокоится; выделили - сказать, а не исчезнуть молча
                    Ok(End::Mode { untouched: true }) if again > 0 => {
                        diag::info("shot", "area: the display mode changed, opening again");
                        again -= 1;
                        thread::sleep(MODE_SETTLE);
                        if let Some(o) = Opened::take() {
                            opened = o;
                            continue;
                        }
                    }
                    Ok(End::Mode { .. }) => (ask.fail)("сменился режим экрана, и выделение закрылось: открой его ещё раз".into()),
                    Err(e) => (ask.fail)(e),
                }
                return;
            }
        })
        .map(|_| ())
        .map_err(|e| format!("не открыть выделение: {e}"))
}


// ================================================ // СЕАНС
/// Чем кончилось выделение
enum End {
    /// Готовая картинка: куда её и лежит ли она уже в буфере обмена
    Picture { m: Monitor, frame: Frame, to: ShotTo, there: bool },
    Cancel,
    /// Сменился режим экрана; untouched - человек ещё ничего не выделил
    Mode { untouched: bool },
}

/// Снять мониторы, показать окна и ждать человека. Возвращается, когда окон на экране уже нет.
/// hidden - для тестов: окна есть, но их не видно и фокус не забирают; started - окна готовы
fn session(ask: &Ask, opened: Opened, hidden: bool, started: impl FnOnce(&[HWND])) -> Result<End, String> {
    let _dpi = DpiAware::new();
    let start = Instant::now();
    // Почти всё время открытия - просыпается видеокарта. Поэтому устройство одно на всех: и снимает мониторы, и рисует
    let gpu = Gpu::new().map_err(broken)?;
    let gpu_ms = start.elapsed().as_millis();
    let shots = shot::capture_all(&gpu.d3d)?;
    let shot_ms = start.elapsed().as_millis() - gpu_ms;

    // окна уничтожаются последними, когда на них уже никто не рисует: panes объявлен после них
    let mut windows = Windows { list: vec![], before: unsafe { GetForegroundWindow() }, esc: false, _opened: opened };
    let mut panes = vec![];
    for (m, frame) in shots {
        let hwnd = window(&m).map_err(broken)?;
        windows.list.push(hwnd);
        panes.push(Pane::new(&gpu, hwnd, m, frame).map_err(broken)?);
    }
    for p in &panes {
        p.paint().map_err(broken)?; // первый кадр - до показа: чёрного окна не видно
        unsafe {
            let _ = ShowWindow(p.hwnd, SW_SHOWNA);
        }
    }
    if !hidden {
        for p in &panes {
            cloak(p.hwnd, false);
        }
        let at = under_cursor(&panes).unwrap_or(0);
        to_front(panes[at].hwnd);
        windows.keep_esc();
    }
    diag::info("shot", format!("area: opened on {} monitor(s) in {} ms (graphics {gpu_ms} ms, capture {shot_ms} ms)", panes.len(), start.elapsed().as_millis()));
    started(&windows.list);

    // буфер обмена - в своём потоке: большая картинка кладётся десятки мс, а рука уже ведёт мышь дальше
    let (tx, rx) = mpsc::channel::<Frame>();
    thread::scope(move |s| {
        let copy = &ask.copy;
        let copier = s.spawn(move || {
            let mut there = false;
            while let Ok(f) = rx.recv() {
                there = copy(rx.try_iter().last().unwrap_or(f)); // пока клали прошлую, накопилось несколько - нужна только последняя
            }
            there
        });
        let mut end = talk(ask.to, &mut panes, &mut windows, &tx);
        // сначала освободить экран и кнопку, потом ждать буфер обмена: он бывает медленным, а то и занят другой программой
        drop(panes);
        drop(windows);
        drop(tx); // но дождаться: иначе ранняя копия могла бы лечь поверх готовой картинки, да и вышло ли - видно только теперь
        let put = copier.join().unwrap_or(false);
        if let Ok(End::Picture { there, .. }) = &mut end {
            *there &= put;
        }
        end
    })
    .map_err(broken)
}

fn broken(e: windows::core::Error) -> String {
    format!("выделение области сломалось: {e}")
}

/// Ввод до «Готово» или «Закрыть»
fn talk(to: ShotTo, panes: &mut [Pane], windows: &mut Windows, copies: &mpsc::Sender<Frame>) -> windows::core::Result<End> {
    let mut msg = MSG::default();
    let mut half: Option<u16> = None; // первая половина знака из двух (эмодзи)
    let mut copied: Option<(usize, Area)> = None; // что отдано в буфер обмена последним
    loop {
        let r = unsafe { GetMessageW(&mut msg, None, 0, 0) }.0;
        if r <= 0 {
            return Ok(End::Cancel);
        }
        if msg.message == WM_HOTKEY {
            (msg.hwnd, msg.message, msg.wParam, msg.lParam) = (panes[0].hwnd, WM_KEYDOWN, WPARAM(VK_ESCAPE.0 as usize), LPARAM(0));
        }
        let Some(over) = panes.iter().position(|p| p.hwnd == msg.hwnd) else {
            unsafe { DispatchMessageW(&msg) };
            continue;
        };
        let at = pt((msg.lParam.0 & 0xffff) as i16 as f32, (msg.lParam.0 >> 16 & 0xffff) as i16 as f32);
        // клавиши и колесо - монитору, где есть выделение, в каком бы окне ни был фокус
        let chosen = panes.iter().position(|p| p.ed.sel.is_some());
        let (i, act) = match msg.message {
            WM_PAINT => {
                unsafe {
                    let _ = ValidateRect(Some(msg.hwnd), None);
                }
                panes[over].paint()?;
                continue;
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                if panes.iter().enumerate().any(|(i, p)| i != over && p.ed.drawn()) {
                    continue; // на другом мониторе уже нарисовано - щелчок здесь это не сотрёт
                }
                for (i, p) in panes.iter_mut().enumerate() {
                    if i != over && p.ed.sel.is_some() {
                        p.ed.clear();
                        p.redraw();
                    }
                }
                unsafe { SetCapture(msg.hwnd) };
                (over, panes[over].ed.down(at, msg.message == WM_LBUTTONDBLCLK))
            }
            WM_LBUTTONUP => {
                let act = panes[over].ed.up();
                unsafe {
                    let _ = ReleaseCapture();
                }
                (over, act)
            }
            WM_MOUSEMOVE => {
                let act = panes[over].ed.moved(at, msg.wParam.0 & MK_SHIFT.0 as usize != 0);
                show_pointer(panes[over].ed.pointer(at));
                (over, act)
            }
            WM_RBUTTONUP => {
                let i = chosen.unwrap_or(over);
                (i, panes[i].ed.right())
            }
            WM_MOUSEWHEEL => {
                let i = chosen.unwrap_or(over);
                (i, panes[i].ed.wheel((msg.wParam.0 >> 16) as i16 > 0))
            }
            WM_FOCUS => {
                windows.keep_esc();
                continue;
            }
            WM_MODE => return Ok(End::Mode { untouched: chosen.is_none() }),
            WM_SHUT => return Ok(End::Cancel),
            WM_KEYDOWN => {
                unsafe {
                    let _ = TranslateMessage(&msg); // буквы придут отдельно, WM_CHAR
                }
                let i = chosen.or_else(|| under_cursor(panes)).unwrap_or(over);
                let again = msg.lParam.0 >> 30 & 1 == 1;
                match key(VIRTUAL_KEY(msg.wParam.0 as u16)) {
                    // клавиша зажата: Enter, который закончил текст, не должен тут же закрыть окно
                    Some(Key::Enter { .. } | Key::Esc) if again => continue,
                    Some(k) => (i, panes[i].ed.key(k)),
                    None => continue,
                }
            }
            WM_CHAR => {
                let i = chosen.unwrap_or(over);
                let unit = msg.wParam.0 as u16;
                let units: Vec<u16> = half.take().into_iter().chain([unit]).collect();
                match char::decode_utf16(units).next() {
                    Some(Ok(c)) => (i, panes[i].ed.typed(c)),
                    _ => {
                        half = (0xd800..0xdc00).contains(&unit).then_some(unit);
                        continue;
                    }
                }
            }
            _ => {
                unsafe { DispatchMessageW(&msg) };
                continue;
            }
        };
        match act {
            Act::Nothing => {}
            Act::Redraw => panes[i].redraw(),
            Act::Selected => {
                panes[i].redraw();
                let sel = panes[i].ed.sel.map(|s| (i, s));
                if to != ShotTo::File && copied != sel {
                    let _ = copies.send(panes[i].picture()?);
                    copied = sel;
                }
            }
            Act::Cancel => return Ok(End::Cancel),
            Act::Done(other) => {
                let p = &panes[i];
                let there = !p.ed.drawn() && copied.is_some() && copied == p.ed.sel.map(|s| (i, s));
                return Ok(End::Picture { m: p.m.clone(), frame: p.picture()?, to: other.unwrap_or(to), there });
            }
        }
    }
}

fn key(vk: VIRTUAL_KEY) -> Option<Key> {
    let held = |k: VIRTUAL_KEY| unsafe { GetKeyState(k.0 as i32) } < 0;
    let shift = held(VK_SHIFT);
    if held(VK_CONTROL) && !held(VK_MENU) {
        return Some(match vk {
            VK_Z if shift => Key::Redo,
            VK_Z => Key::Undo,
            VK_Y => Key::Redo,
            VK_C => Key::Copy,
            VK_S => Key::Save,
            VK_A => Key::All,
            VK_RETURN => Key::Enter { shift: false },
            _ => return None,
        });
    }
    Some(match vk {
        VK_RETURN => Key::Enter { shift },
        VK_ESCAPE => Key::Esc,
        VK_BACK => Key::Back,
        VK_P => Key::Pick(Tool::Pen),
        VK_M => Key::Pick(Tool::Marker),
        VK_A => Key::Pick(Tool::Arrow),
        VK_R => Key::Pick(Tool::Box),
        VK_O => Key::Pick(Tool::Oval),
        VK_T => Key::Pick(Tool::Text),
        VK_B => Key::Pick(Tool::Blur),
        _ => return None,
    })
}

fn show_pointer(p: Pointer) {
    let id = match p {
        Pointer::Cross => IDC_CROSS,
        Pointer::Arrow => IDC_ARROW,
        Pointer::Hand => IDC_HAND,
        Pointer::Text => IDC_IBEAM,
        Pointer::Move => IDC_SIZEALL,
        Pointer::Horizontal => IDC_SIZEWE,
        Pointer::Vertical => IDC_SIZENS,
        Pointer::Down => IDC_SIZENWSE,
        Pointer::Up => IDC_SIZENESW,
    };
    unsafe { SetCursor(LoadCursorW(None, id).ok()) };
}


// ================================================ // ОКНА
/// Окна сеанса: закрываются вместе с ним, фокус возвращается окну, с которым работал человек
struct Windows {
    list: Vec<HWND>,
    before: HWND,
    esc: bool, // Esc взят на всю систему: фокус не у нас
    _opened: Opened,
}

impl Windows {
    /// Фокус у нашего окна - Esc придёт сам. У чужого (не дали при открытии или забрали потом: мессенджер, установщик) -
    /// взять Esc на всю систему: экран закрыт нами, и без клавиш выделение было бы не закрыть
    fn keep_esc(&mut self) {
        unsafe {
            if self.list.contains(&GetForegroundWindow()) {
                self.free_esc();
            } else if !self.esc {
                self.esc = RegisterHotKey(None, ESC_HOTKEY, MOD_NOREPEAT, VK_ESCAPE.0 as u32).is_ok();
            }
        }
    }

    fn free_esc(&mut self) {
        if std::mem::take(&mut self.esc) {
            unsafe {
                let _ = UnregisterHotKey(None, ESC_HOTKEY);
            }
        }
    }
}

impl Drop for Windows {
    fn drop(&mut self) {
        self.free_esc();
        unsafe {
            if self.list.contains(&GetForegroundWindow()) && !self.before.is_invalid() {
                let _ = SetForegroundWindow(self.before);
            }
            for h in &self.list {
                let _ = DestroyWindow(*h);
            }
        }
    }
}

/// Эти сообщения приходят мимо очереди, а разбирает всё цикл talk: переложить туда. Не PostQuitMessage: его отметка
/// пережила бы сеанс и закрыла следующий
extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let tell = |own: u32| unsafe {
        let _ = PostMessageW(Some(hwnd), own, WPARAM(0), LPARAM(0));
    };
    match msg {
        WM_DISPLAYCHANGE => tell(WM_MODE),
        WM_CLOSE => tell(WM_SHUT),
        WM_ERASEBKGND => return LRESULT(1),
        _ => {
            if msg == WM_ACTIVATE {
                tell(WM_FOCUS);
            }
            return unsafe { DefWindowProcW(hwnd, msg, wp, lp) };
        }
    }
    LRESULT(0)
}

/// Окно на весь монитор, пока невидимое (cloak)
fn window(m: &Monitor) -> windows::core::Result<HWND> {
    let class = w!("StreamDeckArea");
    unsafe {
        let module = GetModuleHandleW(None)?;
        let wc = WNDCLASSW { style: CS_DBLCLKS, lpfnWndProc: Some(proc), hInstance: module.into(), lpszClassName: class, ..Default::default() };
        RegisterClassW(&wc); // второй раз вернёт «уже есть» - это и нужно
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW, // поверх всех и без кнопки на панели задач
            class,
            w!("StreamDeck — область экрана"),
            WS_POPUP,
            m.x,
            m.y,
            m.width as i32,
            m.height as i32,
            None,
            None,
            Some(module.into()),
            None,
        )?;
        let on = windows::core::BOOL(1);
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_TRANSITIONS_FORCEDISABLED, &on as *const _ as _, size_of_val(&on) as u32);
        cloak(hwnd, true);
        Ok(hwnd)
    }
}

/// Окно на месте и рисует, но на экране его нет
fn cloak(hwnd: HWND, on: bool) {
    let on = windows::core::BOOL::from(on);
    unsafe {
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_CLOAK, &on as *const _ as _, size_of_val(&on) as u32);
    }
}

/// Дать окну клавиатуру. Кнопку нажали на плате, а не в нашем окне, поэтому Windows может не пустить вперёд:
/// пустое движение мыши от имени программы снимает запрет (так делает PowerToys). Не вышло - Esc возьмёт keep_esc
fn to_front(hwnd: HWND) {
    unsafe {
        SendInput(&[INPUT { r#type: INPUT_MOUSE, ..Default::default() }], size_of::<INPUT>() as i32);
        let _ = SetForegroundWindow(hwnd);
        if GetForegroundWindow() != hwnd {
            diag::warn("shot", "area: Windows did not give the focus, Esc is taken as a hotkey");
        }
    }
}

fn under_cursor(panes: &[Pane]) -> Option<usize> {
    let mut p = POINT::default();
    unsafe { GetCursorPos(&mut p) }.ok()?;
    panes.iter().position(|w| (w.m.x..w.m.x + w.m.width as i32).contains(&p.x) && (w.m.y..w.m.y + w.m.height as i32).contains(&p.y))
}

/// Монитор в сеансе: окно, холст и то, что на нём делает человек
struct Pane {
    hwnd: HWND,
    m: Monitor,
    canvas: Canvas,
    swap: IDXGISwapChain1,
    back: ID2D1Bitmap1,
    ed: Editor,
}

impl Pane {
    fn new(gpu: &Gpu, hwnd: HWND, m: Monitor, frame: Frame) -> windows::core::Result<Pane> {
        let scale = unsafe { GetDpiForWindow(hwnd) }.max(96) as f32 / 96.0;
        let ed = Editor::new(frame.width, frame.height, scale);
        let canvas = Canvas::new(gpu, frame, scale)?;
        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: m.width,
            Height: m.height,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
            AlphaMode: DXGI_ALPHA_MODE_IGNORE,
            ..Default::default()
        };
        unsafe {
            let swap = gpu.dxgi.CreateSwapChainForHwnd(&gpu.d3d, hwnd, &desc, None, None)?;
            let _ = gpu.dxgi.MakeWindowAssociation(hwnd, DXGI_MWA_NO_ALT_ENTER);
            let surface: IDXGISurface = swap.GetBuffer(0)?;
            let props = bitmap_props(DXGI_FORMAT_B8G8R8A8_UNORM, true, D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW);
            let back = canvas.ctx.CreateBitmapFromDxgiSurface(&surface, Some(&props))?;
            Ok(Pane { hwnd, m, canvas, swap, back, ed })
        }
    }

    fn redraw(&self) {
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd), None, false); // несколько движений мыши подряд - один кадр
        }
    }

    fn paint(&self) -> windows::core::Result<()> {
        unsafe { self.canvas.ctx.SetTarget(&self.back) };
        self.canvas.draw(&self.ed)?;
        unsafe { self.swap.Present(1, DXGI_PRESENT(0)) }.ok()
    }

    fn picture(&self) -> windows::core::Result<Frame> {
        self.canvas.picture(&self.ed)
    }
}


// ================================================ // РИСОВАНИЕ
struct Gpu {
    d3d: ID3D11Device,
    dxgi: IDXGIFactory2,
    d2d: ID2D1Device,
    factory: ID2D1Factory1,
    write: IDWriteFactory,
}

impl Gpu {
    fn new() -> windows::core::Result<Gpu> {
        unsafe {
            let mut d3d = None;
            let mut made = Ok(());
            for kind in [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP] {
                made = D3D11CreateDevice(
                    None::<&IDXGIAdapter>,
                    kind,
                    HMODULE::default(),
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    None,
                    D3D11_SDK_VERSION,
                    Some(&mut d3d),
                    None,
                    None,
                );
                if made.is_ok() {
                    break;
                }
            }
            made?;
            let d3d: ID3D11Device = d3d.ok_or_else(windows::core::Error::empty)?;
            // мониторы снимаются на нём каждый в своём потоке, а контекст у устройства один
            let _ = d3d.GetImmediateContext()?.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true);
            let device: IDXGIDevice = d3d.cast()?;
            let dxgi: IDXGIFactory2 = device.GetAdapter()?.GetParent()?;
            let factory: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let d2d = factory.CreateDevice(&device)?;
            let write: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            Ok(Gpu { d3d, dxgi, d2d, factory, write })
        }
    }
}

fn bitmap_props(format: DXGI_FORMAT, opaque: bool, options: D2D1_BITMAP_OPTIONS) -> D2D1_BITMAP_PROPERTIES1 {
    D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT { format, alphaMode: if opaque { D2D1_ALPHA_MODE_IGNORE } else { D2D1_ALPHA_MODE_PREMULTIPLIED } },
        dpiX: 96.0, // единица рисования - пиксель экрана
        dpiY: 96.0,
        bitmapOptions: options,
        colorContext: ManuallyDrop::new(None),
    }
}

fn rect(a: Area) -> D2D_RECT_F {
    D2D_RECT_F { left: a.l, top: a.t, right: a.r, bottom: a.b }
}

fn v(p: Pt) -> Vector2 {
    Vector2 { X: p.x, Y: p.y }
}

/// Холст одного монитора
struct Canvas {
    ctx: ID2D1DeviceContext5,
    factory: ID2D1Factory1,
    write: IDWriteFactory,
    frame: Frame,
    screen: ID2D1Bitmap1,
    blurred: OnceCell<ID2D1Bitmap1>, // считается, когда мозаика понадобилась
    icons: RefCell<HashMap<(Btn, bool), ID2D1SvgDocument>>,
    brush: ID2D1SolidColorBrush,
    round: ID2D1StrokeStyle,
    k: f32, // масштаб монитора
}

impl Canvas {
    fn new(gpu: &Gpu, frame: Frame, k: f32) -> windows::core::Result<Canvas> {
        unsafe {
            let ctx: ID2D1DeviceContext5 = gpu.d2d.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?.cast()?;
            ctx.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE); // ClearType дал бы на картинке цветную кайму
            let screen = upload(&ctx, &frame)?;
            let brush = ctx.CreateSolidColorBrush(&color(0, 1.0), None)?;
            let round = D2D1_STROKE_STYLE_PROPERTIES {
                startCap: D2D1_CAP_STYLE_ROUND,
                endCap: D2D1_CAP_STYLE_ROUND,
                dashCap: D2D1_CAP_STYLE_ROUND,
                lineJoin: D2D1_LINE_JOIN_ROUND,
                miterLimit: 10.0,
                ..Default::default()
            };
            let factory: ID2D1Factory = gpu.factory.cast()?;
            let round = factory.CreateStrokeStyle(&round, None)?;
            Ok(Canvas {
                ctx,
                factory: gpu.factory.clone(),
                write: gpu.write.clone(),
                frame,
                screen,
                blurred: OnceCell::new(),
                icons: RefCell::default(),
                brush,
                round,
                k,
            })
        }
    }

    /// Кисть на всех одна: взял цвет - сразу рисуй
    fn ink(&self, rgb: u32, alpha: f32) -> &ID2D1SolidColorBrush {
        unsafe { self.brush.SetColor(&color(rgb, alpha)) };
        &self.brush
    }

    /// Весь монитор, как его видит человек
    fn draw(&self, ed: &Editor) -> windows::core::Result<()> {
        unsafe {
            self.ctx.BeginDraw();
            self.ctx.SetTransform(&Matrix3x2::identity());
            self.ctx.DrawBitmap(&self.screen, None, 1.0, D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None, None);
        }
        let done = self.scene(ed);
        unsafe { self.ctx.EndDraw(None, None) }?;
        done
    }

    fn scene(&self, ed: &Editor) -> windows::core::Result<()> {
        let k = self.k;
        let Some(s) = ed.sel else {
            self.fill(Area::new(0.0, 0.0, ed.w, ed.h), 0x000000, 0.45);
            return self.label(HINT, pt(ed.w / 2.0, 44.0 * k), 14.0);
        };
        for a in [Area::new(0.0, 0.0, ed.w, s.t), Area::new(0.0, s.b, ed.w, ed.h), Area::new(0.0, s.t, s.l, s.b), Area::new(s.r, s.t, ed.w, s.b)] {
            self.fill(a, 0x000000, 0.45);
        }
        self.marks(ed, s)?;
        // рамка целиком снаружи: выделенные пиксели видны все. Тёмная линия за белой - чтобы её было видно и на белом
        unsafe {
            self.ctx.DrawRectangle(&rect(s.grow(2.0 * k)), self.ink(0x000000, 0.4), k, None::<&ID2D1StrokeStyle>);
            self.ctx.DrawRectangle(&rect(s.grow(0.75 * k)), self.ink(0xffffff, 1.0), 1.5 * k, None::<&ID2D1StrokeStyle>);
        }
        if ed.sizing() {
            let y = if s.t > 34.0 * k { s.t - 20.0 * k } else { s.t + 20.0 * k };
            let x = s.l + 50.0 * k;
            return self.label(&format!("{} × {}", s.w().round(), s.h().round()), pt(x.min(ed.w - 60.0 * k), y), 12.5);
        }
        for h in ed.handles() {
            let a = Area::new(h.x, h.y, h.x, h.y);
            self.pill(a.grow(5.0 * k), 2.0 * k, 0x000000, 0.45);
            self.pill(a.grow(4.0 * k), 1.5 * k, 0xffffff, 1.0);
        }
        self.bar(ed)
    }

    /// Готовая картинка: выделенный кусок с пометками, без рамки и панели
    fn picture(&self, ed: &Editor) -> windows::core::Result<Frame> {
        let all = Area::new(0.0, 0.0, ed.w, ed.h);
        let s = ed.sel.unwrap_or(all);
        if !ed.drawn() {
            return Ok(crop(&self.frame, s)); // пометок нет - пиксели как есть
        }
        self.shoot(s, || self.marks(ed, s))
    }

    /// Нарисовать экран и поверх него what в память и прочитать область a
    fn shoot(&self, a: Area, what: impl FnOnce() -> windows::core::Result<()>) -> windows::core::Result<Frame> {
        let (width, height) = (a.w().round() as u32, a.h().round() as u32);
        let size = D2D_SIZE_U { width, height };
        unsafe {
            let target = self.ctx.CreateBitmap(size, None, 0, &bitmap_props(DXGI_FORMAT_B8G8R8A8_UNORM, false, D2D1_BITMAP_OPTIONS_TARGET))?;
            self.ctx.SetTarget(&target);
            self.ctx.BeginDraw();
            self.ctx.SetTransform(&Matrix3x2::translation(-a.l, -a.t));
            self.ctx.DrawBitmap(&self.screen, None, 1.0, D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None, None);
            let done = what();
            self.ctx.SetTransform(&Matrix3x2::identity());
            let ended = self.ctx.EndDraw(None, None);
            self.ctx.SetTarget(None::<&ID2D1Image>);
            ended.and(done)?;
            let read = self.ctx.CreateBitmap(size, None, 0, &bitmap_props(DXGI_FORMAT_B8G8R8A8_UNORM, false, D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW))?;
            read.CopyFromBitmap(None, &target, None)?;
            let map = read.Map(D2D1_MAP_OPTIONS_READ)?;
            let pitch = map.pitch as usize;
            let rgba = shot::bgra_to_rgba(std::slice::from_raw_parts(map.bits, pitch * height as usize), width, height, pitch);
            read.Unmap()?;
            Ok(Frame { width, height, rgba })
        }
    }

    // ---------------- пометки
    /// Пометки внутри выделения, в порядке рисования; последними - то, что рисуют и печатают сейчас
    fn marks(&self, ed: &Editor, s: Area) -> windows::core::Result<()> {
        unsafe { self.ctx.PushAxisAlignedClip(&rect(s), D2D1_ANTIALIAS_MODE_ALIASED) };
        let typing = ed.typing();
        let done = ed.marks.iter().chain(&ed.draft).try_for_each(|m| self.mark(m, false)).and_then(|()| typing.iter().try_for_each(|m| self.mark(m, true)));
        unsafe { self.ctx.PopAxisAlignedClip() };
        done
    }

    fn mark(&self, m: &Mark, caret: bool) -> windows::core::Result<()> {
        let wide = m.width() * self.k;
        match &m.shape {
            Shape::Pen(p) => self.stroke(p, wide, self.ink(m.color, 1.0)),
            Shape::Marker(p) => self.stroke(p, wide, self.ink(m.color, 0.4)),
            Shape::Box(a) => {
                unsafe { self.ctx.DrawRectangle(&rect(*a), self.ink(m.color, 1.0), wide, &self.round) };
                Ok(())
            }
            Shape::Oval(a) => {
                let e = D2D1_ELLIPSE { point: v(a.mid()), radiusX: a.w() / 2.0, radiusY: a.h() / 2.0 };
                unsafe { self.ctx.DrawEllipse(&e, self.ink(m.color, 1.0), wide, None::<&ID2D1StrokeStyle>) };
                Ok(())
            }
            Shape::Arrow(from, to) => self.arrow(*from, *to, wide, m.color),
            Shape::Text(at, s) => self.text(*at, s, wide, m.color, caret),
            Shape::Blur(a) => self.blur(*a),
        }
    }

    /// Линия от руки: углы между точками сглажены кривыми. Рисуется одним контуром - маркер не темнеет, где пересёк себя
    fn stroke(&self, p: &[Pt], wide: f32, ink: &ID2D1SolidColorBrush) -> windows::core::Result<()> {
        unsafe {
            if let [one] = p {
                self.ctx.FillEllipse(&D2D1_ELLIPSE { point: v(*one), radiusX: wide / 2.0, radiusY: wide / 2.0 }, ink);
                return Ok(());
            }
            let path = self.factory.CreatePathGeometry()?;
            let sink = path.Open()?;
            sink.BeginFigure(v(p[0]), D2D1_FIGURE_BEGIN_HOLLOW);
            for w in p.windows(2).skip(1) {
                let mid = pt((w[0].x + w[1].x) / 2.0, (w[0].y + w[1].y) / 2.0);
                sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT { point1: v(w[0]), point2: v(mid) });
            }
            sink.AddLine(v(p[p.len() - 1]));
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            sink.Close()?;
            self.ctx.DrawGeometry(&path, ink, wide, &self.round);
            Ok(())
        }
    }

    fn arrow(&self, a: Pt, b: Pt, wide: f32, rgb: u32) -> windows::core::Result<()> {
        let len = a.far(b);
        if len < 1.0 {
            return Ok(());
        }
        let (dx, dy) = ((b.x - a.x) / len, (b.y - a.y) / len);
        let head = (wide * 2.6 + 9.0 * self.k).min(len);
        let half = head * 0.52;
        let back = |d: f32, side: f32| pt(b.x - dx * d - dy * side, b.y - dy * d + dx * side);
        unsafe {
            if len > head {
                self.ctx.DrawLine(v(a), v(back(head * 0.8, 0.0)), self.ink(rgb, 1.0), wide, &self.round);
            }
            let path = self.factory.CreatePathGeometry()?;
            let sink = path.Open()?;
            sink.BeginFigure(v(b), D2D1_FIGURE_BEGIN_FILLED);
            sink.AddLine(v(back(head, half)));
            sink.AddLine(v(back(head * 0.8, 0.0)));
            sink.AddLine(v(back(head, -half)));
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            sink.Close()?;
            self.ctx.FillGeometry(&path, self.ink(rgb, 1.0), None::<&ID2D1Brush>);
        }
        Ok(())
    }

    fn blur(&self, a: Area) -> windows::core::Result<()> {
        let n = (16.0 * self.k).round() as u32; // около высоты строки: мельче - буквы угадываются
        if self.blurred.get().is_none() {
            let _ = self.blurred.set(upload(&self.ctx, &mosaic(&self.frame, n))?);
        }
        let small = &self.blurred.get().expect("мозаика только что посчитана");
        unsafe {
            let size = small.GetPixelSize();
            let whole = Area::new(0.0, 0.0, (size.width * n) as f32, (size.height * n) as f32);
            self.ctx.PushAxisAlignedClip(&rect(a), D2D1_ANTIALIAS_MODE_ALIASED);
            self.ctx.DrawBitmap(*small, Some(&rect(whole)), 1.0, D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None, None);
            self.ctx.PopAxisAlignedClip();
        }
        Ok(())
    }

    // ---------------- текст
    fn layout(&self, s: &str, size: f32) -> windows::core::Result<IDWriteTextLayout> {
        unsafe {
            let format = self.write.CreateTextFormat(FONT, None, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("ru-RU"))?;
            format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            self.write.CreateTextLayout(&s.encode_utf16().collect::<Vec<_>>(), &format, 16384.0, 16384.0)
        }
    }

    fn text(&self, at: Pt, s: &str, size: f32, rgb: u32, caret: bool) -> windows::core::Result<()> {
        let layout = self.layout(s, size)?;
        unsafe {
            self.ctx.DrawTextLayout(v(at), &layout, self.ink(rgb, 1.0), None::<&ID2D1SvgGlyphStyle>, 0, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
            if caret {
                let (mut x, mut y, mut m) = (0.0, 0.0, DWRITE_HIT_TEST_METRICS::default());
                layout.HitTestTextPosition(s.encode_utf16().count() as u32, false, &mut x, &mut y, &mut m)?;
                let (top, bottom) = (pt(at.x + x + self.k, at.y + y), pt(at.x + x + self.k, at.y + y + m.height));
                self.ctx.DrawLine(v(top), v(bottom), self.ink(rgb, 1.0), 2.0 * self.k, None::<&ID2D1StrokeStyle>);
            }
        }
        Ok(())
    }

    /// Подпись на тёмной плашке, серединой в точке mid; size - при масштабе 100 %
    fn label(&self, s: &str, mid: Pt, size: f32) -> windows::core::Result<()> {
        let layout = self.layout(s, size * self.k)?;
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe { layout.GetMetrics(&mut m)? };
        let at = pt((mid.x - m.width / 2.0).round(), (mid.y - m.height / 2.0).round());
        let around = Area::new(at.x - 11.0 * self.k, at.y - 5.0 * self.k, at.x + m.width + 11.0 * self.k, at.y + m.height + 6.0 * self.k);
        self.pill(around, 8.0 * self.k, PANEL, 0.94);
        unsafe { self.ctx.DrawTextLayout(v(at), &layout, self.ink(TEXT, 1.0), None::<&ID2D1SvgGlyphStyle>, 0, D2D1_DRAW_TEXT_OPTIONS_NONE) };
        Ok(())
    }

    // ---------------- панель
    fn fill(&self, a: Area, rgb: u32, alpha: f32) {
        unsafe { self.ctx.FillRectangle(&rect(a), self.ink(rgb, alpha)) };
    }

    fn pill(&self, a: Area, r: f32, rgb: u32, alpha: f32) {
        unsafe { self.ctx.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(a), radiusX: r, radiusY: r }, self.ink(rgb, alpha)) };
    }

    fn ring(&self, a: Area, r: f32, rgb: u32, alpha: f32, wide: f32) {
        unsafe { self.ctx.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(a), radiusX: r, radiusY: r }, self.ink(rgb, alpha), wide, None::<&ID2D1StrokeStyle>) };
    }

    fn bar(&self, ed: &Editor) -> windows::core::Result<()> {
        let Some(bar) = ed.bar() else { return Ok(()) };
        let k = bar.k;
        self.pill(bar.area.grow(k), 12.0 * k, 0x000000, 0.35);
        self.pill(bar.area, 11.0 * k, PANEL, 0.98);
        self.ring(bar.area.grow(-0.5 * k), 10.5 * k, 0xffffff, 0.12, k);
        for x in &bar.seps {
            self.fill(Area::new(x - 0.5 * k, bar.area.t + 12.0 * k, x + 0.5 * k, bar.area.b - 12.0 * k), 0xffffff, 0.14);
        }
        for (b, a) in &bar.items {
            let (mid, over) = (a.mid(), ed.hover == Some(*b));
            let around = |d: f32| Area::new(mid.x, mid.y, mid.x, mid.y).grow(d * k);
            let on = matches!(b, Btn::Tool(t) if ed.tool == Some(*t));
            if on || *b == Btn::Done {
                self.pill(a.grow(-k), 7.0 * k, if on { CHOSEN } else { ACCENT }, if over && !on { 0.85 } else { 1.0 });
            } else if over && !matches!(b, Btn::Color(_)) {
                self.pill(a.grow(-k), 7.0 * k, 0xffffff, 0.12);
            }
            match b {
                Btn::Color(i) => {
                    self.pill(around(if over { 8.5 } else { 7.5 }), 4.0 * k, COLORS[*i], 1.0);
                    self.ring(around(if over { 8.5 } else { 7.5 }), 4.0 * k, 0xffffff, 0.25, k); // чёрный виден и на тёмной панели
                    if ed.color == *i {
                        self.ring(around(11.0), 6.5 * k, 0xffffff, 1.0, 2.0 * k);
                    }
                }
                Btn::Size(i) => self.pill(around([2.5, 4.5, 7.0][*i]), 7.0 * k, TEXT, if ed.size == *i { 1.0 } else { 0.38 }),
                _ => {
                    let off = (*b == Btn::Undo && !ed.can_undo()) || (*b == Btn::Redo && !ed.can_redo());
                    self.icon(*b, mid, off, k)?;
                }
            }
        }
        if let Some(b) = ed.hover {
            if let Some((_, a)) = bar.items.iter().find(|(x, _)| *x == b) {
                let y = if bar.area.t > 44.0 * k { bar.area.t - 22.0 * k } else { bar.area.b + 22.0 * k };
                return self.label(b.tip(), pt(a.mid().x.clamp(100.0 * k, ed.w - 100.0 * k), y), 12.5);
            }
        }
        Ok(())
    }

    fn icon(&self, b: Btn, mid: Pt, off: bool, k: f32) -> windows::core::Result<()> {
        let doc = self.icons.borrow().get(&(b, off)).cloned();
        let doc = match doc {
            Some(d) => d,
            None => {
                let svg = format!(
                    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="{}" fill="none" stroke="{}" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/></svg>"##,
                    icon_path(b),
                    if off { "#5c5c63" } else if b == Btn::Done { "#1c0d04" } else { "#f5f5f7" }
                );
                let stream = unsafe { SHCreateMemStream(Some(svg.as_bytes())) }.ok_or_else(windows::core::Error::empty)?;
                let d = unsafe { self.ctx.CreateSvgDocument(&stream, D2D_SIZE_F { width: 24.0, height: 24.0 }) }?;
                self.icons.borrow_mut().insert((b, off), d.clone());
                d
            }
        };
        let z = 19.0 / 24.0 * k; // значок 19 px в кнопке 34
        unsafe {
            self.ctx.SetTransform(&Matrix3x2 { M11: z, M12: 0.0, M21: 0.0, M22: z, M31: mid.x - 12.0 * z, M32: mid.y - 12.0 * z });
            self.ctx.DrawSvgDocument(&doc);
            self.ctx.SetTransform(&Matrix3x2::identity());
        }
        Ok(())
    }
}

/// Значки lucide, 24×24, одним контуром - как в окне программы (src/lib/icons.ts)
fn icon_path(b: Btn) -> &'static str {
    match b {
        Btn::Tool(Tool::Pen) => "M21.17 6.81a2.83 2.83 0 0 0-4-4L3.84 16.17a2 2 0 0 0-.5.83l-1.32 4.35a.5.5 0 0 0 .62.62l4.35-1.32a2 2 0 0 0 .83-.5zM15 5l 4 4",
        Btn::Tool(Tool::Marker) => "M9 11l-6 6v3h9l3-3M22 12l-4.6 4.6a2 2 0 0 1-2.8 0l-5.2-5.2a2 2 0 0 1 0-2.8L14 4",
        Btn::Tool(Tool::Arrow) => "M7 7h10v10M7 17L17 7",
        Btn::Tool(Tool::Box) => "M5 3h14a2 2 0 0 1 2 2v14a2 2 0 0 1 -2 2h-14a2 2 0 0 1 -2 -2v-14a2 2 0 0 1 2 -2z",
        Btn::Tool(Tool::Oval) => "M2 12a10 10 0 1 0 20 0a10 10 0 1 0 -20 0",
        Btn::Tool(Tool::Text) => "M12 4v16M4 7V5a1 1 0 0 1 1-1h14a1 1 0 0 1 1 1v2M9 20h6",
        Btn::Tool(Tool::Blur) => "M5 3h14a2 2 0 0 1 2 2v14a2 2 0 0 1 -2 2h-14a2 2 0 0 1 -2 -2v-14a2 2 0 0 1 2 -2zM3 9h18M3 15h18M9 3v18M15 3v18",
        Btn::Undo => "M9 14L4 9l5-5M4 9h10.5a5.5 5.5 0 0 1 5.5 5.5 5.5 5.5 0 0 1-5.5 5.5H11",
        Btn::Redo => "M15 14l 5-5-5-5M20 9H9.5A5.5 5.5 0 0 0 4 14.5 5.5 5.5 0 0 0 9.5 20H13",
        Btn::Done => "M20 6L9 17l-5-5",
        Btn::Close => "M18 6L6 18M6 6l 12 12",
        Btn::Color(_) | Btn::Size(_) => "", // их рисует сама панель
    }
}

fn color(rgb: u32, a: f32) -> D2D1_COLOR_F {
    let c = |shift: u32| (rgb >> shift & 255) as f32 / 255.0;
    D2D1_COLOR_F { r: c(16), g: c(8), b: c(0), a }
}

fn upload(ctx: &ID2D1DeviceContext5, f: &Frame) -> windows::core::Result<ID2D1Bitmap1> {
    let size = D2D_SIZE_U { width: f.width, height: f.height };
    let props = bitmap_props(DXGI_FORMAT_R8G8B8A8_UNORM, false, D2D1_BITMAP_OPTIONS_NONE);
    unsafe { ctx.CreateBitmap(size, Some(f.rgba.as_ptr() as _), f.width * 4, &props) }
}


#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};

    /// Придуманный экран: светлое окно с текстом на тёмном столе. Настоящий экран человека тестам не нужен
    fn screen(gpu: &Gpu, w: u32, h: u32, k: f32) -> Frame {
        let plain = Frame { width: w, height: h, rgba: (0..w * h).flat_map(|i| [24, (30 + i / w * 40 / h) as u8, 58, 255]).collect() };
        let c = Canvas::new(gpu, plain, k).unwrap();
        c.shoot(Area::new(0.0, 0.0, w as f32, h as f32), || {
            c.pill(Area::new(120.0 * k, 90.0 * k, w as f32 - 160.0 * k, h as f32 - 130.0 * k), 10.0 * k, 0xf6f6f8, 1.0);
            for i in 0..12 {
                c.text(pt(160.0 * k, (120.0 + 34.0 * i as f32) * k), "Счёт № 4817 от 12 декабря — секретный ключ sk-1234-abcd", 17.0 * k, 0x26262b, false)?;
            }
            Ok(())
        })
        .unwrap()
    }

    fn save(name: &str, f: &Frame) {
        if let Ok(dir) = std::env::var("SHOT_DIR") {
            shot::write_png(&PathBuf::from(dir).join(name), f).unwrap();
        }
    }

    fn seen(c: &Canvas, ed: &Editor) -> Frame {
        c.shoot(Area::new(0.0, 0.0, ed.w, ed.h), || c.scene(ed)).unwrap()
    }

    fn drag(ed: &mut Editor, path: &[(f32, f32)]) {
        ed.down(pt(path[0].0, path[0].1), false);
        path[1..].iter().for_each(|p| {
            ed.moved(pt(p.0, p.1), false);
        });
        ed.up();
    }

    // Рисует в память; с SHOT_DIR - ещё и PNG, посмотреть глазами
    #[test]
    fn draws_marks_and_bar() {
        let gpu = Gpu::new().unwrap();
        for k in [1.0f32, 1.5] {
            let (w, h) = ((1280.0 * k) as u32, (800.0 * k) as u32);
            let c = Canvas::new(&gpu, screen(&gpu, w, h, k), k).unwrap();
            let mut ed = Editor::new(w, h, k);
            let at = |x: f32, y: f32| (x * k, y * k);
            save(&format!("snip-{k}-1-start.png"), &seen(&c, &ed));

            ed.down(pt(140.0 * k, 110.0 * k), false);
            ed.moved(pt(980.0 * k, 560.0 * k), false);
            save(&format!("snip-{k}-2-select.png"), &seen(&c, &ed));
            ed.up();
            // без пометок - ровно пиксели экрана
            let plain = c.picture(&ed).unwrap();
            assert_eq!(plain, crop(&c.frame, ed.sel.unwrap()));

            let steps: [(Tool, usize, &[(f32, f32)]); 6] = [
                (Tool::Pen, 0, &[(200.0, 480.0), (230.0, 440.0), (260.0, 500.0), (300.0, 440.0), (340.0, 500.0), (380.0, 450.0)]),
                (Tool::Marker, 2, &[(165.0, 166.0), (300.0, 166.0), (420.0, 167.0)]),
                (Tool::Arrow, 0, &[(820.0, 440.0), (650.0, 270.0)]),
                (Tool::Box, 4, &[(480.0, 290.0), (640.0, 330.0)]),
                (Tool::Oval, 3, &[(700.0, 440.0), (860.0, 530.0)]),
                (Tool::Blur, 0, &[(425.0, 185.0), (700.0, 248.0)]),
            ];
            for (tool, color, path) in steps {
                ed.tool = Some(tool);
                ed.color = color;
                drag(&mut ed, &path.iter().map(|p| at(p.0, p.1)).collect::<Vec<_>>());
            }
            ed.key(Key::Pick(Tool::Text));
            ed.color = 0;
            ed.down(pt(420.0 * k, 470.0 * k), false);
            "Вот здесь 👀".chars().for_each(|c| {
                ed.typed(c);
            });
            let bar = ed.bar().unwrap();
            ed.moved(bar.items[6].1.mid(), false);
            save(&format!("snip-{k}-3-marks.png"), &seen(&c, &ed));

            ed.key(Key::Enter { shift: false });
            assert_eq!(ed.marks.len(), 7);
            let pic = c.picture(&ed).unwrap();
            save(&format!("snip-{k}-4-picture.png"), &pic);
            let s = ed.sel.unwrap();
            assert_eq!((pic.width as f32, pic.height as f32), (s.w(), s.h()));
            assert!(pic.rgba.chunks_exact(4).all(|p| p[3] == 255), "картинка должна быть непрозрачной");
            // там, где не рисовали, пиксели не изменились (полоса сверху выделения)
            let top = 20 * pic.width as usize * 4;
            assert_eq!(pic.rgba[..top], plain.rgba[..top]);
            assert_ne!(pic, plain);
            // стрелка: её цвет - ровно тот, что выбран
            let (x, y) = ((735.0 * k - s.l) as usize, (355.0 * k - s.t) as usize);
            assert_eq!(pic.rgba[(y * pic.width as usize + x) * 4..][..3], [0xff, 0x3b, 0x30]);
        }
    }

    // Узкий монитор с крупным масштабом: панель мельче, но вся на экране. С SHOT_DIR - PNG
    #[test]
    fn draws_the_bar_on_a_narrow_monitor() {
        let (gpu, w, h, k) = (Gpu::new().unwrap(), 1080, 1920, 1.75);
        let c = Canvas::new(&gpu, screen(&gpu, w, h, k), k).unwrap();
        let mut ed = Editor::new(w, h, k);
        drag(&mut ed, &[(300.0, 400.0), (900.0, 1100.0)]);
        let f = seen(&c, &ed);
        save("snip-narrow.png", &f);
        let done = ed.bar().unwrap().items.iter().find(|(b, _)| *b == Btn::Done).unwrap().1;
        let (x, y) = ((done.l + 6.0) as usize, done.mid().y as usize);
        assert_eq!(f.rgba[(y * w as usize + x) * 4..][..3], [0xff, 0x6a, 0x2b], "«Готово» на экране");
    }

    // Весь путь с настоящими окнами, но невидимыми: фокус не забирают, на экране ничего нет. Щелчки - сообщениями окну.
    // Снимает экран этого компьютера, поэтому вручную: cargo test real_area -- --ignored --nocapture
    #[test]
    #[ignore]
    fn real_area_session() {
        let copies: Arc<Mutex<Vec<Frame>>> = Arc::default();
        let put = copies.clone();
        let mut ask = Ask {
            to: ShotTo::Both,
            copy: Box::new(move |f| {
                // медленный буфер обмена: экран и кнопка освобождаются, не дожидаясь его
                let t = Instant::now();
                while OPEN.load(Ordering::SeqCst) {
                    assert!(t.elapsed().as_secs() < 5, "окна ждут буфер обмена");
                    thread::sleep(Duration::from_millis(1));
                }
                let mut put = put.lock().unwrap();
                put.push(f);
                put.len() != 4 // четвёртый раз буфер обмена «занят»
            }),
            done: Box::new(|_, _, _| {}),
            fail: Box::new(|_| {}),
        };
        let post = |h: HWND, msg: u32, wp: usize, x: i32, y: i32| unsafe { PostMessageW(Some(h), msg, WPARAM(wp), LPARAM((y << 16 | x) as isize)).unwrap() };
        let run = |ask: &Ask, marks: bool, last: u32| {
            let t = Instant::now();
            let end = session(ask, Opened::take().unwrap(), true, |windows| {
                println!("окна готовы за {:?}", t.elapsed());
                // не «фокус не сменился»: человек в это время работает и сам переключает окна
                assert!(!windows.contains(&unsafe { GetForegroundWindow() }), "фокус забрало окно теста");
                let h = *windows.last().unwrap();
                post(h, WM_LBUTTONDOWN, 1, 300, 300);
                post(h, WM_MOUSEMOVE, 1, 600, 450);
                post(h, WM_MOUSEMOVE, 1, 899, 699);
                post(h, WM_LBUTTONUP, 0, 899, 699);
                if marks {
                    post(h, WM_KEYDOWN, VK_R.0 as usize, 0, 0);
                    post(h, WM_LBUTTONDOWN, 1, 400, 400);
                    post(h, WM_MOUSEMOVE, 1, 700, 600);
                    post(h, WM_LBUTTONUP, 0, 700, 600);
                }
                post(h, last, VK_RETURN.0 as usize, 0, 0);
            })
            .unwrap();
            println!("весь сеанс - {:?}", t.elapsed());
            end
        };
        let picture = |ask: &Ask, marks: bool| match run(ask, marks, WM_KEYDOWN) {
            End::Picture { m, frame, to, there } => (m, frame, left(to, there)),
            _ => panic!("Enter - это «Готово»"),
        };
        let (first, second) = (picture(&ask, false), picture(&ask, true));
        ask.to = ShotTo::Clipboard;
        let third = picture(&ask, false);
        assert_eq!(copies.lock().unwrap().len(), 3, "выделили - сразу в буфер обмена, по разу");
        assert_eq!(picture(&ask, false).2, Some(ShotTo::Clipboard), "положить не вышло - «Готово» кладёт ещё раз");
        // режим экрана сменился, окно закрыли - это не одно и то же
        assert!(matches!(run(&ask, false, WM_DISPLAYCHANGE), End::Mode { untouched: false }));
        assert!(matches!(run(&ask, false, WM_CLOSE), End::Cancel));
        assert_eq!((first.1.width, first.1.height), (600, 400));
        assert_eq!(first.2, Some(ShotTo::File), "та же картинка уже в буфере обмена - остался файл");
        assert_eq!(third.2, None, "только в буфер, и она уже там - второй раз не класть");
        assert_eq!(second.2, Some(ShotTo::Both), "с пометкой - новая картинка, в буфер ещё раз");
        assert_eq!(second.1.rgba[(100 * 600 + 200) * 4..][..3], [0xff, 0x3b, 0x30], "верхняя сторона рамки");
    }
}
