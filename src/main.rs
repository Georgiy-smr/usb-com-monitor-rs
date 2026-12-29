use std::{env, error::Error, fs, process::ExitCode};

mod capture;

fn run() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let [path, bus, address] = args.as_slice() else {
        return Err("Usage: usb-com-monitor-rs <capture.pcapng> <usb-bus> <usb-address>".into());
    };
    let bus = bus.to_str().ok_or("USB bus must be a number")?.parse()?;
    let address = address
        .to_str()
        .ok_or("USB address must be a number")?
        .parse()?;
    let recording = fs::read(path)?;
    for event in capture::read(&recording, bus, address)? {
        print!(
            "{:.3} ms {}",
            event.nanos as f64 / 1_000_000.0,
            event.direction
        );
        for byte in event.bytes {
            print!(" {byte:02X}");
        }
        println!();
    }
    Ok(())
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
