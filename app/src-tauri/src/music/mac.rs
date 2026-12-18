// ================================================ // СВЕТОМУЗЫКА: macOS
// Звук компьютера - Core Audio taps (macOS 14.2+): «прослушка» общего звука всех программ (CATapDescription, стерео)
// внутри своего скрытого составного устройства (aggregate device). Звук приходит в блок IOProc в очередь GCD, там
// сводится в моно и кладётся в Tap.
//
// В составном устройстве - только прослушка, без устройства вывода: с ним macOS включила бы и его вход, и у AirPods
// включился бы микрофон, а звук в них стал бы плохим (так же делает MiniMeters).
//
// Разрешение - «Запись системного аудио»: только звук, без экрана. macOS спрашивает его сама при первом запуске такого
// устройства и показывает в окне текст NSAudioCaptureUsageDescription из Info.plist. Отказали - звук приходит тишиной,
// ошибки нет; узнать заранее можно только закрытой функцией TCC (TCCAccessPreflight через dlopen/dlsym, как размытие
// окна в main.rs): пропадёт - просто не узнаем, лента будет тёмной.
// До этого (сборка 0.18.0 до выпуска) звук брался из ScreenCaptureKit: тот же звук, но разрешение на запись экрана,
// и macOS пугала окном «обойти системный выбор окна и записывать экран и звук» - и повторяла его раз в месяц.
use super::Tap;
use block2::RcBlock;
use dispatch2::{DispatchQueue, DispatchRetained};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::AnyThread;
use objc2_core_audio::{
    kAudioAggregateDeviceIsPrivateKey, kAudioAggregateDeviceNameKey, kAudioAggregateDeviceTapAutoStartKey,
    kAudioAggregateDeviceTapListKey, kAudioAggregateDeviceUIDKey, kAudioDevicePropertyDeviceIsRunningSomewhere,
    kAudioHardwarePropertyDefaultOutputDevice, kAudioObjectPropertyElementMain, kAudioObjectPropertyScopeGlobal,
    kAudioObjectSystemObject, kAudioSubTapDriftCompensationKey, kAudioSubTapUIDKey, kAudioTapPropertyFormat,
    AudioDeviceCreateIOProcIDWithBlock, AudioDeviceDestroyIOProcID, AudioDeviceIOProcID, AudioDeviceStart, AudioDeviceStop,
    AudioHardwareCreateAggregateDevice, AudioHardwareCreateProcessTap, AudioHardwareDestroyAggregateDevice,
    AudioHardwareDestroyProcessTap, AudioObjectGetPropertyData, AudioObjectID, AudioObjectPropertyAddress, CATapDescription,
    CATapMuteBehavior,
};
use objc2_core_audio_types::{kAudioFormatFlagIsFloat, AudioBuffer, AudioBufferList, AudioStreamBasicDescription, AudioTimeStamp};
use objc2_core_foundation::{CFDictionary, CFRetained, CFString};
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSString, NSUUID};
use std::ffi::{c_char, c_int, c_void, CStr};
use std::ptr::{null, NonNull};
use std::sync::{Arc, OnceLock};

const NO_PERMISSION: &str = "нет разрешения на запись системного аудио. Системные настройки → Конфиденциальность \
    и безопасность → Запись экрана и системного аудио → «Только запись системного аудио»: включи StreamDeck";

// ================================================ // ПОТОК ЗВУКА
/// Звук забирается, пока жив этот объект. Поля по порядку создания: Drop разбирает то, что успели собрать
pub struct Capture {
    tap: AudioObjectID,     // прослушка; 0 - нет
    device: AudioObjectID,  // составное устройство с ней; 0 - нет
    io: AudioDeviceIOProcID, // блок, который получает звук; None - нет
    running: bool,
    asked: Option<bool>, // разрешение при запуске: None - ещё не спрашивали (или не узнать)
    _block: Option<RcBlock<dyn Fn(NonNull<AudioTimeStamp>, NonNull<AudioBufferList>, NonNull<AudioTimeStamp>, NonNull<AudioBufferList>, NonNull<AudioTimeStamp>)>>,
    _queue: Option<DispatchRetained<DispatchQueue>>,
}

impl Drop for Capture {
    fn drop(&mut self) {
        unsafe {
            if self.running {
                AudioDeviceStop(self.device, self.io);
            }
            if self.io.is_some() {
                AudioDeviceDestroyIOProcID(self.device, self.io); // после неё блок больше не позовут
            }
            if self.device != 0 {
                AudioHardwareDestroyAggregateDevice(self.device);
            }
            if self.tap != 0 {
                AudioHardwareDestroyProcessTap(self.tap);
            }
        }
    }
}

impl Capture {
    /// Пора собрать заново: запускали, ещё не спросив разрешения, а теперь его дали (macOS спросила при запуске).
    /// Начатое до ответа могло так и остаться тишиной
    pub fn stale(&self) -> bool {
        self.asked.is_none() && allowed() == Some(true)
    }
}

