// ================================================ // СВЕТОМУЗЫКА
// Лента светится в такт звуку, который играет компьютер. Включают и выключают её кнопкой - действие «Светомузыка»
// (как светиться - тоже в нём; состояние - Hub::music, после запуска выключена). Звук отдаёт система (music/mac.rs:
// Core Audio taps, разрешение «Запись системного аудио»), здесь - что из него нарисовать:
//   спектр  - у каждого светодиода своя полоса частот, слева бас, справа верха (эквалайзер);
//   уровень - лента заполняется слева направо по громкости;
//   пульс   - вся лента вспыхивает на ударах баса (в радуге каждый удар - новым цветом).
// Поток music FPS раз в секунду считает кадр по последним сэмплам и шлёт его потоку платы (DeckMsg::Music),
// а тот - ленте одной командой leds (session.rs, слой «светомузыка»). Тишина дольше QUIET - None: лента снова
// показывает то, что без музыки.
//
// Громкость у всех разная, поэтому усиление своё у каждой полосы (Analyzer::peak): самый громкий недавний уровень
// полосы - «горит полностью», на range дБ тише - «не горит». Пик забывается на PEAK_FALL дБ в секунду: после громкого
// места лента снова оживает и на тихом. Полосы держатся рядом (SPREAD): тихие верха не раздуваются до полной яркости.
//
// Звук забирается, только пока плата на связи и у системы что-то играет (os::output_running): пока его забирают,
// macOS показывает значок записи звука.
use crate::config::{color, MusicLook, MusicMode, NUM_LEDS};
use crate::deck::DeckMsg;
use crate::diag;
use crate::state::{Hub, Level};
use std::f32::consts::PI;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "macos")]
use mac as os;

const FPS: u32 = 40; // кадров ленте в секунду: плата рисует 100, USB держит и больше
const BANDS: usize = NUM_LEDS;
/// Границы полос, Гц: бас, низкая середина, середина, верхняя середина, верха
const EDGES: [f32; BANDS + 1] = [40.0, 160.0, 500.0, 1400.0, 4000.0, 11_000.0];
const WINDOW: f32 = 0.04; // с: окно анализа - 2048 сэмплов при 48 кГц
const SILENT_DB: f32 = -60.0; // громкость тише этого (дБ от полной) - тишина
const QUIET: f32 = 1.5; // с: тишина столько - лента снова как без музыки
const PEAK_FALL: f32 = 6.0; // дБ/с: как быстро забывается громкое место
const PEAK_MIN: f32 = -55.0; // дБ: ниже пик не опускается - шум не раздувается до полной яркости
const SPREAD: f32 = 18.0; // дБ: полоса не усиливается сильнее, чем до уровня на столько тише самой громкой
const FALL: f32 = 0.12; // с: светодиод гаснет после звука примерно за столько
const BEAT_DB: f32 = 4.0; // дБ: удар - бас выше своего среднего на столько
const BEAT_GAP: f32 = 0.2; // с: удары не чаще (300 в минуту)
const FLASH: f32 = 0.3; // с: вспышка удара гаснет примерно за столько
const AVG: f32 = 0.4; // с: средний бас - за столько
const HISTORY: usize = 1 << 14; // сэмплов в кольце: с запасом на окно при 48 кГц
const STALE: Duration = Duration::from_millis(300); // система столько не присылает звук - это тишина
const CHECK: Duration = Duration::from_millis(500); // как часто проверять, играет ли что-нибудь
const LINGER: Duration = Duration::from_secs(5); // ничего не играет столько - перестать забирать звук
const RETRY: Duration = Duration::from_secs(10); // не получилось начать - снова через столько
const DEAD: Duration = Duration::from_secs(20); // что-то играет, а от системы одни нули столько - собрать прослушку заново
const REBUILD_GAP: Duration = Duration::from_secs(60); // заново - не чаще
const OFF_SLEEP: Duration = Duration::from_millis(250); // выключена - только проверять, не включили ли

/// Цвета радуги: спектр - от красного баса до фиолетовых верхов, уровень - от зелёного к красному, как у индикатора громкости
const SPECTRUM_HUES: [f32; BANDS] = [0.0, 35.0, 120.0, 200.0, 275.0];
const LEVEL_HUES: [f32; BANDS] = [120.0, 95.0, 60.0, 30.0, 0.0];
const BEAT_HUE_STEP: f32 = 67.0; // каждый удар - цвет дальше по кругу (не делит 360: цвета не ходят по кругу из 3-4)

