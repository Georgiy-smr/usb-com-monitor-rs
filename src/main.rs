use std::{
    env,
    error::Error,
    fs,
    io::{self, Write},
    process::ExitCode,
};

mod capture;

fn run() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let [path, bus, address] = args.as_slice() else {
        return Err(
            "Usage: usb-com-monitor-rs <capture.pcapng|-> <usb-bus> <usb-address>\n\
                    Use - to read a USBPcap .pcap stream from standard input."
                .into(),
        );
    };
    let bus = bus.to_str().ok_or("USB bus must be a number")?.parse()?;
    let address = address
        .to_str()
        .ok_or("USB address must be a number")?
        .parse()?;
    let mut output = io::stdout().lock();
    if path == "-" {
        capture::read_live(io::stdin().lock(), bus, address, |event| {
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
    write!(
        output,
        "{:.3} ms {}",
        event.nanos as f64 / 1_000_000.0,
        event.direction
    )?;
    for byte in event.bytes {
        write!(output, " {byte:02X}")?;
    }
    writeln!(output)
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
