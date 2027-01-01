use std::{
    error::Error,
    ffi::{OsStr, OsString},
    io::{self, BufRead, BufReader},
    os::windows::process::CommandExt,
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

use crate::{
    capture::{self, Event},
    journal::{self, Journal, Recording},
    port::PortWatch,
    usbpcap,
};

const POLL_INTERVAL: Duration = Duration::from_millis(25);
pub(super) const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const CTRL_C_EVENT: u32 = 0;
const CONTROL_C_EXIT: i32 = 0xc000_013a_u32 as i32;
static STOPPING: AtomicBool = AtomicBool::new(false);

#[link(name = "shell32")]
unsafe extern "system" {
    fn IsUserAnAdmin() -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn SetConsoleCtrlHandler(handler: extern "system" fn(u32) -> i32, add: i32) -> i32;
}

extern "system" fn on_console_event(event: u32) -> i32 {
    if event != CTRL_C_EVENT {
        return 0;
    }
    STOPPING.store(true, Ordering::Relaxed);
    1
}

pub struct CaptureSession {
    stop: SyncSender<()>,
    reason: Arc<OnceLock<&'static str>>,
    worker: JoinHandle<io::Result<()>>,
}

impl CaptureSession {
    /// The event consumer runs on the reader thread and must return promptly.
    pub fn start(
        program: &OsStr,
        interface: &OsStr,
        bus: Option<u16>,
        address: u16,
        mut port: Option<PortWatch>,
        emit: impl FnMut(Event) -> io::Result<()> + Send + 'static,
    ) -> io::Result<Self> {
        let (program, interface) = (program.to_owned(), interface.to_owned());
        Self::spawn(move |cancellation, _| {
            run(
                &program,
                &interface,
                bus,
                address,
                port.as_mut(),
                cancellation,
                emit,
            )
        })
    }

    pub fn start_port(
        program: OsString,
        port: String,
        recording: Option<Recording>,
        mut emit: impl FnMut(Event) -> io::Result<()> + Send + 'static,
    ) -> io::Result<Self> {
        Self::spawn(move |cancellation, stop_reason| {
            let (interface, address, mut watch) = usbpcap::locate_port(&program, port.as_ref())?;
            let Some(recording) = recording else {
                return run(
                    &program,
                    interface.as_ref(),
                    None,
                    address,
                    Some(&mut watch),
                    cancellation,
                    emit,
                );
            };
            let file = std::fs::File::create_new(recording.path).map_err(journal::write_error)?;
            let mut journal =
                Journal::start(file, &port, &interface, address).map_err(journal::write_error)?;
            let result = run(
                &program,
                interface.as_ref(),
                None,
                address,
                Some(&mut watch),
                cancellation,
                |event| {
                    journal.record(&event).map_err(journal::write_error)?;
                    emit(event)
                },
            );
            let detail = result.as_ref().err().map(ToString::to_string);
            let reason = match &result {
                Ok(()) => stop_reason.get().copied().unwrap_or("source_ended"),
                Err(_) => watch.end_reason.unwrap_or("capture_error"),
            };
            let dropped = recording.display_dropped.load(Ordering::Relaxed);
            let finish = journal
                .finish(reason, detail.as_deref(), dropped)
                .map_err(journal::write_error);
            match (result, finish) {
                (Err(capture), Err(journal)) => {
                    Err(io::Error::other(format!("{capture}\n{journal}")))
                }
                (result, finish) => result.and(finish),
            }
        })
    }

    fn spawn(
        work: impl FnOnce(&Receiver<()>, &OnceLock<&'static str>) -> io::Result<()> + Send + 'static,
    ) -> io::Result<Self> {
        let (stop, cancellation) = mpsc::sync_channel(1);
        let reason = Arc::new(OnceLock::new());
        let worker_reason = Arc::clone(&reason);
        let worker = thread::Builder::new().spawn(move || work(&cancellation, &worker_reason))?;
        Ok(Self {
            stop,
            worker,
            reason,
        })
    }

    pub fn request_stop(&self) {
        self.request_end("user_stop");
    }

    pub fn request_close(&self) {
        self.request_end("window_closed");
    }

    fn request_end(&self, reason: &'static str) {
        let _ = self.reason.set(reason);
        let _ = self.stop.try_send(());
    }

    pub fn is_finished(&self) -> bool {
        self.worker.is_finished()
    }

    pub fn wait(self) -> io::Result<()> {
        self.worker
            .join()
            .map_err(|_| io::Error::other("Capture session panicked"))?
    }
}

pub fn console_interrupted() -> bool {
    STOPPING.load(Ordering::Relaxed)
}

pub fn run_console(
    program: &OsStr,
    interface: &OsStr,
    bus: Option<u16>,
    address: u16,
    port: Option<PortWatch>,
    emit: impl FnMut(Event) -> io::Result<()> + Send + 'static,
) -> Result<(), Box<dyn Error>> {
    // SAFETY: The handler has the Win32 ABI and only writes to a static atomic.
    if unsafe { SetConsoleCtrlHandler(on_console_event, 1) } == 0 {
        return Err(io::Error::last_os_error().into());
    }
    let session = CaptureSession::start(program, interface, bus, address, port, emit)?;
    while !session.is_finished() {
        if STOPPING.load(Ordering::Relaxed) {
            session.request_stop();
            break;
        }
        thread::sleep(POLL_INTERVAL);
    }
    match session.wait() {
        Err(error) if error.raw_os_error() == Some(CONTROL_C_EXIT) => {
            STOPPING.store(true, Ordering::Relaxed);
            Ok(())
        }
        result => Ok(result?),
    }
}

pub fn is_administrator() -> bool {
    // SAFETY: This query takes no pointers.
    unsafe { IsUserAnAdmin() != 0 }
}

fn run(
    program: &OsStr,
    interface: &OsStr,
    bus: Option<u16>,
    address: u16,
    mut port: Option<&mut PortWatch>,
    cancellation: &Receiver<()>,
    emit: impl FnMut(Event) -> io::Result<()> + Send,
) -> io::Result<()> {
    if !(1..=127).contains(&address) {
        return Err(io::Error::other(
            "USB device address must be between 1 and 127",
        ));
    }
    // Elevation keeps USBPcapCMD in one process.
    if !is_administrator() {
        return Err(io::Error::other(
            "Live capture requires an administrator Command Prompt",
        ));
    }

    let mut child = Command::new(program)
        .arg("-d")
        .arg(interface)
        .arg("--devices")
        .arg(address.to_string())
        .args(["-o", "-"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|error| io::Error::other(format!("Could not start {program:?}: {error}")))?;
    monitor(&mut child, bus, address, cancellation, emit, || {
        port.as_deref_mut().map_or(Ok(()), PortWatch::check)
    })
}

fn monitor(
    child: &mut Child,
    bus: Option<u16>,
    address: u16,
    cancellation: &Receiver<()>,
    emit: impl FnMut(Event) -> io::Result<()> + Send,
    check_port: impl FnMut() -> io::Result<()>,
) -> io::Result<()> {
    thread::scope(|scope| {
        let result = read_and_wait(scope, child, bus, address, cancellation, emit, check_port);
        // Close the capture pipe before the scope joins the reader on early exit.
        result.and(stop(child))
    })
}

fn read_and_wait<'scope>(
    scope: &'scope thread::Scope<'scope, '_>,
    child: &mut Child,
    bus: Option<u16>,
    address: u16,
    cancellation: &Receiver<()>,
    emit: impl FnMut(Event) -> io::Result<()> + Send + 'scope,
    mut check_port: impl FnMut() -> io::Result<()>,
) -> io::Result<()> {
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| io::Error::other("Missing capture pipe"))?;
    let reader = thread::Builder::new().spawn_scoped(scope, move || -> io::Result<bool> {
        let mut input = BufReader::new(stdout);
        if input.fill_buf()?.is_empty() {
            return Ok(false);
        }
        capture::read_live(input, bus, address, emit).map_err(|error| match error {
            pcap_file::PcapError::IoError(source) => source,
            other => io::Error::other(other),
        })?;
        Ok(true)
    })?;
    while !reader.is_finished() {
        check_port()?;
        if cancellation.recv_timeout(POLL_INTERVAL) != Err(RecvTimeoutError::Timeout) {
            return Ok(());
        }
    }
    let received_capture = reader
        .join()
        .map_err(|_| io::Error::other("Capture reader failed"))??;
    loop {
        check_port()?;
        if let Some(status) = child.try_wait()? {
            return match (received_capture, status.success()) {
                (_, false) if status.code() == Some(CONTROL_C_EXIT) => {
                    Err(io::Error::from_raw_os_error(CONTROL_C_EXIT))
                }
                (_, false) => Err(io::Error::other(format!(
                    "USBPcapCMD exited with {status}. Check its message above."
                ))),
                (false, true) => Err(io::Error::other(
                    "USBPcapCMD closed its output before sending a capture. Check its message above.",
                )),
                (true, true) => Ok(()),
            };
        }
        if cancellation.recv_timeout(POLL_INTERVAL) != Err(RecvTimeoutError::Timeout) {
            return Ok(());
        }
    }
}

fn stop(child: &mut Child) -> io::Result<()> {
    if child.try_wait()?.is_none() {
        if let Err(error) = child.kill()
            && child.try_wait()?.is_none()
        {
            return Err(error);
        }
        child.wait()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_capture_process_failure_instead_of_missing_pcap_header() {
        let mut child = Command::new("cmd.exe")
            .args(["/d", "/c", "exit 5"])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let (_stop, cancellation) = mpsc::sync_channel(1);
        let error =
            monitor(&mut child, Some(1), 2, &cancellation, |_| Ok(()), || Ok(())).unwrap_err();
        assert!(error.to_string().contains("USBPcapCMD exited"));
        assert_eq!(child.try_wait().unwrap().unwrap().code(), Some(5));
    }

    #[test]
    fn stop_reaps_capture_process_while_reader_is_waiting() {
        let mut child = idle_child();
        let (stop, cancellation) = mpsc::sync_channel(1);
        let (ready, started) = mpsc::sync_channel(1);
        let worker = thread::spawn(move || {
            let check_port = || {
                let _ = ready.try_send(());
                Ok(())
            };
            monitor(
                &mut child,
                Some(1),
                2,
                &cancellation,
                |_| Ok(()),
                check_port,
            )?;
            assert!(child.try_wait()?.is_some());
            Ok(())
        });
        let session = CaptureSession {
            stop,
            worker,
            reason: Arc::default(),
        };
        started.recv_timeout(Duration::from_secs(5)).unwrap();
        session.request_stop();
        session.wait().unwrap();
    }

    #[test]
    fn port_loss_reaps_capture_process_while_reader_is_waiting() {
        let mut child = idle_child();
        let mut was_present = false;
        let (_stop, cancellation) = mpsc::sync_channel(1);
        let check_port = || {
            if std::mem::replace(&mut was_present, true) {
                Err(io::Error::other("COM3 disconnected. Capture stopped."))
            } else {
                Ok(())
            }
        };
        let error =
            monitor(&mut child, None, 2, &cancellation, |_| Ok(()), check_port).unwrap_err();
        assert_eq!(error.to_string(), "COM3 disconnected. Capture stopped.");
        assert!(child.try_wait().unwrap().is_some());
    }

    fn idle_child() -> Child {
        Command::new("powershell.exe")
            .args(["-NoProfile", "-Command", "Start-Sleep -Seconds 30"])
            .stdout(Stdio::piped())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .unwrap()
    }
}