// ================================================ // ЧТО НАРИСОВАТЬ
/// Что горит и как громко было недавно. Кадр за кадром - frame()
pub struct Analyzer {
    peak: [f32; BANDS], // самый громкий недавний уровень полосы, дБ: автоусиление
    lit: [f32; BANDS],  // как горит полоса сейчас, 0..1
    loud_peak: f32,     // то же для общей громкости
    loud: f32,
    bass_avg: f32,   // средний бас, дБ: удар - когда бас резко выше
    flash: f32,      // вспышка удара, 0..1
    since_beat: f32, // с последнего удара, с
    hue: f32,        // цвет пульса в радуге, градусы
    quiet: f32,      // сколько секунд тишина
}

impl Analyzer {
    pub fn new() -> Self {
        Analyzer {
            peak: [PEAK_MIN; BANDS],
            lit: [0.0; BANDS],
            loud_peak: PEAK_MIN,
            loud: 0.0,
            bass_avg: PEAK_MIN,
            flash: 0.0,
            since_beat: BEAT_GAP,
            hue: 0.0,
            quiet: QUIET, // пока звука не было - тишина
        }
    }

    /// Кадр по последним сэмплам (моно, -1..1; длина - степень двойки) частоты rate; dt - секунд с прошлого кадра.
    /// None - тишина дольше QUIET: лента показывает то, что без музыки
    pub fn frame(&mut self, samples: &[f32], rate: f32, dt: f32, m: &MusicLook) -> Option<[u32; NUM_LEDS]> {
        let n = samples.len().max(1) as f32;
        let loud_db = db(samples.iter().map(|s| s * s).sum::<f32>() / n);
        self.quiet = if loud_db < SILENT_DB { self.quiet + dt } else { 0.0 };
        if self.quiet >= QUIET {
            self.lit = [0.0; BANDS];
            self.loud = 0.0;
            self.flash = 0.0;
            return None;
        }
        // дБ от «горит полностью» до «не горит»: чем чувствительнее, тем тише звук ещё светит. У громкости вдвое уже:
        // громкость музыки меняется меньше, чем полосы, - иначе лента стояла бы полной
        let range = 12.0 + 0.24 * m.gain.min(100) as f32;
        let loud_range = range / 2.0;
        let fall = (-dt / FALL).exp();
        let bands = bands(samples, rate);
        for (p, &b) in self.peak.iter_mut().zip(&bands) {
            *p = (*p - PEAK_FALL * dt).max(b).max(PEAK_MIN);
        }
        let top = self.peak.iter().copied().fold(PEAK_MIN, f32::max);
        for (i, &b) in bands.iter().enumerate() {
            let floor = self.peak[i].max(top - SPREAD) - range;
            self.lit[i] = follow(self.lit[i], (b - floor) / range, fall);
        }
        self.loud_peak = (self.loud_peak - PEAK_FALL * dt).max(loud_db).max(PEAK_MIN);
        self.loud = follow(self.loud, (loud_db - self.loud_peak + loud_range) / loud_range, fall);
        // удар: бас резко выше своего среднего и громкий для этой музыки
        self.since_beat += dt;
        if bands[0] - self.bass_avg > BEAT_DB && self.since_beat >= BEAT_GAP && self.lit[0] > 0.5 {
            self.flash = 1.0;
            self.since_beat = 0.0;
            self.hue = (self.hue + BEAT_HUE_STEP) % 360.0;
        } else {
            self.flash *= (-dt / FLASH).exp();
        }
        self.bass_avg += (bands[0] - self.bass_avg) * (1.0 - (-dt / AVG).exp());

        let one = color(&m.color);
        let pick = |hue: f32| if m.rainbow { hsv(hue) } else { one };
        Some(match m.style {
            MusicMode::Spectrum => std::array::from_fn(|i| paint(pick(SPECTRUM_HUES[i]), self.lit[i])),
            MusicMode::Level => {
                let x = self.loud * BANDS as f32; // сколько светодиодов горит; последний - частью
                std::array::from_fn(|i| paint(pick(LEVEL_HUES[i]), x - i as f32))
            }
            MusicMode::Pulse => [paint(pick(self.hue), self.flash.max(0.3 * self.loud)); NUM_LEDS], // между ударами чуть тлеет
        })
    }
}

