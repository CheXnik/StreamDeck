// ================================================ // ПОРТ ПЛАТЫ НА WINDOWS: ЧИТАТЬ И ПИСАТЬ ОДНОВРЕМЕННО
// serialport открывает порт в обычном режиме, а в нём Windows выполняет чтение и запись строго по очереди, даже через
// копию порта (try_clone). Поток чтения почти всё время ждёт данных, и пинг проскакивал между его чтениями не сразу,
// иногда через несколько секунд: плата считала программу пропавшей и показывала синюю волну.
// Здесь порт открыт с FILE_FLAG_OVERLAPPED: чтение и запись идут независимо, каждое ждёт только своего события.
// Остальное (линии RTS и DTR, таймауты, копия порта) - по-прежнему через serialport. На macOS такой очереди нет.
use serialport::{COMPort, ClearBuffer, DataBits, FlowControl, Parity, Result, SerialPort, StopBits};
use std::io::{self, Read, Write};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::time::Duration;
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Devices::Communication::{GetCommState, SetCommState, DCB, NOPARITY, ONESTOPBIT};
use windows::Win32::Foundation::{ERROR_IO_PENDING, GENERIC_READ, GENERIC_WRITE, HANDLE, WIN32_ERROR};
use windows::Win32::Storage::FileSystem::{CreateFileW, ReadFile, WriteFile, FILE_FLAG_OVERLAPPED, FILE_SHARE_NONE, OPEN_EXISTING};
use windows::Win32::System::Threading::CreateEventW;
use windows::Win32::System::IO::{GetOverlappedResult, OVERLAPPED};

const BAUD: u32 = 115_200;

pub fn open(path: &str, timeout: Duration) -> Result<Box<dyn SerialPort>> {
    let mut port = Port::open(path)?;
    port.setup()?;
    port.set_timeout(timeout)?;
    Ok(Box::new(port))
}

struct Port {
    com: COMPort,
    done: OwnedHandle, // событие «операция закончилась». У копии порта - своё
}

impl Port {
    fn open(path: &str) -> io::Result<Port> {
        // без \\.\ не открываются порты старше COM9
        let name = if path.starts_with('\\') { path.to_string() } else { format!(r"\\.\{path}") };
        let access = (GENERIC_READ | GENERIC_WRITE).0;
        let file = unsafe { CreateFileW(&HSTRING::from(name), access, FILE_SHARE_NONE, None, OPEN_EXISTING, FILE_FLAG_OVERLAPPED, None) };
        Port::new(unsafe { COMPort::from_raw_handle(file.map_err(os_error)?.0) })
    }

    fn new(com: COMPort) -> io::Result<Port> {
        let done = unsafe { CreateEventW(None, true, false, PCWSTR::null()) }.map_err(os_error)?;
        Ok(Port { com, done: unsafe { OwnedHandle::from_raw_handle(done.0) } })
    }

    fn handle(&self) -> HANDLE {
        HANDLE(self.com.as_raw_handle())
    }

    // То же, что настраивает serialport при открытии: 8N1, без управления потоком, RTS и DTR выключены
    fn setup(&self) -> io::Result<()> {
        let mut dcb = DCB { DCBlength: size_of::<DCB>() as u32, ..Default::default() };
        unsafe { GetCommState(self.handle(), &mut dcb) }.map_err(os_error)?;
        dcb.BaudRate = BAUD;
        dcb.ByteSize = 8;
        dcb.Parity = NOPARITY;
        dcb.StopBits = ONESTOPBIT;
        dcb._bitfield = 1; // только fBinary (Windows другого не умеет), остальные флаги выключены
        dcb.XonChar = 17; // не нужны, но одинаковые Windows не принимает
        dcb.XoffChar = 19;
        unsafe { SetCommState(self.handle(), &dcb) }.map_err(os_error)
    }

