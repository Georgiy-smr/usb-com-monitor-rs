use std::{
    env,
    error::Error,
    ffi::OsStr,
    fs,
    io::{self, Write},
    process::ExitCode,
};

mod capture;
#[cfg(windows)]
mod gui;
#[cfg(windows)]
mod journal;
#[cfg(windows)]
mod port;
#[cfg(windows)]
mod session;
#[cfg(windows)]
mod usbpcap;

fn run() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    match args.as_slice() {
        #[cfg(windows)]
        [] => gui::run(usbpcap::installed_program()),
        #[cfg(windows)]
        [mode, program] if mode == "gui" => gui::run(Some(program.clone())),
        #[cfg(windows)]
        [mode, program, port] if mode == "live" => {
            let (interface, address, watch) = usbpcap::locate_port(program, port)?;
            eprintln!("{} -> {interface}, USB address {address}", port.to_string_lossy());
            session::run_console(program, interface.as_ref(), None, address, Some(watch), print_event)
        }
        #[cfg(windows)]
        [mode, program, port, path] if mode == "live" => journal::run_live(program, port, path),
        [path, bus, address] => read_capture(path, number(bus)?, number(address)?),
        #[cfg(windows)]
        [mode, program, interface, bus, address] if mode == "live" => {
            session::run_console(program, interface, Some(number(bus)?), number(address)?, None, print_event)
        }
        _ => Err("Usage: usb-com-monitor-rs <capture.pcapng|-> <usb-bus> <usb-address>\n\
                  Use - to read a USBPcap .pcap stream from standard input.\n\
                  Windows: usb-com-monitor-rs (open the window and find USBPcapCMD.exe)\n\
                  Windows: usb-com-monitor-rs gui <USBPcapCMD.exe>\n\
                  Windows: usb-com-monitor-rs live <USBPcapCMD.exe> <COM-port> [journal.jsonl]\n\
                  Windows: usb-com-monitor-rs live <USBPcapCMD.exe> <USBPcap interface> <usb-bus> <usb-address>"
            .into()),
    }
}

#[cfg(windows)]
fn print_event(event: capture::Event) -> io::Result<()> {
    let mut output = io::stdout().lock();
    write_event(&mut output, event)?;
    output.flush()
}

fn number(value: &OsStr) -> Result<u16, Box<dyn Error>> {
    Ok(value
        .to_str()
        .ok_or("USB bus and address must be numbers")?
        .parse()?)
}

fn read_capture(path: &OsStr, bus: u16, address: u16) -> Result<(), Box<dyn Error>> {
    let mut output = io::stdout().lock();
    if path == "-" {
        capture::read_live(io::stdin().lock(), Some(bus), address, |event| {
            write_event(&mut output, event)?;
            output.flush()
        })?;
    } else {
        let recording = fs::read(path)?;
        for event in capture::read(&recording, bus, address)? {
            write_event(&mut output, event)?;
        }
    }
    Ok(output.flush()?)
}

fn write_event(output: &mut impl Write, event: capture::Event) -> io::Result<()> {
    writeln!(output, "{event}")
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