/// Начать забирать звук системы в tap
pub fn start(tap: Arc<Tap>) -> Result<Capture, String> {
    let asked = allowed();
    if asked == Some(false) {
        return Err(NO_PERMISSION.into());
    }
    let mut c = Capture { tap: 0, device: 0, io: None, running: false, asked, _block: None, _queue: None };
    unsafe {
        // прослушка всех программ сразу, свёрнутая в стерео; остальным программам она не видна и звук не глушит
        let desc = CATapDescription::initStereoGlobalTapButExcludeProcesses(CATapDescription::alloc(), &NSArray::new());
        desc.setName(&NSString::from_str("StreamDeck: светомузыка"));
        desc.setPrivate(true);
        desc.setMuteBehavior(CATapMuteBehavior::Unmuted);
        check(AudioHardwareCreateProcessTap(Some(&desc), &mut c.tap), "прослушку звука")?;
        let format: AudioStreamBasicDescription = property(c.tap, kAudioTapPropertyFormat).ok_or("macOS не сказала, в каком виде звук")?;
        if format.mFormatFlags & kAudioFormatFlagIsFloat == 0 || format.mBitsPerChannel != 32 {
            return Err(format!("звук пришёл не в float32 (флаги {:#x}, {} бит)", format.mFormatFlags, format.mBitsPerChannel));
        }
        let rate = format.mSampleRate as f32;

        // составное устройство только с прослушкой. Его UID - новый каждый раз: устройство с тем же UID уже могло остаться
        // от упавшей программы, и macOS отказала бы
        let key = |k: &CStr| NSString::from_str(k.to_str().unwrap_or_default());
        let (tap_uid, yes, no) = (desc.UUID().UUIDString(), NSNumber::new_bool(true), NSNumber::new_bool(false));
        let sub = NSDictionary::<NSString, AnyObject>::from_slices(
            &[&*key(kAudioSubTapUIDKey), &*key(kAudioSubTapDriftCompensationKey)],
            &[&tap_uid, &yes],
        );
        let taps = NSArray::from_slice(&[&*sub]);
        let (name, uid) = (NSString::from_str("StreamDeck: светомузыка"), NSUUID::new().UUIDString());
        let props = NSDictionary::<NSString, AnyObject>::from_slices(
            &[
                &*key(kAudioAggregateDeviceNameKey),
                &*key(kAudioAggregateDeviceUIDKey),
                &*key(kAudioAggregateDeviceIsPrivateKey),
                &*key(kAudioAggregateDeviceTapAutoStartKey),
                &*key(kAudioAggregateDeviceTapListKey),
            ],
            &[&name, &uid, &yes, &no, &taps],
        );
        // NSDictionary и CFDictionary - одно и то же (toll-free bridging)
        let cf = &*(Retained::as_ptr(&props) as *const CFDictionary);
        check(AudioHardwareCreateAggregateDevice(cf, NonNull::from(&mut c.device)), "устройство для прослушки")?;

        let queue = DispatchQueue::new("local.streamdeck.music", None);
        let block = RcBlock::new(
            move |_now: NonNull<AudioTimeStamp>,
                  input: NonNull<AudioBufferList>,
                  _at: NonNull<AudioTimeStamp>,
                  _out: NonNull<AudioBufferList>,
                  _out_at: NonNull<AudioTimeStamp>| { read_audio(input, rate, &tap) },
        );
        let ptr = RcBlock::as_ptr(&block);
        check(AudioDeviceCreateIOProcIDWithBlock(NonNull::from(&mut c.io), c.device, Some(&queue), ptr), "приём звука")?;
        c._block = Some(block);
        c._queue = Some(queue);
        check(AudioDeviceStart(c.device, c.io), "запуск прослушки")?;
        c.running = true;
    }
    Ok(c)
}

fn check(status: i32, what: &str) -> Result<(), String> {
    match status {
        0 => Ok(()),
        s => Err(format!("macOS не дала создать {what} (код {s})")),
    }
}

/// Звук из блока -> моно в tap. Каналы - и вперемешку в одном буфере, и по буферу на канал: берётся среднее всех
fn read_audio(input: NonNull<AudioBufferList>, rate: f32, tap: &Tap) {
    let list = unsafe { input.as_ref() };
    // AudioBufferList - число буферов и массив за ним (в типе объявлен на один элемент)
    let raw: &[AudioBuffer] = unsafe { std::slice::from_raw_parts(list.mBuffers.as_ptr(), list.mNumberBuffers as usize) };
    let bufs: Vec<(&[f32], usize)> = raw
        .iter()
        .filter(|b| !b.mData.is_null() && b.mNumberChannels > 0)
        .map(|b| (unsafe { std::slice::from_raw_parts(b.mData as *const f32, b.mDataByteSize as usize / 4) }, b.mNumberChannels as usize))
        .collect();
    let channels: usize = bufs.iter().map(|(_, ch)| ch).sum();
    let Some(frames) = bufs.iter().map(|(data, ch)| data.len() / ch).min() else { return };
    if channels == 0 || frames == 0 {
        return;
    }
    let mono: Vec<f32> = (0..frames)
        .map(|f| bufs.iter().map(|(data, ch)| data[f * ch..(f + 1) * ch].iter().sum::<f32>()).sum::<f32>() / channels as f32)
        .collect();
    tap.push(&mono, rate);
}

