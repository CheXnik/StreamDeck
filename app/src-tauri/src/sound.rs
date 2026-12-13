// ================================================ // ЗВУК
// Проиграть звуковой файл (WAV, MP3) - щелчок скриншота. Средствами самой системы, без библиотек:
// Windows - MCI (winmm.dll), macOS - afplay (есть в каждой macOS, как open). Играет в своём потоке,
// действия и окно его не ждут.
use std::path::Path;

/// Начать проигрывание. Ошибка - если файла нет или система его не открыла
pub fn play(path: &str) -> Result<(), String> {
    let p = Path::new(path.trim());
    if !p.is_file() {
        return Err(format!("нет файла {}", p.display()));
    }
    os_play(p)
}

#[cfg(windows)]
fn os_play(p: &Path) -> Result<(), String> {
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::mpsc;
    use std::time::Duration;
    use windows::core::HSTRING;
    use windows::Win32::Media::Multimedia::{mciGetErrorStringW, mciSendStringW};

    // у каждого проигрывания своё имя устройства MCI: звуки могут накладываться
    static N: AtomicU32 = AtomicU32::new(0);
    let alias = format!("streamdeck_sound_{}", N.fetch_add(1, Ordering::Relaxed));
    let path = p.display().to_string();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let send = |cmd: String| unsafe { mciSendStringW(&HSTRING::from(cmd), None, None) };
        // тип устройства MCI выбирает сам по расширению: .wav - waveaudio, .mp3 - mpegvideo
        let err = send(format!("open \"{path}\" alias {alias}"));
        let _ = tx.send(err);
        if err == 0 {
            send(format!("play {alias} wait")); // ждём конца звука - здесь, в своём потоке
            send(format!("close {alias}"));
        }
    });
    match rx.recv_timeout(Duration::from_secs(3)) {
        Ok(0) => Ok(()),
        Ok(code) => {
            let mut buf = [0u16; 256];
            let text = if unsafe { mciGetErrorStringW(code, &mut buf) }.as_bool() {
                String::from_utf16_lossy(&buf[..buf.iter().position(|&c| c == 0).unwrap_or(buf.len())])
            } else {
                format!("ошибка MCI {code}")
            };
            Err(format!("Windows не проигрывает {}: {text}", p.display()))
        }
        Err(_) => Err("звук не открылся за 3 секунды".into()),
    }
}

#[cfg(target_os = "macos")]
fn os_play(p: &Path) -> Result<(), String> {
    use std::process::{Command, Stdio};
    let mut child = Command::new("/usr/bin/afplay")
        .arg(p)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("afplay не запустился: {e}"))?;
    std::thread::spawn(move || {
        let _ = child.wait(); // дождаться, чтобы не копились завершённые процессы
    });
    Ok(())
}

#[cfg(not(any(windows, target_os = "macos")))]
fn os_play(_p: &Path) -> Result<(), String> {
    Err("звук пока умеют только Windows и macOS".into())
}

#[cfg(test)]
mod tests {
    #[test]
    fn missing_file_is_error() {
        assert!(super::play("нет-такого-звука-streamdeck.wav").unwrap_err().starts_with("нет файла"));
    }

    // Вручную, звук будет слышно: SOUND_FILE=путь cargo test plays_file -- --ignored
    #[test]
    #[ignore]
    fn plays_file() {
        super::play(&std::env::var("SOUND_FILE").expect("SOUND_FILE")).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(1500)); // дать доиграть
    }
}