    // Начать чтение или запись и дождаться конца. Выйти раньше нельзя: Windows ещё пишет в буфер и в op.
    // Вечно ждать не придётся: таймаут порта (set_timeout) заканчивает операцию сам
    fn run(&mut self, start: impl FnOnce(HANDLE, *mut OVERLAPPED) -> windows::core::Result<()>) -> io::Result<usize> {
        let port = self.handle();
        let mut op = OVERLAPPED { hEvent: HANDLE(self.done.as_raw_handle()), ..Default::default() };
        let op = &raw mut op;
        match start(port, op) {
            Err(e) if e.code() != ERROR_IO_PENDING.to_hresult() => return Err(os_error(e)),
            _ => {} // закончилось сразу или идёт
        }
        let mut n = 0;
        unsafe { GetOverlappedResult(port, op, &mut n, true) }.map_err(os_error)?;
        Ok(n as usize)
    }
}

// Код ошибки Windows без обёртки HRESULT: тогда её вид (TimedOut) и текст - как у обычных ошибок std
fn os_error(e: windows::core::Error) -> io::Error {
    io::Error::from_raw_os_error(WIN32_ERROR::from_error(&e).map_or(e.code().0, |w| w.0 as i32))
}

impl Read for Port {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self.run(|port, op| unsafe { ReadFile(port, Some(buf), None, Some(op)) })? {
            0 => Err(io::Error::new(io::ErrorKind::TimedOut, "Operation timed out")), // как у serialport
            n => Ok(n),
        }
    }
}

impl Write for Port {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.run(|port, op| unsafe { WriteFile(port, Some(buf), None, Some(op)) })
    }

    fn flush(&mut self) -> io::Result<()> {
        self.com.flush()
    }
}

#[rustfmt::skip]
impl SerialPort for Port {
    fn try_clone(&self) -> Result<Box<dyn SerialPort>> {
        Ok(Box::new(Port::new(self.com.try_clone_native()?)?))
    }

