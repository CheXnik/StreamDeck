// ================================================ // СТЕКЛО НА WINDOWS
// Размытие того, что за прозрачным окном, с любой силой (ползунок «Размытие»). Штатный акрил (DWMWA_SYSTEMBACKDROP_TYPE)
// силу менять не даёт и гаснет, когда окно не в фокусе. Поэтому - слой Windows.UI.Composition под страницей: кисть
// «то, что за окном» (HostBackdropBrush), а поверх неё Gaussian blur из Direct2D с меняющимся радиусом.
// Рисует это сама система (DWM), программа только меняет число. Всё - на главном потоке: слой живёт в его очереди.
//
// В Windows выключены «Эффекты прозрачности» - система отдаёт вместо того, что за окном, черноту. Тогда панели сплошные
// (state() == "off"), а включат - окно узнаёт сразу (on_change).
use std::cell::{Cell, RefCell};
use windows::core::{IInspectable, Interface, Ref, Result, GUID, HSTRING, PCWSTR};
use windows::Foundation::{IPropertyValue, PropertyValue, TypedEventHandler};
use windows::Graphics::Effects::{IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectSource_Impl, IGraphicsEffect_Impl};
use windows::System::DispatcherQueueController;
use windows::Win32::Foundation::{E_BOUNDS, E_INVALIDARG, HWND};
use windows::Win32::Graphics::Direct2D::Common::D2D1_BORDER_MODE_HARD;
use windows::Win32::Graphics::Direct2D::{CLSID_D2D1GaussianBlur, D2D1_GAUSSIANBLUR_OPTIMIZATION_BALANCED};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_HOSTBACKDROPBRUSH};
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::System::WinRT::Graphics::Direct2D::{
    IGraphicsEffectD2D1Interop, IGraphicsEffectD2D1Interop_Impl, GRAPHICS_EFFECT_PROPERTY_MAPPING, GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT,
};
use windows::Win32::System::WinRT::{CreateDispatcherQueueController, DispatcherQueueOptions, DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::{CompositionEffectSourceParameter, CompositionPropertySet, Compositor, SpriteVisual, Visual};
use windows::UI::ViewManagement::UISettings;
use windows_collections::IIterable;
use windows_numerics::Vector2;

/// Сигма размытия, которое кисть «то, что за окном» даёт сама, px экрана: убрать его нельзя, можно только добавить.
/// Измерено по границе чёрного и белого под окном (Windows 11 26200, масштаб 150 %)
const BUILT_IN: f32 = 30.0;

struct Glass {
    hwnd: HWND,
    radius: Cell<u32>, // что попросило окно, px страницы
    target: DesktopWindowTarget, // место под страницей; в нём layer или ничего
    layer: SpriteVisual,
    blur: CompositionPropertySet, // здесь живёт радиус: поменял число - система перерисовала
}

/// Одно на всю программу, окна приходят и уходят: вторую очередь в том же потоке система не даст
struct Shared {
    settings: UISettings, // сообщает о смене «Эффектов прозрачности», пока жив
    _queue: DispatcherQueueController,
}

thread_local! {
    static GLASS: RefCell<Option<Glass>> = const { RefCell::new(None) };
    static SHARED: RefCell<Option<Shared>> = const { RefCell::new(None) };
}

/// Создать слой для окна; уже есть - ничего не делать. Windows 10 не умеет - вернёт ошибку. on_change - переключили
/// «Эффекты прозрачности»: новое состояние, как у state(); приходит из чужого потока
pub fn start(hwnd: HWND, radius: u32, on_change: impl Fn(&'static str) + Send + 'static) -> Result<()> {
    if GLASS.with_borrow(|g| g.as_ref().is_some_and(|g| g.hwnd == hwnd)) {
        return Ok(());
    }
    if SHARED.with_borrow(|s| s.is_none()) {
        SHARED.set(Some(share(on_change)?));
    }
    GLASS.set(Some(create(hwnd)?));
    set_blur(radius)
}

/// Окно уничтожено - слой тоже
pub fn stop() {
    GLASS.set(None);
}

/// "native" - сквозь окно видно; "off" - в Windows выключены «Эффекты прозрачности»; "" - слоя нет
pub fn state() -> &'static str {
    if GLASS.with_borrow(|g| g.is_none()) {
        return "";
    }
    SHARED.with_borrow(|s| s.as_ref().map_or("", |s| word(&s.settings)))
}

fn word(settings: &UISettings) -> &'static str {
    if settings.AdvancedEffectsEnabled().unwrap_or(false) { "native" } else { "off" }
}