/// Растёт сразу, гаснет плавно: fall - какая доля разницы остаётся за кадр
fn follow(now: f32, target: f32, fall: f32) -> f32 {
    let target = target.clamp(0.0, 1.0);
    if target >= now {
        target
    } else {
        target + (now - target) * fall
    }
}

/// Цвет c с яркостью b (0..1). Глаз видит светодиод на половине тока почти ярким - поэтому b², иначе всё горит
/// и почти не гаснет. Совсем тусклое - не горит: не мерцает на шуме
fn paint(c: u32, b: f32) -> u32 {
    let g = b.clamp(0.0, 1.0).powi(2);
    if g < 0.01 {
        return 0;
    }
    let ch = |shift: u32| (((c >> shift & 0xFF) as f32 * g).round() as u32) << shift;
    ch(16) | ch(8) | ch(0)
}

/// Чистый цвет по кругу оттенков, градусы: 0 - красный, 120 - зелёный, 240 - синий
fn hsv(hue: f32) -> u32 {
    let h = hue.rem_euclid(360.0) / 60.0;
    let x = 1.0 - (h % 2.0 - 1.0).abs();
    let (r, g, b) = match h as u32 {
        0 => (1.0, x, 0.0),
        1 => (x, 1.0, 0.0),
        2 => (0.0, 1.0, x),
        3 => (0.0, x, 1.0),
        4 => (x, 0.0, 1.0),
        _ => (1.0, 0.0, x),
    };
    let ch = |v: f32| (v * 255.0).round() as u32;
    ch(r) << 16 | ch(g) << 8 | ch(b)
}

fn db(power: f32) -> f32 {
    10.0 * (power + 1e-12).log10()
}

/// Сколько сэмплов брать на кадр при этой частоте: степень двойки, около WINDOW секунд
fn window(rate: f32) -> usize {
    ((rate * WINDOW) as usize).clamp(256, HISTORY).next_power_of_two().min(HISTORY)
}

/// Громкость каждой полосы, дБ
fn bands(samples: &[f32], rate: f32) -> [f32; BANDS] {
    let n = samples.len();
    let power = spectrum(samples);
    let bin = rate / n as f32;
    let norm = (n * n) as f32;
    std::array::from_fn(|b| {
        let last = power.len() - 1;
        let lo = ((EDGES[b] / bin).round() as usize).clamp(1, last);
        let hi = ((EDGES[b + 1] / bin).round() as usize).clamp(lo + 1, power.len());
        db(power[lo..hi].iter().sum::<f32>() / norm)
    })
}

/// Мощность спектра |X[k]|², k = 0..=n/2 (быстрое преобразование Фурье). n - степень двойки.
/// Окно Ханна: громкий бас не растекается по соседним полосам
fn spectrum(samples: &[f32]) -> Vec<f32> {
    let n = samples.len();
    assert!(n >= 2 && n.is_power_of_two(), "окно анализа - степень двойки");
    let mut re: Vec<f32> = samples.iter().enumerate().map(|(i, s)| s * (0.5 - 0.5 * (2.0 * PI * i as f32 / n as f32).cos())).collect();
    let mut im = vec![0.0f32; n];
    let bits = n.trailing_zeros();
    for i in 0..n {
        let j = i.reverse_bits() >> (usize::BITS - bits);
        if i < j {
            re.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let half = len / 2;
        for k in 0..half {
            let a = -2.0 * PI * k as f32 / len as f32;
            let (wr, wi) = (a.cos(), a.sin());
            for start in (0..n).step_by(len) {
                let (i, j) = (start + k, start + k + half);
                let (tr, ti) = (re[j] * wr - im[j] * wi, re[j] * wi + im[j] * wr);
                re[j] = re[i] - tr;
                im[j] = im[i] - ti;
                re[i] += tr;
                im[i] += ti;
            }
        }
        len *= 2;
    }
    (0..=n / 2).map(|k| re[k] * re[k] + im[k] * im[k]).collect()
}

// ================================================ // ЗВУК ОТ СИСТЕМЫ
/// Сюда поток звука системы кладёт сэмплы (уже моно), поток music берёт последние
pub struct Tap(Mutex<Ring>);

struct Ring {
    buf: Vec<f32>, // по кругу
    at: usize,     // куда писать следующий
    rate: f32,
    last: Option<Instant>,    // когда пришёл последний звук
    heard: Option<Instant>,   // когда в нём последний раз было не ноль
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))] // звук отдаёт пока только macOS
impl Tap {
    pub fn new() -> Arc<Tap> {
        Arc::new(Tap(Mutex::new(Ring { buf: vec![0.0; HISTORY], at: 0, rate: 48_000.0, last: None, heard: None })))
    }

