// ================================================ // ПРОШИВКА ПЛАТЫ ИЗ ПРОГРАММЫ
// Прошивка платы вложена в программу при сборке: scripts/firmware.ts собирает её PlatformIO, build.rs вкладывает
// образы (загрузчик, таблица разделов, boot_app0, сама прошивка) с их адресами во флеше.
//
// Прошивает программа сама, по тому же USB-порту, что и связь, - как `pio run -t upload` (espflash - то же, что esptool):
// поток платы отпускает порт, плата перезагружается в загрузчик чипа (он в ПЗУ, сломанной прошивкой не испортить),
// образы пишутся, плата перезагружается в новую прошивку, и поток платы подключается снова. Закрывать программу
// не нужно. Настройки платы (LittleFS) и связка Bluetooth (NVS) остаются: их разделы не трогаются.
use crate::state::FlashState;
use espflash::connection::{Connection, ResetAfterOperation, ResetBeforeOperation};
use espflash::flasher::Flasher;
use espflash::image_format::Segment;
use espflash::target::{Chip, ProgressCallbacks};
use serde::Serialize;
use ts_rs::TS;
use serialport::{FlowControl, SerialPortType};
use std::borrow::Cow;

mod bundled {
    include!(concat!(env!("OUT_DIR"), "/firmware.rs")); // BUILT, IMAGES - см. build.rs
}

const FW_ID_BYTES: usize = 8; // столько первых байт SHA-256 сборки плата шлёт в поле fw (FW_ID_BYTES в HostLink.h)

/// Прошивка, вложенная в программу, - для окна
#[derive(TS, Serialize, Clone, Debug)]
#[ts(export, rename = "Firmware")]
#[serde(rename_all = "camelCase")]
pub struct Bundled {
    pub fw: String, // сборка: как поле fw в state платы
    #[ts(type = "number")] // в JSON - обычное число, не bigint
    pub built: u64, // когда собрана, мс с 1970
    pub size: usize,
}

pub fn bundled() -> Option<Bundled> {
    let fw = bundled::IMAGES.iter().find_map(|(_, data)| app_hash(data))?;
    let size = bundled::IMAGES.iter().map(|(_, data)| data.len()).sum();
    Some(Bundled { fw, built: bundled::BUILT, size })
}

/// Сборка прошивки по её образу - начало SHA-256 файла firmware.elf, которое esptool вписывает в образ.
/// Плата шлёт то же самое в поле fw. Не образ программы (загрузчик, таблица разделов) - None
pub fn app_hash(image: &[u8]) -> Option<String> {
    const DESC: usize = 0x20; // описание программы (esp_app_desc_t): сразу за заголовками образа и первого сегмента
    const MAGIC: u32 = 0xABCD_5432; // ESP_APP_DESC_MAGIC_WORD
    const SHA: usize = DESC + 0x90; // app_elf_sha256 в esp_app_desc_t
    if image.len() < SHA + FW_ID_BYTES || image[0] != 0xE9 {
        return None; // 0xE9 - начало любого образа ESP
    }
    let magic = u32::from_le_bytes(image[DESC..DESC + 4].try_into().ok()?);
    (magic == MAGIC).then(|| image[SHA..SHA + FW_ID_BYTES].iter().map(|b| format!("{b:02x}")).collect())
}

/// Прошить плату на порту path вложенной прошивкой. report - как идут дела (окно показывает)
pub fn flash(path: &str, report: &mut dyn FnMut(FlashState)) -> Result<(), String> {
    if bundled::IMAGES.is_empty() {
        return Err("В эту сборку программы прошивка не вложена: собери программу через npm run build".into());
    }
    // По VID:PID порта espflash выбирает, как перевести чип в загрузчик (у USB Serial/JTAG - своя последовательность)
    let usb = serialport::available_ports()
        .unwrap_or_default()
        .into_iter()
        .find(|p| p.port_name == path)
        .and_then(|p| match p.port_type {
            SerialPortType::UsbPort(u) => Some(u),
            _ => None,
        })
        .ok_or_else(|| format!("Порт {path} пропал: подключи плату по USB. Если подключена, она спит - нажми любую её кнопку"))?;

    report(FlashState::step("Перевожу плату в режим прошивки…"));
    let serial = serialport::new(path, 115_200)
        .flow_control(FlowControl::None)
        .open_native()
        .map_err(|e| format!("Порт {path} не открывается: {e}. Если он открыт в мониторе порта - закрой монитор"))?;
    let conn = Connection::new(serial, usb, ResetAfterOperation::HardReset, ResetBeforeOperation::DefaultReset, 115_200);
    // загрузчик в ОЗУ (stub) - быстрее и со сжатием; verify - сверить записанное; skip - не писать то, что уже совпадает
    let mut flasher = Flasher::connect(conn, true, true, true, Some(Chip::Esp32c3), None)
        .map_err(|e| format!("Плата не перешла в режим прошивки: {e}"))?;

    let segments: Vec<Segment> = bundled::IMAGES.iter().map(|&(addr, data)| segment(addr, data)).collect();
    let mut progress = Progress::new(segments.iter().map(|s| s.data.len()).collect(), report);
    let written = flasher.write_bins_to_flash(&segments, &mut progress).map_err(|e| format!("Прошивка не записалась: {e}"));
    // Перезагрузить плату и после ошибки: если запись не началась, старая прошивка цела и запустится
    (progress.report)(FlashState::step("Перезагружаю плату…"));
    let reset = flasher.connection().reset_after(true, Chip::Esp32c3);
    written?;
    reset.map_err(|e| format!("Прошивка записана, но плата не перезагрузилась ({e}): переподключи её по USB"))
}