/// Сила размытия за окном, px страницы. 0 - слоя нет вовсе: видно чётко, и системе нечего считать.
/// Слабее BUILT_IN система не умеет: меньшие значения, кроме нуля, дают его
pub fn set_blur(radius: u32) -> Result<()> {
    GLASS.with_borrow(|g| {
        let g = g.as_ref().ok_or(windows::core::Error::from(E_INVALIDARG))?;
        g.radius.set(radius);
        if radius == 0 {
            return g.target.SetRoot(None::<&Visual>);
        }
        let want = radius as f32 * unsafe { GetDpiForWindow(g.hwnd) } as f32 / 96.0; // слой - в пикселях экрана
        // размытия складываются как корень из суммы квадратов: добавить столько, чтобы вместе со встроенным вышло want
        let extra = (want * want - BUILT_IN * BUILT_IN).max(0.0).sqrt();
        g.blur.InsertScalar(&HSTRING::from("Blur.BlurAmount"), extra)?;
        g.target.SetRoot(&g.layer)
    })
}

/// Окно перетащили на монитор с другим масштабом: та же сила в новых пикселях экрана
pub fn rescale() {
    if let Some(radius) = GLASS.with_borrow(|g| g.as_ref().map(|g| g.radius.get())) {
        let _ = set_blur(radius);
    }
}

fn share(on_change: impl Fn(&'static str) + Send + 'static) -> Result<Shared> {
    let options = DispatcherQueueOptions {
        dwSize: size_of::<DispatcherQueueOptions>() as u32,
        threadType: DQTYPE_THREAD_CURRENT,
        apartmentType: DQTAT_COM_NONE,
    };
    let queue = unsafe { CreateDispatcherQueueController(options)? };
    let settings = UISettings::new()?;
    settings.AdvancedEffectsEnabledChanged(&TypedEventHandler::new(move |s: Ref<UISettings>, _: Ref<IInspectable>| {
        if let Some(s) = s.as_ref() {
            on_change(word(s));
        }
        Ok(())
    }))?;
    Ok(Shared { settings, _queue: queue })
}

fn create(hwnd: HWND) -> Result<Glass> {
    unsafe {
        let on = windows::core::BOOL(1); // без этого кисть «то, что за окном» в обычных окнах пустая
        DwmSetWindowAttribute(hwnd, DWMWA_USE_HOSTBACKDROPBRUSH, (&raw const on).cast(), size_of_val(&on) as u32)?;

        let compositor = Compositor::new()?;
        let target = compositor.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(hwnd, false)?; // false - под страницей
        let source: IGraphicsEffectSource = CompositionEffectSourceParameter::Create(&HSTRING::from("behind"))?.cast()?;
        let effect: IGraphicsEffect = Blur { source }.into();
        let animatable: IIterable<HSTRING> = vec![HSTRING::from("Blur.BlurAmount")].into();
        let brush = compositor.CreateEffectFactoryWithProperties(&effect, &animatable)?.CreateBrush()?;
        brush.SetSourceParameter(&HSTRING::from("behind"), &compositor.CreateHostBackdropBrush()?)?;
        let layer = compositor.CreateSpriteVisual()?;
        layer.SetRelativeSizeAdjustment(Vector2 { X: 1.0, Y: 1.0 })?; // всегда во всё окно
        layer.SetBrush(&brush)?;
        Ok(Glass { hwnd, radius: Cell::new(0), target, layer, blur: brush.Properties()? })
    }
}

// Описание эффекта для системы: какой эффект Direct2D взять, с какими свойствами и над чем
#[windows_core::implement(IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectD2D1Interop)]
struct Blur {
    source: IGraphicsEffectSource,
}

impl IGraphicsEffectSource_Impl for Blur_Impl {}

impl IGraphicsEffect_Impl for Blur_Impl {
    fn Name(&self) -> Result<HSTRING> {
        Ok(HSTRING::from("Blur"))
    }
    fn SetName(&self, _: &HSTRING) -> Result<()> {
        Ok(())
    }
}

impl IGraphicsEffectD2D1Interop_Impl for Blur_Impl {
    fn GetEffectId(&self) -> Result<GUID> {
        Ok(CLSID_D2D1GaussianBlur)
    }
    fn GetNamedPropertyMapping(&self, name: &PCWSTR, index: *mut u32, mapping: *mut GRAPHICS_EFFECT_PROPERTY_MAPPING) -> Result<()> {
        if unsafe { name.to_string() }.ok().as_deref() != Some("BlurAmount") {
            return Err(E_INVALIDARG.into());
        }
        unsafe {
            *index = 0;
            *mapping = GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT;
        }
        Ok(())
    }
    fn GetPropertyCount(&self) -> Result<u32> {
        Ok(3)
    }
    fn GetProperty(&self, index: u32) -> Result<IPropertyValue> {
        match index {
            0 => PropertyValue::CreateSingle(0.0)?.cast(),
            1 => PropertyValue::CreateUInt32(D2D1_GAUSSIANBLUR_OPTIMIZATION_BALANCED.0 as u32)?.cast(),
            2 => PropertyValue::CreateUInt32(D2D1_BORDER_MODE_HARD.0 as u32)?.cast(), // у краёв окна не темнеет
            _ => Err(E_BOUNDS.into()),
        }
    }
    fn GetSource(&self, _: u32) -> Result<IGraphicsEffectSource> {
        Ok(self.source.clone())
    }
    fn GetSourceCount(&self) -> Result<u32> {
        Ok(1)
    }
}
