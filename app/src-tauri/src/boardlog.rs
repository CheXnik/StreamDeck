// ================================================ // ЖУРНАЛ ПЛАТЫ
// Плата записывает, что с ней происходит, короткими записями (время, событие, a, b) в кольцо, которое переживает
// перезагрузку (firmware/src/Log.h). Программа забирает его командой log кусками (Dump) и расшифровывает здесь -
// по-английски и с уровнями, как технический журнал программы (diag.rs), и вперемешку с ним по времени:
// видно, что делали обе стороны в одно и то же время. В начале - сводка: что пошло не так и сколько раз.
// Номера событий и смысл a/b - как в firmware/src/Log.h и PROTOCOL.md «Журнал платы»: менять вместе.
use crate::diag::{Line, Lvl};
use crate::protocol::LogChunk;
use crate::shot;
use std::time::{SystemTime, UNIX_EPOCH};

/// Сколько записей забрать самое большее: в кольце платы их 1024, а пока забираем, она может дописывать
const MAX_ENTRIES: usize = 4096;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Entry {
    pub seq: u32, // номер записи на плате
    pub ms: u32,  // millis() платы с включения, в котором записано
    pub ev: u8,
    pub a: u8,
    pub b: u16,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BoardLog {
    pub entries: Vec<Entry>,
    pub now: u32,     // millis() платы, когда пришёл последний кусок
    pub boot: u32,    // номер включения
    pub heap: u32,    // свободная память, байт
    pub minheap: u32, // меньше всего свободной памяти было, байт
    pub skipped: u32, // записей, затёртых новыми, пока журнал забирали
}

/// Забрать журнал кусками: первый запрос - с записи 0 (плата отдаст с самой старой), дальше - что скажет add
#[derive(Default)]
pub struct Dump {
    log: BoardLog,
    next: u32,
}

impl Dump {
    /// Пришёл кусок. Some(номер) - попросить следующий с него, None - журнал прочитан
    pub fn add(&mut self, c: &LogChunk) -> Option<u32> {
        let l = &mut self.log;
        (l.now, l.boot, l.heap, l.minheap) = (c.now, c.boot, c.heap, c.minheap);
        if c.from > self.next && !l.entries.is_empty() {
            l.skipped += c.from - self.next; // кольцо успело затереть то, что мы ещё не забрали
        }
        for (i, &[ms, ev, a, b]) in c.e.iter().enumerate() {
            l.entries.push(Entry { seq: c.from + i as u32, ms, ev: ev as u8, a: a as u8, b: b as u16 });
        }
        self.next = c.from + c.e.len() as u32;
        (!c.e.is_empty() && self.next < c.end && l.entries.len() < MAX_ENTRIES).then_some(self.next)
    }

    pub fn finish(self) -> BoardLog {
        self.log
    }
}

// ================================================ // ВРЕМЯ
/// Местное время из мс с 1970. Сдвиг часового пояса считается один раз - для журнала за последние часы этого хватает
#[derive(Clone, Copy, Debug)]
pub struct Clock {
    offset_s: i64,
}

impl Clock {
    pub fn local() -> Self {
        let utc = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
        let t = shot::now();
        let local = days_from_civil(t.year as i64, t.month as u32, t.day as u32) * 86_400
            + t.hour as i64 * 3600
            + t.minute as i64 * 60
            + t.second as i64;
        // часы могли перещёлкнуть секунду между двумя чтениями: пояса бывают только по целым минутам
        Clock { offset_s: (local - utc + 30).div_euclid(60) * 60 }
    }

    #[cfg(test)]
    fn fixed(offset_s: i64) -> Self {
        Clock { offset_s }
    }

    fn parts(&self, epoch_ms: u64) -> (i64, u32, u32, u64, u64) {
        let secs = (epoch_ms / 1000) as i64 + self.offset_s;
        let (y, m, d) = civil_from_days(secs.div_euclid(86_400));
        (y, m, d, secs.rem_euclid(86_400) as u64, epoch_ms % 1000)
    }

    /// 06:12:03.481
    pub fn time(&self, epoch_ms: u64) -> String {
        let (_, _, _, s, ms) = self.parts(epoch_ms);
        format!("{:02}:{:02}:{:02}.{ms:03}", s / 3600, s / 60 % 60, s % 60)
    }

    /// 2026-12-15 06:12:03
    pub fn date_time(&self, epoch_ms: u64) -> String {
        let (y, m, d, s, _) = self.parts(epoch_ms);
        format!("{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    }

    /// 2026-12-15 06:12:03.481
    pub fn date_time_ms(&self, epoch_ms: u64) -> String {
        format!("{}.{:03}", self.date_time(epoch_ms), epoch_ms % 1000)
    }
}

/// Дни от 1970-01-01 (алгоритмы Говарда Хиннанта): местное время без лишних крейтов
fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = (if y >= 0 { y } else { y - 399 }) / 400;
    let yoe = y - era * 400;
    let mp = (m as i64 + 9) % 12; // март - 0
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = (if z >= 0 { z } else { z - 146_096 }) / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    (yoe + era * 400 + if m <= 2 { 1 } else { 0 }, m, d)
}


// ================================================ // РАСШИФРОВКА
// События платы - по-английски, с уровнем: ERROR - сломалось, WARN - подозрительно, INFO - что происходит, DEBUG - подробности
const BOOT: u8 = 1;
const HOST_ON: u8 = 4;
const HOST_OFF: u8 = 5;
const GAP: u8 = 6;
const KB_SKIP: u8 = 9;
const BLE: u8 = 11;
const ERR: u8 = 12;
const SLOW: u8 = 13;
const SAVE: u8 = 14;
const STATE: u8 = 17;
const SHOW: u8 = 18;

/// Причина перезагрузки (esp_reset_reason). true - плохая: сбой, сторожевой таймер, питание
fn reset_reason(r: u8) -> (&'static str, bool) {
    match r {
        1 => ("power on", false),
        2 => ("external reset", false),
        3 => ("software restart (after sleep, reboot command or flashing)", false),
        4 => ("CRASH (panic)", true),
        5 => ("interrupt watchdog", true),
        6 => ("task watchdog", true),
        7 => ("watchdog", true),
        8 => ("deep sleep wake", false),
        9 => ("BROWNOUT (power dip)", true),
        11 => ("USB reset (flasher or serial monitor)", false),
        12 => ("JTAG reset", false),
        14 => ("power glitch", true),
        15 => ("CPU LOCKUP", true),
        _ => ("unknown reason", false),
    }
}

/// Причина отключения Bluetooth (код NimBLE: 0x200 + код Bluetooth)
fn ble_reason(b: u16) -> String {
    let name = match b {
        0x208 => "supervision timeout: the computer stopped hearing the board",
        0x213 => "the computer disconnected",
        0x216 => "the board disconnected",
        0x222 => "the computer did not answer in time",
        0x23E => "failed to establish the connection",
        _ => "",
    };
    if name.is_empty() {
        format!("code 0x{b:03X}")
    } else {
        format!("{name} (code 0x{b:03X})")
    }
}

/// Клавиша по коду HID (страница 7)
fn hid_key(k: u8) -> String {
    match k {
        4..=29 => ((b'a' + k - 4) as char).to_string(),
        30..=38 => ((b'1' + k - 30) as char).to_string(),
        39 => "0".into(),
        40 => "enter".into(),
        41 => "esc".into(),
        42 => "backspace".into(),
        43 => "tab".into(),
        44 => "space".into(),
        58..=69 => format!("f{}", k - 57),
        104..=115 => format!("f{}", k - 91),
        79 => "right".into(),
        80 => "left".into(),
        81 => "down".into(),
        82 => "up".into(),
        _ => format!("hid {k}"),
    }
}

/// Что зажато на плате-клавиатуре: a - модификаторы (биты HID), b - первая клавиша и (число клавиш << 8)
fn kb_state(a: u8, b: u16) -> String {
    let n = (b >> 8) as u8;
    let mut parts: Vec<String> = [(0x11, "ctrl"), (0x22, "shift"), (0x44, "alt"), (0x88, "cmd")]
        .iter()
        .filter(|(bits, _)| a & bits != 0)
        .map(|(_, name)| name.to_string())
        .collect();
    if n > 0 {
        parts.push(hid_key(b as u8));
    }
    match (parts.is_empty(), n > 1) {
        (true, _) => "all released".into(),
        (false, true) => format!("{} (+{} more)", parts.join("+"), n - 1),
        (false, false) => parts.join("+"),
    }
}

fn ms_text(b: u16) -> String {
    if b == u16::MAX {
        ">65 s".into()
    } else {
        format!("{b} ms")
    }
}

/// Цвет из RGB565 (так он записан в журнале) -> #RRGGBB
fn rgb565(c: u16) -> String {
    let (r, g, b) = ((c >> 11) & 31, (c >> 5) & 63, c & 31);
    format!("#{:02X}{:02X}{:02X}", r * 255 / 31, g * 255 / 63, b * 255 / 31)
}

/// Запись платы -> уровень и текст
pub fn describe(e: &Entry) -> (Lvl, String) {
    use Lvl::*;
    let (a, b) = (e.a, e.b);
    match e.ev {
        BOOT => {
            let (why, bad) = reset_reason(a);
            (if bad { Error } else { Info }, format!("boot #{b}: {why}"))
        }
        2 => (Info, format!("key {a} {}", ["?", "down", "hold", "up"].get(b as usize).copied().unwrap_or("?"))),
        3 => (Info, format!("page {}", a as u16 + 1)),
        HOST_ON if a == 1 => (Info, "app connected (first message since boot)".into()),
        HOST_ON => (Warn, format!("app back after {} of silence", ms_text(b))),
        HOST_OFF => (Warn, format!("app considered gone: {} without messages; strip shows the blue idle wave, BT keys released", ms_text(b))),
        GAP => (Warn, format!("app silent for {} (pings are every 1 s, the app is considered gone after 3 s)", ms_text(b))),
        7 => {
            let cmd = ["?", "hello", "set", "page", "leds", "led", "auto", "defaults", "fx", "reboot", "sleep"].get(a as usize).copied().unwrap_or("?");
            (Debug, format!("cmd {cmd}"))
        }
        8 => (Debug, format!("bt keyboard: {}", kb_state(a, b))),
        KB_SKIP => (Warn, format!("bt keyboard: press dropped, bluetooth is not connected ({})", kb_state(a, b))),
        10 => (Info, format!("bluetooth keyboard {} (as reported to the app)", if a == 1 { "connected" } else { "disconnected" })),
        BLE => match a {
            1 => (Info, "ble: computer connected".into()),
            2 => (Warn, format!("ble: disconnected, {}", ble_reason(b))),
            3 if b == 1 => (Debug, "ble: link encrypted".into()),
            3 => (Warn, "ble: link NOT encrypted".into()),
            4 => (Debug, format!("ble: computer {} key reports", if b == 1 { "subscribed to" } else { "unsubscribed from" })),
            5 => (Debug, format!("ble: connection interval {:.2} ms", b as f32 * 1.25)),
            _ => (Debug, format!("ble: event {a}, {b}")),
        },
        ERR => {
            let what = match a {
                1 => "not JSON",
                2 => "unknown command",
                3 => "line longer than 512 bytes",
                _ => "?",
            };
            let len = if b > 0 { format!(", {b} bytes") } else { String::new() };
            (Error, format!("bad command from the app: {what}{len}"))
        }
        SLOW => {
            let place = match a {
                0 => "between loops (CPU busy with bluetooth or another task)",
                1 => "reading commands",
                2 => "keys",
                4 => "sleep check",
                5 => "strip",
                _ => "?",
            };
            (Warn, format!("board loop stalled for {}: {place}", ms_text(b)))
        }
        SAVE if a == 1 => (Error, "settings NOT saved to flash".into()),
        SAVE => (Debug, format!("settings saved to flash in {}", ms_text(b))),
        15 if a == 1 => (Info, "going to sleep: sleep command from the app".into()),
        // b - сколько секунд плата ждала программу (настройка sleep); 0 - прошивка до протокола 8, там всегда 10 с
        15 => (Info, format!("going to sleep: no app for {} s", if b > 0 { b } else { 10 })),
        16 => {
            let key = if a > 0 { format!("key {a}") } else { "a key".into() };
            let long = if b == u16::MAX { "18 h or more".into() } else { format!("{b} s") };
            (Info, format!("woke up by {key} after {long} of sleep, restarting"))
        }
        STATE => match a {
            1 => (Debug, "sent state: reply to hello".into()),
            2 => (Debug, "sent state: reply to set".into()),
            3 => (Debug, "sent state: reply to defaults".into()),
            4 => (Warn, "sent state on its own: thought the app was gone (the app resends the strip)".into()),
            5 => (Info, "sent state: just booted".into()),
            _ => (Debug, format!("sent state ({a})")),
        },
        SHOW => match a {
            1 => (Debug, "strip: page number (dark with one page)".into()),
            2 => (Debug, "strip: app picture".into()),
            3 => (Warn, "strip: BLUE IDLE WAVE, the board thinks the app is gone".into()),
            4 => (Debug, "strip: dark (idle wave is off)".into()),
            _ => (Debug, format!("strip: mode {a}")),
        },
        19 => {
            let led = if a & 15 == 0 { "all leds".to_string() } else { format!("led {}", a & 15) };
            let pat = ["solid", "blink", "breathe", "strobe", "run"].get((a >> 4) as usize).copied().unwrap_or("?");
            (Debug, format!("cmd led: {led}, {pat}, {}", rgb565(b)))
        }
        ev => (Debug, format!("event {ev}: a={a} b={b}")),
    }
}

/// Какие записи - синяя волна сразу после включения, пока программа ещё ничего не прислала. Это не потеря связи:
/// программа просто не успела открыть порт (после пробуждения - около секунды), предупреждать не о чем.
/// Начало включения затёрто в кольце (записи BOOT нет) - неизвестно, была ли программа: волна остаётся предупреждением
fn boot_waves(entries: &[Entry]) -> Vec<bool> {
    let mut booting = false; // плата включилась, а программа ещё не отозвалась
    entries
        .iter()
        .map(|e| {
            match e.ev {
                BOOT => booting = true,
                HOST_ON | HOST_OFF => booting = false,
                _ => {}
            }
            booting && e.ev == SHOW && e.a == 3
        })
        .collect()
}

/// Все записи подряд: как describe, но волна сразу после включения (boot_waves) - не предупреждение
fn describe_all(entries: &[Entry]) -> Vec<(Lvl, String)> {
    entries
        .iter()
        .zip(boot_waves(entries))
        .map(|(e, boot)| if boot { (Lvl::Info, "strip: blue idle wave until the app connects (just booted)".into()) } else { describe(e) })
        .collect()
}

// ================================================ // СВОДКА
/// Что пошло не так и сколько раз - в начало файла, чтобы не искать глазами по тысяче строк
fn summary(entries: &[Entry], app: &[Line]) -> Vec<(Lvl, String)> {
    let mut out = vec![];
    for e in entries.iter().filter(|e| e.ev == BOOT) {
        out.push(describe(e));
    }
    let count = |f: &dyn Fn(&Entry) -> bool| entries.iter().filter(|e| f(e)).count();
    let longest = |ev: u8| entries.iter().filter(|e| e.ev == ev).map(|e| e.b).max().unwrap_or(0);
    let mut add = |lvl: Lvl, n: usize, text: String| {
        if n > 0 {
            out.push((lvl, text));
        }
    };
    let n = count(&|e| e.ev == HOST_OFF);
    add(Lvl::Warn, n, format!("the board considered the app gone {n} times (each time: blue idle wave, BT keys released)"));
    // волна сразу после включения - обычное ожидание программы, не в счёт
    let n = entries.iter().zip(boot_waves(entries)).filter(|(e, boot)| e.ev == SHOW && e.a == 3 && !boot).count();
    add(Lvl::Warn, n, format!("blue idle wave shown {n} times"));
    let n = count(&|e| e.ev == STATE && e.a == 4);
    add(Lvl::Warn, n, format!("the board sent state on its own {n} times (the app answers by resending the strip)"));
    let n = count(&|e| e.ev == GAP);
    add(Lvl::Warn, n, format!("app silences over 1.5 s: {n}, longest {}", ms_text(longest(GAP))));
    let n = count(&|e| e.ev == ERR);
    add(Lvl::Error, n, format!("bad commands from the app: {n} (garbled lines: the board's input buffer overflowed or the line broke)"));
    let n = count(&|e| e.ev == SLOW);
    add(Lvl::Warn, n, format!("board loop stalls over 50 ms: {n}, longest {}", ms_text(longest(SLOW))));
    let n = count(&|e| e.ev == BLE && e.a == 2);
    add(Lvl::Warn, n, format!("bluetooth disconnects: {n}"));
    let n = count(&|e| e.ev == KB_SKIP);
    add(Lvl::Warn, n, format!("key presses dropped because bluetooth was not connected: {n}"));
    let n = count(&|e| e.ev == SAVE && e.a == 1);
    add(Lvl::Error, n, format!("settings failed to save to flash: {n}"));
    let n = app.iter().filter(|l| l.lvl == Lvl::Error).count();
    add(Lvl::Error, n, format!("app errors: {n}"));
    let n = app.iter().filter(|l| l.lvl == Lvl::Warn).count();
    add(Lvl::Warn, n, format!("app warnings: {n}"));
    if !out.iter().any(|(l, _)| *l >= Lvl::Warn) {
        out.push((Lvl::Info, "no problems found".into()));
    }
    out
}

// ================================================ // ТЕКСТ
/// +1:02:03.040 - время от включения платы (для прошлых включений: когда они были, неизвестно)
fn since_boot(ms: u32) -> String {
    let s = ms / 1000;
    format!("+{}:{:02}:{:02}.{:03}", s / 3600, s / 60 % 60, s % 60, ms % 1000)
}

/// Строка платы. d - расшифровка записи из describe_all
fn board_line(when: &str, d: &(Lvl, String)) -> String {
    format!("{when} {} [{:<6}] {}", d.0.name(), "board", d.1)
}

/// Журнал целиком. at_ms - когда забрали (мс с 1970), about - версии и плата, app - технический журнал программы
pub fn render(log: &BoardLog, at_ms: u64, clock: Clock, about: &str, app: &[Line]) -> String {
    let mut out = format!("StreamDeck board log, saved {}\n{about}\n", clock.date_time(at_ms));
    out += &format!(
        "Board: boot #{}, up {} s, free heap {} KB (lowest {} KB)",
        log.boot,
        log.now / 1000,
        log.heap / 1024,
        log.minheap / 1024
    );
    if let (Some(f), Some(l)) = (log.entries.first(), log.entries.last()) {
        out += &format!("; {} entries (#{}..#{})", log.entries.len(), f.seq, l.seq);
    }
    if log.skipped > 0 {
        out += &format!("; {} overwritten while reading", log.skipped);
    }
    out += "\n\nLevels: ERROR - broken, WARN - suspicious, INFO - what happens, DEBUG - details.\n";
    out += "Sources: [board] the board's own journal; [wire] lines the app sent to the board (>) and got from it (<), \
             pings excluded; [ui] the app window journal (Russian); [deck] [key] [job] [action] [hold] [claude] [app] - app internals.\n";
    out += "Times of the board's current boot are wall clock (to a few ms against the app); earlier boots: +h:mm:ss since that boot.\n";

    out += "\n== SUMMARY ==\n";
    for (lvl, text) in summary(&log.entries, app) {
        out += &format!("{} {text}\n", lvl.name());
    }

    // последнее включение - текущее: его время переводится в часы; что раньше - от своего включения
    let desc = describe_all(&log.entries);
    let current = log.entries.iter().rposition(|e| e.ev == BOOT).unwrap_or(0);
    if current > 0 {
        out += "\n== EARLIER BOOTS ==\n";
        for (e, d) in log.entries[..current].iter().zip(&desc) {
            out += &board_line(&since_boot(e.ms), d);
            out += "\n";
        }
    }

    // плата и программа - одной лентой по времени. При равном времени программа раньше: она шлёт, плата получает
    let mut timeline: Vec<(u64, u8, String)> = log.entries[current..]
        .iter()
        .zip(&desc[current..])
        .map(|(e, d)| {
            let at = at_ms.saturating_sub(log.now.saturating_sub(e.ms) as u64);
            (at, 1, board_line(&clock.time(at), d))
        })
        .collect();
    timeline.extend(app.iter().map(|l| (l.at, 0, l.format(clock, false))));
    timeline.sort_by_key(|(at, order, _)| (*at, *order));
    out += "\n== TIMELINE ==\n";
    for (_, _, line) in timeline {
        out += &line;
        out += "\n";
    }
    out
}

/// Журнал платы для окна (вкладка «Журнал» → «Журнал платы»): строка на запись, старое сверху,
/// «[время] УРОВЕНЬ текст». Время текущего включения - по часам, прошлых - от своего включения (+ч:мм:сс).
/// Подробности (DEBUG: команды программы, клавиши Bluetooth) - только в файле, который сохраняет render
pub fn window_lines(log: &BoardLog, at_ms: u64, clock: Clock) -> String {
    let desc = describe_all(&log.entries);
    let current = log.entries.iter().rposition(|e| e.ev == BOOT).unwrap_or(0);
    let mut out = String::new();
    for (i, (e, (lvl, text))) in log.entries.iter().zip(&desc).enumerate() {
        if *lvl == Lvl::Debug {
            continue;
        }
        let when = if i < current {
            since_boot(e.ms)
        } else {
            clock.time(at_ms.saturating_sub(log.now.saturating_sub(e.ms) as u64))
        };
        out += &format!("[{when}] {} {text}\n", lvl.name().trim_end());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    // окну - без подробностей DEBUG; прошлое включение - от своего включения, текущее - по часам
    #[test]
    fn lines_for_window() {
        let en = |seq, ms, ev, a, b| Entry { seq, ms, ev, a, b };
        let entries = vec![en(0, 50, 1, 1, 2), en(1, 61_000, 2, 3, 1), en(2, 20, 1, 4, 3), en(3, 5_000, 7, 3, 0), en(4, 9_000, 5, 0, 3000)];
        let log = BoardLog { entries, now: 10_000, boot: 3, heap: 0, minheap: 0, skipped: 0 };
        let text = window_lines(&log, 4 * 3_600_000, Clock::fixed(0));
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 4, "команда платы (DEBUG) в окно не идёт:\n{text}");
        assert!(lines[0].starts_with("[+0:00:00.050] INFO boot #2: "), "{text}");
        assert_eq!(lines[1], "[+0:01:01.000] INFO key 3 down");
        assert_eq!(lines[2], "[03:59:50.020] ERROR boot #3: CRASH (panic)");
        assert!(lines[3].starts_with("[03:59:59.000] WARN app considered gone: 3000 ms"), "{text}");
        assert_eq!(window_lines(&BoardLog::default(), 0, Clock::fixed(0)), "");
    }

    fn chunk(from: u32, end: u32, e: Vec<[u32; 4]>) -> LogChunk {
        LogChunk { from, end, first: 0, now: 10_000, boot: 3, heap: 180_000, minheap: 150_000, e }
    }

    // кусками до end; кольцо затёрло начало, пока забирали, - это видно; пустой кусок - конец
    #[test]
    fn dump_in_chunks() {
        let mut d = Dump::default();
        assert_eq!(d.add(&chunk(5, 9, vec![[1, 1, 3, 2], [2, 2, 1, 1]])), Some(7));
        assert_eq!(d.add(&chunk(8, 9, vec![[3, 2, 1, 3]])), None); // запись 7 успела затереться
        let log = d.finish();
        assert_eq!(log.entries.iter().map(|e| e.seq).collect::<Vec<_>>(), vec![5, 6, 8]);
        assert_eq!(log.skipped, 1);
        assert_eq!((log.boot, log.now), (3, 10_000));

        let mut d = Dump::default();
        assert_eq!(d.add(&chunk(0, 0, vec![])), None); // журнал пуст
    }

    #[test]
    fn dates() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(civil_from_days(days_from_civil(2026, 12, 15)), (2026, 12, 15));
        assert_eq!(civil_from_days(days_from_civil(2024, 2, 29)), (2024, 2, 29));
        assert_eq!(civil_from_days(days_from_civil(2000, 3, 1)), (2000, 3, 1));
        // 2026-12-15 02:00:00.250 UTC в UTC+4 - 06:00:00.250
        let ms = days_from_civil(2026, 12, 15) as u64 * 86_400_000 + 2 * 3_600_000 + 250;
        let c = Clock::fixed(4 * 3600);
        assert_eq!(c.time(ms), "06:00:00.250");
        assert_eq!(c.date_time(ms), "2026-12-15 06:00:00");
        assert_eq!(c.date_time_ms(ms), "2026-12-15 06:00:00.250");
        assert_eq!(since_boot(3_723_040), "+1:02:03.040");
    }

    #[test]
    fn descriptions() {
        let e = |ev, a, b| describe(&Entry { seq: 0, ms: 0, ev, a, b });
        assert_eq!(e(1, 4, 7), (Lvl::Error, "boot #7: CRASH (panic)".into()));
        assert_eq!(e(1, 3, 2).0, Lvl::Info);
        assert_eq!(e(2, 6, 2).1, "key 6 hold");
        assert_eq!(e(8, 0x09, 0).1, "bt keyboard: ctrl+cmd");
        assert_eq!(e(8, 0x0A, 0x0121).1, "bt keyboard: shift+cmd+4");
        assert_eq!(e(8, 0, 0x022C).1, "bt keyboard: space (+1 more)");
        assert_eq!(e(8, 0, 0).1, "bt keyboard: all released");
        assert_eq!(e(11, 2, 0x208).1, "ble: disconnected, supervision timeout: the computer stopped hearing the board (code 0x208)");
        assert_eq!(e(12, 1, 37), (Lvl::Error, "bad command from the app: not JSON, 37 bytes".into()));
        assert_eq!(e(18, 3, 0), (Lvl::Warn, "strip: BLUE IDLE WAVE, the board thinks the app is gone".into()));
        assert_eq!(e(17, 4, 0).0, Lvl::Warn);
        assert_eq!(e(19, 0x01 | 1 << 4, 0xF800).1, "cmd led: led 1, blink, #FF0000");
        assert_eq!(e(19, 0, 0xFFFF).1, "cmd led: all leds, solid, #FFFFFF");
        assert_eq!(e(4, 0, u16::MAX), (Lvl::Warn, "app back after >65 s of silence".into()));
        assert_eq!(e(99, 1, 2).1, "event 99: a=1 b=2");
        assert_eq!(e(7, 10, 0).1, "cmd sleep");
        assert_eq!(e(15, 1, 0).1, "going to sleep: sleep command from the app");
        assert_eq!(e(15, 0, 0).1, "going to sleep: no app for 10 s");
        assert_eq!(e(15, 0, 90).1, "going to sleep: no app for 90 s");
        assert_eq!(e(16, 6, 125).1, "woke up by key 6 after 125 s of sleep, restarting");
        assert_eq!(e(16, 0, 7).1, "woke up by a key after 7 s of sleep, restarting");
        assert_eq!(e(16, 1, u16::MAX).1, "woke up by key 1 after 18 h or more of sleep, restarting");
        assert_eq!(e(1, 8, 4).1, "boot #4: deep sleep wake");
    }

    // сводка наверху; прошлое включение - от своего включения; плата и программа - одной лентой по времени
    #[test]
    fn renders_summary_and_timeline() {
        let entries = vec![
            Entry { seq: 0, ms: 50, ev: 1, a: 1, b: 2 },
            Entry { seq: 1, ms: 61_000, ev: 2, a: 3, b: 1 },
            Entry { seq: 2, ms: 20, ev: 1, a: 4, b: 3 },
            Entry { seq: 3, ms: 9_000, ev: 5, a: 0, b: 3000 },
            Entry { seq: 4, ms: 9_000, ev: 18, a: 3, b: 0 },
        ];
        let log = BoardLog { entries, now: 10_000, boot: 3, heap: 181_240, minheap: 150_372, skipped: 0 };
        let at = 4 * 3_600_000; // 04:00:00 UTC
        let app = [
            Line { at: at - 1500, lvl: Lvl::Debug, target: "wire".into(), text: "> {\"t\":\"auto\"}".into() },
            Line { at: at - 500, lvl: Lvl::Warn, target: "ui".into(), text: "Связь с платой потеряна".into() },
        ];
        let text = render(&log, at, Clock::fixed(0), "App 0.4.1", &app);
        let pos = |s: &str| text.find(s).unwrap_or_else(|| panic!("нет «{s}» в\n{text}"));
        pos("ERROR boot #3: CRASH (panic)\n"); // в сводке
        pos("WARN  the board considered the app gone 1 times");
        pos("+0:01:01.000 INFO  [board ] key 3 down");
        // лента: плата пропала в 03:59:59.000, строка программы раньше неё, предупреждение окна - позже
        let wire = pos("03:59:58.500 DEBUG [wire  ] > {\"t\":\"auto\"}");
        let gone = pos("03:59:59.000 WARN  [board ] app considered gone: 3000 ms");
        let wave = pos("03:59:59.000 WARN  [board ] strip: BLUE IDLE WAVE");
        let ui = pos("03:59:59.500 WARN  [ui    ] Связь с платой потеряна");
        assert!(wire < gone && gone < wave && wave < ui);
        assert!(text.contains("free heap 176 KB (lowest 146 KB); 5 entries (#0..#4)"));
    }

    // волна сразу после включения - программа ещё не открыла порт: не предупреждение. Была и пропала - предупреждение
    #[test]
    fn boot_wave_is_not_a_warning() {
        let en = |seq, ms, ev, a| Entry { seq, ms, ev, a, b: 0 };
        // проснулась, волна, через секунду программа на связи, лента - номер страницы
        let woke = vec![en(0, 10, 1, 8), en(1, 160, 18, 3), en(2, 1100, 4, 1), en(3, 1100, 18, 1)];
        let log = BoardLog { entries: woke.clone(), now: 5_000, boot: 1, heap: 0, minheap: 0, skipped: 0 };
        let text = render(&log, 3_600_000, Clock::fixed(0), "", &[]);
        assert!(text.contains("INFO  [board ] strip: blue idle wave until the app connects (just booted)"), "{text}");
        assert!(text.contains("\nINFO  no problems found\n"), "{text}");
        assert!(!text.contains("BLUE IDLE WAVE"), "{text}");

        let mut lost = woke.clone();
        lost.extend([en(4, 9_000, 5, 0), en(5, 9_000, 18, 3)]); // программа пропала - снова волна
        assert_eq!(boot_waves(&lost), [false, true, false, false, false, false]);
        assert!(summary(&lost, &[]).contains(&(Lvl::Warn, "blue idle wave shown 1 times".into())));

        // начало включения затёрто в кольце: была ли программа, неизвестно - волна остаётся предупреждением
        assert_eq!(describe_all(&woke[1..])[0].0, Lvl::Warn);
    }
}