// ================================================ // РАЗРЕШЕНИЕ
#[link(name = "System")]
extern "C" {
    fn dlopen(path: *const c_char, mode: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
}
const RTLD_LAZY: c_int = 1;

/// Разрешение «Запись системного аудио»: Some(true) - есть, Some(false) - отказали, None - ещё не спрашивали или не узнать
fn allowed() -> Option<bool> {
    // TCCAccessPreflight(CFStringRef service, CFDictionaryRef options): 0 - можно, 1 - нельзя, 2 - не спрашивали
    type Preflight = unsafe extern "C" fn(*const c_void, *const c_void) -> isize;
    static PREFLIGHT: OnceLock<Option<Preflight>> = OnceLock::new();
    let f = (*PREFLIGHT.get_or_init(|| unsafe {
        let lib = dlopen(c"/System/Library/PrivateFrameworks/TCC.framework/Versions/A/TCC".as_ptr(), RTLD_LAZY);
        let f = if lib.is_null() { null::<c_void>() as *mut c_void } else { dlsym(lib, c"TCCAccessPreflight".as_ptr()) };
        (!f.is_null()).then(|| std::mem::transmute::<*mut c_void, Preflight>(f))
    }))?;
    let service = CFString::from_static_str("kTCCServiceAudioCapture");
    match unsafe { f(CFRetained::as_ptr(&service).as_ptr() as *const c_void, null()) } {
        0 => Some(true),
        1 => Some(false),
        _ => None,
    }
}

// ================================================ // ИГРАЕТ ЛИ ЧТО-НИБУДЬ
// Устройство вывода по умолчанию «работает» - его открыла какая-то программа и играет (или держит открытым). Разрешений не нужно
/// Свойство объекта CoreAudio. T - простые данные (число, структура из чисел): нули - допустимое значение
fn property<T: Copy>(id: AudioObjectID, selector: u32) -> Option<T> {
    let address = AudioObjectPropertyAddress {
        mSelector: selector,
        mScope: kAudioObjectPropertyScopeGlobal,
        mElement: kAudioObjectPropertyElementMain,
    };
    let mut value: T = unsafe { std::mem::zeroed() };
    let mut size = size_of::<T>() as u32;
    let status = unsafe {
        AudioObjectGetPropertyData(id, NonNull::from(&address), 0, null(), NonNull::from(&mut size), NonNull::from(&mut value).cast())
    };
    (status == 0 && size as usize == size_of::<T>()).then_some(value)
}

/// Устройство вывода звука сейчас работает. Не узнать - считаем, что да: лучше слушать зря, чем не светиться
pub fn output_running() -> bool {
    match property::<AudioObjectID>(kAudioObjectSystemObject as AudioObjectID, kAudioHardwarePropertyDefaultOutputDevice) {
        Some(device) if device != 0 => property::<u32>(device, kAudioDevicePropertyDeviceIsRunningSomewhere).is_none_or(|on| on != 0),
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Без разрешений: CoreAudio отвечает всегда (что играет - не важно, лишь бы не упало), TCC - тоже
    #[test]
    fn output_and_permission() {
        let _ = output_running();
        let dev = property::<AudioObjectID>(kAudioObjectSystemObject as AudioObjectID, kAudioHardwarePropertyDefaultOutputDevice);
        assert!(dev.is_some_and(|d| d != 0), "у Mac есть устройство вывода по умолчанию");
        println!("разрешение на запись системного аудио: {:?}", allowed());
    }

    // Настоящий звук этого Mac: cargo test real_music -- --ignored --nocapture. Включи музыку: в ответ - кадры.
    // Разрешение «Запись системного аудио» спросят у того, кто запускает (терминала или VS Code)
    #[test]
    #[ignore]
    fn real_music() {
        let tap = Tap::new();
        let _capture = start(tap.clone()).expect("прослушка звука");
        let mut an = super::super::Analyzer::new();
        let mut buf = vec![];
        let look = crate::config::MusicLook::default();
        for _ in 0..80 {
            std::thread::sleep(std::time::Duration::from_millis(25));
            let rate = tap.latest(&mut buf);
            let frame = an.frame(&buf, rate, 0.025, &look);
            println!("{rate} Hz, {:?}", frame.map(|f| f.map(|c| format!("{c:06x}"))));
        }
        assert!(tap.flowing().is_some(), "звук от системы не пришёл");
    }
}