    fn lock(&self) -> MutexGuard<'_, Ring> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Сэмплы от системы, моно
    pub fn push(&self, mono: &[f32], rate: f32) {
        let mut r = self.lock();
        for &s in mono {
            let at = r.at;
            r.buf[at] = s;
            r.at = (at + 1) % HISTORY;
        }
        if rate > 0.0 {
            r.rate = rate;
        }
        let now = Instant::now();
        r.last = Some(now);
        if mono.iter().any(|&s| s != 0.0) {
            r.heard = Some(now);
        }
    }

    /// Начинаем заново: старый звук не в счёт
    fn clear(&self) {
        let mut r = self.lock();
        r.buf.fill(0.0);
        r.last = None;
        r.heard = None;
    }

    /// Когда от системы последний раз пришёл не ноль (None - ни разу с начала)
    fn heard(&self) -> Option<Instant> {
        self.lock().heard
    }

    /// Звук идёт: его частота
    fn flowing(&self) -> Option<f32> {
        let r = self.lock();
        r.last.filter(|t| t.elapsed() < STALE).map(|_| r.rate)
    }

    /// Последние сэмплы - столько, сколько нужно на кадр при их частоте (window), - в out. Давно ничего
    /// не приходило - тишина. Ответ - частота
    fn latest(&self, out: &mut Vec<f32>) -> f32 {
        let r = self.lock();
        let n = window(r.rate);
        out.clear();
        if r.last.is_none_or(|t| t.elapsed() >= STALE) {
            out.resize(n, 0.0);
        } else {
            let start = (r.at + HISTORY - n) % HISTORY;
            out.extend((0..n).map(|k| r.buf[(start + k) % HISTORY]));
        }
        r.rate
    }
}

#[cfg(not(target_os = "macos"))]
mod os {
    use super::Tap;
    use std::sync::Arc;

    pub struct Capture;

    impl Capture {
        pub fn stale(&self) -> bool {
            false
        }
    }

    pub fn output_running() -> bool {
        true
    }

    pub fn start(_tap: Arc<Tap>) -> Result<Capture, String> {
        Err("светомузыка пока есть только на macOS".into())
    }
}

// ================================================ // ПОТОК
pub fn spawn(hub: Hub, deck: Sender<DeckMsg>) {
    // Runner создаётся в самом потоке: объекты ScreenCaptureKit в нём не переходят между потоками
    thread::Builder::new()
        .name("music".into())
        .spawn(move || Runner::new(hub, deck).run())
        .expect("не удалось запустить поток светомузыки");
}

struct Runner {
    hub: Hub,
    deck: Sender<DeckMsg>,
    tap: Arc<Tap>,
    capture: Option<os::Capture>, // звук системы забирается
    started: Instant,             // когда начали забирать
    rebuilt: Option<Instant>,     // когда последний раз собирали заново из-за одних нулей
    an: Analyzer,
    buf: Vec<f32>,
    showing: bool,              // на ленте кадры музыки (последний отправленный - не None)
    flowing: bool,              // звук от системы уже пришёл (для журнала: начать - не значит получить)
    heard: Option<Instant>,     // когда последний раз что-то играло и плата была на связи
    check_at: Instant,          // когда снова проверить, играет ли что-нибудь
    retry_at: Instant,          // раньше этого не пытаться начать снова
    problem: Option<String>,    // почему звук не получить - уже сказано
}

impl Runner {
    fn new(hub: Hub, deck: Sender<DeckMsg>) -> Self {
        let now = Instant::now();
        Runner {
            hub,
            deck,
            tap: Tap::new(),
            capture: None,
            started: now,
            rebuilt: None,
            an: Analyzer::new(),
            buf: vec![],
            showing: false,
            flowing: false,
            heard: None,
            check_at: now,
            retry_at: now,
            problem: None,
        }
    }