// Флеш пишется словами по 4 байта - образ дополняется 0xFF (так же делает espflash для одного образа)
fn segment(addr: u32, data: &[u8]) -> Segment<'_> {
    if data.len() % 4 == 0 {
        return Segment::new(addr, data);
    }
    let mut padded = data.to_vec();
    padded.resize(data.len().next_multiple_of(4), 0xFF);
    Segment { addr, data: Cow::Owned(padded) }
}

/// Общий ход записи всех образов в процентах: каждый образ весит по своему размеру. Образ, который на плате
/// уже такой же, espflash пропускает (finish без init) - его доля засчитывается сразу
struct Progress<'a> {
    sizes: Vec<usize>,
    done: usize,   // байт в уже законченных образах
    image: usize,  // какой образ пишется
    chunks: usize, // кусков в нём
    report: &'a mut dyn FnMut(FlashState),
}

impl<'a> Progress<'a> {
    fn new(sizes: Vec<usize>, report: &'a mut dyn FnMut(FlashState)) -> Self {
        Progress { sizes, done: 0, image: 0, chunks: 1, report }
    }

    fn percent(&self, chunk: usize) -> u8 {
        let total = self.sizes.iter().sum::<usize>().max(1);
        let current = self.sizes.get(self.image).map_or(0, |s| s * chunk.min(self.chunks) / self.chunks);
        ((self.done + current) * 100 / total).min(100) as u8
    }

    fn tell(&mut self, chunk: usize) {
        let pct = self.percent(chunk);
        (self.report)(FlashState { text: format!("Пишу прошивку: {pct} %"), pct: Some(pct) });
    }
}

impl ProgressCallbacks for Progress<'_> {
    fn init(&mut self, _addr: u32, chunks: usize) {
        self.chunks = chunks.max(1);
        self.tell(0);
    }

    fn update(&mut self, chunk: usize) {
        self.tell(chunk);
    }

    fn verifying(&mut self) {
        let pct = self.percent(self.chunks);
        (self.report)(FlashState { text: "Сверяю записанное…".into(), pct: Some(pct) });
    }

    fn finish(&mut self, _skipped: bool) {
        self.done += self.sizes.get(self.image).copied().unwrap_or(0);
        self.image += 1;
        self.chunks = 1;
        self.tell(0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Образ программы: заголовок 0xE9, описание с MAGIC на 0x20 и SHA-256 сборки на 0xB0
    fn app_image(sha: &[u8]) -> Vec<u8> {
        let mut d = vec![0u8; 0x100];
        d[0] = 0xE9;
        d[0x20..0x24].copy_from_slice(&0xABCD_5432u32.to_le_bytes());
        d[0xB0..0xB0 + sha.len()].copy_from_slice(sha);
        d
    }

    #[test]
    fn build_id_from_image() {
        let img = app_image(&[0xef, 0x80, 0x1d, 0x0d, 0xfc, 0x60, 0x4b, 0x88, 0xc8]);
        assert_eq!(app_hash(&img).as_deref(), Some("ef801d0dfc604b88")); // 8 байт - 16 знаков, как у платы
        let mut boot = img.clone();
        boot[0x20] = 0x50; // у загрузчика своё описание, другое
        assert_eq!(app_hash(&boot), None);
        assert_eq!(app_hash(&img[..0x40]), None);
        assert_eq!(app_hash(&[0xFF; 0x100]), None);
    }

    // Если в программу вложена прошивка, по ней видна сборка (без вложенной - тест ничего не проверяет)
    #[test]
    fn bundled_has_build_id() {
        if !bundled::IMAGES.is_empty() {
            let b = bundled().expect("среди вложенных образов нет самой прошивки");
            assert_eq!(b.fw.len(), FW_ID_BYTES * 2);
        }
    }

    #[test]
    fn progress_counts_all_images() {
        let mut seen = vec![];
        let mut report = |s: FlashState| seen.push(s.pct.unwrap_or(0));
        let mut p = Progress::new(vec![100, 300, 600], &mut report);
        p.finish(true); // первый образ уже такой же - пропущен
        p.init(0x8000, 3);
        p.update(3);
        p.verifying();
        p.finish(false);
        p.init(0x10000, 4);
        p.update(2);
        p.update(4);
        p.finish(false);
        assert_eq!(seen, vec![10, 10, 40, 40, 40, 40, 70, 100, 100]);
    }

    #[test]
    fn pads_to_words() {
        assert_eq!(segment(0, &[1, 2, 3, 4]).data.len(), 4);
        assert_eq!(&*segment(0, &[1, 2, 3, 4, 5]).data, &[1, 2, 3, 4, 5, 0xFF, 0xFF, 0xFF]);
    }
}
