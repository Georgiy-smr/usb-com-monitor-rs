use std::{
    error::Error,
    ffi::OsStr,
    io::{self, BufRead, BufReader, Write},
    os::windows::process::CommandExt,
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::Duration,
};

use crate::{capture, port::PortWatch, write_event};

const POLL_INTERVAL: Duration = Duration::from_millis(25);
pub(super) const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const CTRL_C_EVENT: u32 = 0;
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

pub fn run(
    program: &OsStr,
    interface: &OsStr,
    bus: Option<u16>,
    address: u16,
    mut port: Option<PortWatch>,
) -> Result<(), Box<dyn Error>> {
    if !(1..=127).contains(&address) {
        return Err("USB device address must be between 1 and 127".into());
    }
    // SAFETY: This query takes no pointers. Elevation keeps USBPcapCMD in one process.
    if unsafe { IsUserAnAdmin() } == 0 {
        return Err("Live capture requires an administrator Command Prompt".into());
    }
    // SAFETY: The handler has the Win32 ABI and only writes to a static atomic.
    if unsafe { SetConsoleCtrlHandler(on_console_event, 1) } == 0 {
        return Err(io::Error::last_os_error().into());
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
    monitor(&mut child, bus, address, &STOPPING, || {
        port.as_mut().map_or(Ok(()), PortWatch::check)
    })?;
    Ok(())
}

fn monitor(
    child: &mut Child,
    bus: Option<u16>,
    address: u16,
    stopping: &AtomicBool,
    check_port: impl FnMut() -> io::Result<()>,
) -> io::Result<()> {
    let result = read_and_wait(child, bus, address, stopping, check_port);
    // Reap USBPcap even when port monitoring, decoding, or output fails.
    result.and(stop(child))
}

fn read_and_wait(
    child: &mut Child,
    bus: Option<u16>,
    address: u16,
    stopping: &AtomicBool,
    mut check_port: impl FnMut() -> io::Result<()>,
) -> io::Result<()> {
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| io::Error::other("Missing capture pipe"))?;
    let reader = thread::Builder::new().spawn(move || -> io::Result<bool> {
        let mut input = BufReader::new(stdout);
        if input.fill_buf()?.is_empty() {
            return Ok(false);
        }
        let mut output = io::stdout().lock();
        capture::read_live(input, bus, address, |event| {
            write_event(&mut output, event)?;
            output.flush()
        })
        .map_err(io::Error::other)?;
        Ok(true)
    })?;

    while !reader.is_finished() && !stopping.load(Ordering::Relaxed) {
        check_port()?;
        thread::sleep(POLL_INTERVAL);
    }
    if stopping.load(Ordering::Relaxed) {
        return Ok(());
    }
    let received_capture = reader
        .join()
        .map_err(|_| io::Error::other("Capture reader failed"))??;
    while !stopping.load(Ordering::Relaxed) {
        check_port()?;
        if let Some(status) = child.try_wait()? {
            return match (received_capture, status.success()) {
                (_, false) => Err(io::Error::other(format!(
                    "USBPcapCMD exited with {status}. Check its message above."
                ))),
                (false, true) => Err(io::Error::other(
                    "USBPcapCMD closed its output before sending a capture. Check its message above.",
                )),
                (true, true) => Ok(()),
            };
        }
        thread::sleep(POLL_INTERVAL);
    }
    Ok(())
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
        let error =
            monitor(&mut child, Some(1), 2, &AtomicBool::new(false), || Ok(())).unwrap_err();
        assert!(error.to_string().contains("USBPcapCMD exited"));
        assert_eq!(child.try_wait().unwrap().unwrap().code(), Some(5));
    }

    #[test]
    fn stop_reaps_capture_process_while_reader_is_waiting() {
        let mut child = idle_child();
        thread::scope(|scope| {
            scope.spawn(|| {
                thread::sleep(POLL_INTERVAL);
                assert_eq!(on_console_event(CTRL_C_EVENT), 1);
            });
            monitor(&mut child, Some(1), 2, &STOPPING, || Ok(())).unwrap();
        });
        STOPPING.store(false, Ordering::Relaxed);
        assert!(child.try_wait().unwrap().is_some());
    }

    #[test]
    fn port_loss_reaps_capture_process_while_reader_is_waiting() {
        let mut child = idle_child();
        let mut was_present = false;
        let error = monitor(&mut child, None, 2, &AtomicBool::new(false), || {
            if std::mem::replace(&mut was_present, true) {
                Err(io::Error::other("COM3 disconnected. Capture stopped."))
            } else {
                Ok(())
            }
        })
        .unwrap_err();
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