    fn run(mut self) {
        let tick = Duration::from_secs(1) / FPS;
        let (mut next, mut last) = (Instant::now(), Instant::now());
        loop {
            let now = Instant::now();
            let dt = now.duration_since(last).as_secs_f32().min(0.25);
            last = now;
            let Some(look) = self.hub.music() else {
                self.off();
                thread::sleep(OFF_SLEEP);
                next = Instant::now();
                continue;
            };
            self.step(&look, now, dt);
            next += tick;
            let now = Instant::now();
            match next.checked_duration_since(now) {
                Some(wait) => thread::sleep(wait),
                None => next = now, // отстали (компьютер спал) - не догонять пачкой
            }
        }
    }

    fn step(&mut self, m: &MusicLook, now: Instant, dt: f32) {
        if now >= self.check_at {
            self.check_at = now + CHECK;
            if self.hub.status().connected && os::output_running() {
                self.heard = Some(now);
            }
            self.check_capture(now);
        }
        let want = self.heard.is_some_and(|t| now.duration_since(t) < LINGER);
        if want && self.capture.is_none() && now >= self.retry_at {
            self.start(now);
        }
        if !want && self.capture.take().is_some() {
            diag::info("music", "nothing plays (or no board): sound capture stopped");
        }
        let frame = match self.capture {
            Some(_) => {
                if !self.flowing {
                    if let Some(rate) = self.tap.flowing() {
                        self.flowing = true;
                        diag::info("music", format!("the system sound arrives: {rate} Hz"));
                    }
                }
                let rate = self.tap.latest(&mut self.buf);
                self.an.frame(&self.buf, rate, dt, m)
            }
            None => None,
        };
        self.show(frame);
    }

    /// Прослушка идёт, но её пора собрать заново: разрешение дали уже после запуска (macOS спросила при нём),
    /// или что-то играет, а от системы одни нули (бывает у Core Audio taps после долгой работы - помогает только заново)
    fn check_capture(&mut self, now: Instant) {
        let Some(c) = &self.capture else { return };
        let why = if c.stale() {
            "the permission was granted after the start"
        } else if now.duration_since(self.tap.heard().unwrap_or(self.started)) >= DEAD
            && now.duration_since(self.started) >= DEAD
            && self.heard.is_some_and(|t| now.duration_since(t) < CHECK * 2)
            && self.rebuilt.is_none_or(|t| now.duration_since(t) >= REBUILD_GAP)
        {
            self.rebuilt = Some(now);
            "only zeros while something plays"
        } else {
            return;
        };
        diag::info("music", format!("rebuilding the sound capture: {why}"));
        self.capture = None; // сначала разобрать старую: две прослушки сразу не нужны
        self.start(now);
    }

    fn start(&mut self, now: Instant) {
        self.tap.clear();
        match os::start(self.tap.clone()) {
            Ok(c) => {
                diag::info("music", "capturing the system sound");
                self.capture = Some(c);
                self.started = now;
                self.flowing = false;
                self.an = Analyzer::new();
                self.set_problem(None);
            }
            Err(e) => {
                self.set_problem(Some(e));
                self.retry_at = now + RETRY;
            }
        }
    }

    /// Светомузыку выключили: звук не забирать, лента - как без неё
    fn off(&mut self) {
        if self.capture.take().is_some() {
            diag::info("music", "turned off: sound capture stopped");
        }
        self.show(None);
        self.set_problem(None);
        self.heard = None;
        self.retry_at = Instant::now();
    }

    /// Кадр - потоку платы. Тишину - один раз: дальше лента и так как без музыки
    fn show(&mut self, frame: Option<[u32; NUM_LEDS]>) {
        if frame.is_none() && !self.showing {
            return;
        }
        self.showing = frame.is_some();
        let _ = self.deck.send(DeckMsg::Music(frame));
    }