    // дальше - всё как у serialport
    fn name(&self) -> Option<String> { self.com.name() }
    fn baud_rate(&self) -> Result<u32> { self.com.baud_rate() }
    fn data_bits(&self) -> Result<DataBits> { self.com.data_bits() }
    fn flow_control(&self) -> Result<FlowControl> { self.com.flow_control() }
    fn parity(&self) -> Result<Parity> { self.com.parity() }
    fn stop_bits(&self) -> Result<StopBits> { self.com.stop_bits() }
    fn timeout(&self) -> Duration { self.com.timeout() }
    fn set_baud_rate(&mut self, v: u32) -> Result<()> { self.com.set_baud_rate(v) }
    fn set_data_bits(&mut self, v: DataBits) -> Result<()> { self.com.set_data_bits(v) }
    fn set_flow_control(&mut self, v: FlowControl) -> Result<()> { self.com.set_flow_control(v) }
    fn set_parity(&mut self, v: Parity) -> Result<()> { self.com.set_parity(v) }
    fn set_stop_bits(&mut self, v: StopBits) -> Result<()> { self.com.set_stop_bits(v) }
    fn set_timeout(&mut self, v: Duration) -> Result<()> { self.com.set_timeout(v) }
    fn write_request_to_send(&mut self, on: bool) -> Result<()> { self.com.write_request_to_send(on) }
    fn write_data_terminal_ready(&mut self, on: bool) -> Result<()> { self.com.write_data_terminal_ready(on) }
    fn read_clear_to_send(&mut self) -> Result<bool> { self.com.read_clear_to_send() }
    fn read_data_set_ready(&mut self) -> Result<bool> { self.com.read_data_set_ready() }
    fn read_ring_indicator(&mut self) -> Result<bool> { self.com.read_ring_indicator() }
    fn read_carrier_detect(&mut self) -> Result<bool> { self.com.read_carrier_detect() }
    fn bytes_to_read(&self) -> Result<u32> { self.com.bytes_to_read() }
    fn bytes_to_write(&self) -> Result<u32> { self.com.bytes_to_write() }
    fn clear(&self, v: ClearBuffer) -> Result<()> { self.com.clear(v) }
    fn set_break(&self) -> Result<()> { self.com.set_break() }
    fn clear_break(&self) -> Result<()> { self.com.clear_break() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::mpsc;
    use std::thread;
    use std::time::Instant;
    use windows::Win32::Storage::FileSystem::PIPE_ACCESS_DUPLEX;
    use windows::Win32::System::Pipes::{CreateNamedPipeW, PIPE_TYPE_BYTE};

    // Вместо платы - именованный канал: очередь чтения и записи у него та же, что у порта
    #[test]
    fn write_does_not_wait_for_read() {
        let name = format!(r"\\.\pipe\streamdeck-test-{}", std::process::id());
        let server = unsafe { CreateNamedPipeW(&HSTRING::from(&name), PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE, 1, 4096, 4096, 0, None) };
        assert!(!server.is_invalid(), "канал не создался");
        let mut board = unsafe { File::from_raw_handle(server.0) };
        let mut port = Port::open(&name).unwrap();

        let mut reader = port.try_clone().unwrap();
        let (got, answer) = mpsc::channel();
        thread::spawn(move || {
            let mut buf = [0u8; 16];
            let n = reader.read(&mut buf).unwrap();
            got.send(buf[..n].to_vec()).unwrap();
        });
        thread::sleep(Duration::from_millis(100)); // чтение уже ждёт данных

        let (sent, done) = mpsc::channel();
        thread::spawn(move || {
            port.write_all(b"ping\n").unwrap();
            sent.send(()).unwrap();
        });
        done.recv_timeout(Duration::from_secs(2)).expect("запись ждёт, пока закончится чтение");

        let mut buf = [0u8; 5];
        board.read_exact(&mut buf).unwrap();
        assert_eq!(&buf, b"ping\n");
        board.write_all(b"pong\n").unwrap();
        assert_eq!(answer.recv_timeout(Duration::from_secs(2)).unwrap(), b"pong\n");
    }

    // Настоящая плата: сколько уходит пинг, пока другой поток ждёт данных, - обычным портом serialport и этим.
    // Программу сначала закрыть (трей → Выход): порт может открыть кто-то один
    #[test]
    #[ignore]
    fn real_port() {
        const PINGS: usize = 50;
        const TIMEOUT: Duration = Duration::from_millis(200);
        type Open = fn(&str) -> Result<Box<dyn SerialPort>>;
        let path = crate::deck::list_ports().into_iter().find(|p| p.deck).expect("платы нет").name;
        let ways: [(&str, Open); 2] = [
            ("serialport", |p| serialport::new(p, BAUD).timeout(TIMEOUT).open()),
            ("port_win", |p| open(p, TIMEOUT)),
        ];
        for (way, open) in ways {
            let mut port = open(&path).unwrap();
            port.write_request_to_send(false).unwrap();
            port.write_data_terminal_ready(false).unwrap();
            let mut reader = port.try_clone().unwrap();
            let (stop, lines) = (AtomicBool::new(false), AtomicUsize::new(0));
            let mut took = thread::scope(|s| {
                s.spawn(|| {
                    let mut buf = [0u8; 512];
                    while !stop.load(Ordering::Relaxed) {
                        match reader.read(&mut buf) {
                            Ok(n) => _ = lines.fetch_add(buf[..n].iter().filter(|&&b| b == b'\n').count(), Ordering::Relaxed),
                            Err(e) => assert_eq!(e.kind(), io::ErrorKind::TimedOut, "{e}"),
                        }
                    }
                });
                let took: Vec<Duration> = (0..PINGS)
                    .map(|_| {
                        thread::sleep(Duration::from_millis(50));
                        let at = Instant::now();
                        port.write_all(b"{\"t\":\"ping\"}\n").and_then(|_| port.flush()).unwrap();
                        at.elapsed()
                    })
                    .collect();
                thread::sleep(TIMEOUT); // последний ответ
                stop.store(true, Ordering::Relaxed);
                took
            });
            took.sort();
            let (mid, max, lines) = (took[PINGS / 2], took[PINGS - 1], lines.into_inner());
            println!("{way}: пинг уходит за {mid:.1?}, худший {max:.1?}; ответов {lines} из {PINGS}");
            if way == "port_win" {
                assert!(max < Duration::from_millis(100), "запись снова ждёт чтения");
                assert!(lines >= PINGS, "плата ответила не на всё");
            }
        }
    }
}