    fn set_problem(&mut self, p: Option<String>) {
        if p == self.problem {
            return;
        }
        if let Some(e) = &p {
            diag::warn("music", format!("no sound for the strip: {e}"));
            // ошибкой: окно покажет её всплывающим сообщением - кнопку нажали, а лента не ожила
            self.hub.log(Level::Error, format!("Светомузыка: {e}"));
        }
        self.problem = p.clone();
        self.hub.update_status(|s| s.music_problem = p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f32 = 48_000.0;

    fn sine(hz: f32, amp: f32) -> impl Fn(f32) -> f32 {
        move |t| amp * (2.0 * PI * hz * t).sin()
    }

    /// Кадры за secs секунд звука sig(t), начиная с from: как поток music - FPS раз в секунду по последним сэмплам
    fn play(an: &mut Analyzer, m: &MusicLook, from: f32, secs: f32, sig: impl Fn(f32) -> f32) -> Vec<Option<[u32; NUM_LEDS]>> {
        let (n, dt) = (window(RATE), 1.0 / FPS as f32);
        (1..=(secs * FPS as f32).round() as usize)
            .map(|f| {
                let end = from + f as f32 * dt;
                let buf: Vec<f32> = (0..n).map(|i| sig(end - (n - i) as f32 / RATE)).collect();
                an.frame(&buf, RATE, dt, m)
            })
            .collect()
    }

    fn bright(c: u32) -> u32 {
        (c >> 16 & 0xFF).max(c >> 8 & 0xFF).max(c & 0xFF)
    }

    fn last(frames: &[Option<[u32; NUM_LEDS]>]) -> [u32; NUM_LEDS] {
        frames.last().copied().flatten().expect("играет - кадр есть")
    }

    #[test]
    fn spectrum_finds_the_tone() {
        let n = 1024;
        let k = 37; // ровно 37 периодов в окне
        let buf: Vec<f32> = (0..n).map(|i| (2.0 * PI * k as f32 * i as f32 / n as f32).sin()).collect();
        let p = spectrum(&buf);
        assert_eq!(p.len(), n / 2 + 1);
        let top = (0..p.len()).max_by(|&a, &b| p[a].total_cmp(&p[b])).unwrap();
        assert_eq!(top, k);
        // окно Ханна: дальше соседних - почти ничего
        assert!(p[k + 5] < p[k] * 1e-4);
        assert_eq!(window(48_000.0), 2048);
        assert_eq!(window(24_000.0), 1024);
    }

    #[test]
    fn bass_left_treble_right() {
        let m = MusicLook::default();
        for (hz, led) in [(80.0, 0), (300.0, 1), (900.0, 2), (2500.0, 3), (7000.0, 4)] {
            let b = bands(&(0..2048).map(|i| sine(hz, 0.5)(i as f32 / RATE)).collect::<Vec<_>>(), RATE);
            let top = (0..BANDS).max_by(|&a, &c| b[a].total_cmp(&b[c])).unwrap();
            assert_eq!(top, led, "{hz} Гц - полоса {led}: {b:?}");
            let mut an = Analyzer::new();
            let frame = last(&play(&mut an, &m, 0.0, 1.0, sine(hz, 0.5)));
            let lit = (0..BANDS).max_by_key(|&i| bright(frame[i])).unwrap();
            assert_eq!(lit, led, "{hz} Гц - светодиод {led}: {frame:06x?}");
            assert!(bright(frame[led]) > 200, "{frame:06x?}");
        }
    }

    #[test]
    fn silence_gives_the_strip_back() {
        let m = MusicLook::default();
        let mut an = Analyzer::new();
        // звука не было - кадров нет
        assert!(play(&mut an, &m, 0.0, 0.5, |_| 0.0).iter().all(Option::is_none));
        // заиграло - кадр сразу
        assert!(play(&mut an, &m, 0.5, 0.1, sine(100.0, 0.3)).iter().all(Option::is_some));
        // тишина: ещё QUIET секунд кадры (гаснущие), потом None
        let quiet = play(&mut an, &m, 0.6, 2.0, |_| 0.0);
        let gone = quiet.iter().position(Option::is_none).expect("тишина - лента снова своя");
        assert!((gone as f32 / FPS as f32 - QUIET).abs() < 0.1, "через {gone} кадров");
        assert_eq!(quiet[gone - 1], Some([0; NUM_LEDS]), "к концу тишины всё погасло");
        assert!(quiet[gone..].iter().all(Option::is_none));
    }

    #[test]
    fn level_follows_loudness() {
        let m = MusicLook { style: MusicMode::Level, ..MusicLook::default() };
        let mut an = Analyzer::new();
        let count = |f: [u32; NUM_LEDS]| f.iter().filter(|&&c| bright(c) > 30).count();
        let loud = last(&play(&mut an, &m, 0.0, 1.0, sine(440.0, 0.8)));
        assert_eq!(count(loud), NUM_LEDS, "громко - горит вся: {loud:06x?}");
        assert_eq!(loud[0], 0x00FF00, "слева зелёный");
        assert_eq!(loud[4], 0xFF0000, "справа красный");
        // на 12 дБ тише - меньше половины ленты
        let soft = last(&play(&mut an, &m, 1.0, 0.5, sine(440.0, 0.2)));
        assert!((1..=2).contains(&count(soft)), "{soft:06x?}");
        assert_eq!(bright(soft[4]), 0);
    }

    #[test]
    fn pulse_flashes_on_kicks() {
        let m = MusicLook { style: MusicMode::Pulse, ..MusicLook::default() };
        let mut an = Analyzer::new();
        // бочка 120 ударов в минуту: 60 Гц 0.1 с, потом тихий фон
        let kick = |t: f32| if t % 0.5 < 0.1 { sine(60.0, 0.8)(t) } else { sine(3000.0, 0.02)(t) };
        let frames: Vec<[u32; NUM_LEDS]> = play(&mut an, &m, 0.0, 4.0, kick).into_iter().map(|f| f.unwrap()).collect();
        // вся лента одним цветом
        assert!(frames.iter().all(|f| f.iter().all(|&c| c == f[0])));
        // вспышки: яркость скачком вверх - столько же, сколько ударов, каждый удар новым цветом
        let mut flashes = vec![];
        for w in frames.windows(2) {
            if bright(w[1][0]) > 200 && bright(w[0][0]) < 150 {
                flashes.push(w[1][0]);
            }
        }
        assert!((7..=8).contains(&flashes.len()), "ударов 8, вспышек {}: {flashes:06x?}", flashes.len());
        assert!(flashes.windows(2).all(|w| w[0] != w[1]), "{flashes:06x?}");
        // между ударами гаснет
        assert!(frames.iter().any(|f| bright(f[0]) < 80));
    }

    #[test]
    fn one_color() {
        let m = MusicLook { rainbow: false, color: "#ff8000".into(), ..MusicLook::default() };
        let mut an = Analyzer::new();
        let frame = last(&play(&mut an, &m, 0.0, 1.0, sine(80.0, 0.5)));
        assert_eq!(frame[0], 0xFF8000);
        // остальные - тот же оранжевый, только тусклее
        for &c in &frame {
            let (r, g, b) = (c >> 16 & 0xFF, c >> 8 & 0xFF, c & 0xFF);
            assert!(b == 0 && r.abs_diff(2 * g) <= 2, "{c:06x}");
        }
    }

    #[test]
    fn colors() {
        assert_eq!(hsv(0.0), 0xFF0000);
        assert_eq!(hsv(120.0), 0x00FF00);
        assert_eq!(hsv(240.0), 0x0000FF);
        assert_eq!(hsv(420.0), hsv(60.0));
        assert_eq!(paint(0xFF8040, 1.0), 0xFF8040);
        assert_eq!(paint(0xFF8040, 0.5), 0x402010);
        assert_eq!(paint(0xFFFFFF, 0.05), 0); // тусклее 1 % - не горит
    }

    #[test]
    fn tap_keeps_the_last_samples() {
        let tap = Tap::new();
        let mut out = vec![];
        // ничего не пришло - тишина нужной длины
        assert_eq!(tap.latest(&mut out), 48_000.0);
        assert!(out.len() == 2048 && out.iter().all(|&s| s == 0.0));
        assert!(tap.flowing().is_none());
        // кольцо переполнилось - в окне самые свежие по порядку
        let all: Vec<f32> = (0..HISTORY + 1000).map(|i| i as f32).collect();
        tap.push(&all, 24_000.0);
        assert_eq!(tap.flowing(), Some(24_000.0));
        assert_eq!(tap.latest(&mut out), 24_000.0);
        assert_eq!(out.len(), 1024);
        assert_eq!(out.first(), Some(&((HISTORY + 1000 - 1024) as f32)));
        assert_eq!(out.last(), Some(&((HISTORY + 999) as f32)));
        assert!(tap.heard().is_some(), "не нули - слышно");
        tap.push(&[0.0; 100], 24_000.0);
        let heard = tap.heard();
        tap.push(&[0.0; 100], 24_000.0);
        assert_eq!(tap.heard(), heard, "одни нули - не слышно");
        tap.clear();
        assert!(tap.heard().is_none());
        assert!(tap.flowing().is_none());
    }
}
