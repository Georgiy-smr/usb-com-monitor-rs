use std::{
    error::Error,
    ffi::OsStr,
    fs::File,
    io::{self, Write},
    path::PathBuf,
    sync::{Arc, Mutex, atomic::AtomicUsize},
    time::UNIX_EPOCH,
};

use serde_json::{Value, json};

use crate::{capture::Event, print_event, session, usbpcap};

pub struct Recording {
    pub path: PathBuf,
    pub display_dropped: Arc<AtomicUsize>,
}

pub fn write_error(error: io::Error) -> io::Error {
    io::Error::other(format!("Ошибка журнала: {error}"))
}

pub fn run_live(program: &OsStr, port: &OsStr, path: &OsStr) -> Result<(), Box<dyn Error>> {
    let (interface, address, watch) = usbpcap::locate_port(program, port)?;
    let file = File::create_new(path)?;
    let port = port.to_string_lossy();
    let output = Journal::start(file, &port, &interface, address)?;
    let journal = Arc::new(Mutex::new(output));
    let writer = Arc::clone(&journal);
    eprintln!("{port} -> {interface}, USB address {address}");
    let result = session::run_console(
        program,
        interface.as_ref(),
        None,
        address,
        Some(watch),
        move |event| {
            writer
                .lock()
                .map_err(|_| io::Error::other("Journal writer panicked"))?
                .record(&event)?;
            print_event(event)
        },
    );
    let reason = match &result {
        Ok(()) if session::console_interrupted() => "user_stop",
        Ok(()) => "source_ended",
        Err(_) => "capture_error",
    };
    let detail = result.as_ref().err().map(ToString::to_string);
    let finish = journal
        .lock()
        .map_err(|_| io::Error::other("Journal writer panicked"))?
        .finish(reason, detail.as_deref(), 0);
    if let (Err(_), Err(error)) = (&result, &finish) {
        eprintln!("Could not finish journal: {error}");
    }
    result?;
    Ok(finish?)
}

pub struct Journal<W> {
    output: W,
    records: u64,
    failed: bool,
}

impl<W: Write> Journal<W> {
    pub fn start(output: W, port: &str, interface: &str, address: u16) -> io::Result<Self> {
        let started = UNIX_EPOCH.elapsed().map_err(io::Error::other)?;
        let mut journal = Self {
            output,
            records: 0,
            failed: false,
        };
        journal.line(json!({
            "type": "session_start", "schema_version": 1, "monitor_version": env!("CARGO_PKG_VERSION"),
            "started_unix_ms": started.as_millis(), "com_port": port,
            "usb_interface": interface, "usb_address": address, "adapter_profile": "FT232R"
        }))?;
        Ok(journal)
    }

    pub fn record(&mut self, event: &Event) -> io::Result<()> {
        const HEX: &[u8] = b"0123456789ABCDEF";
        let mut hex = String::with_capacity(event.bytes.len() * 2);
        for &byte in &event.bytes {
            hex.push(HEX[(byte >> 4) as usize] as char);
            hex.push(HEX[(byte & 15) as usize] as char);
        }
        let seq = self.records + 1;
        self.line(json!({
            "type": "traffic", "seq": seq, "capture_unix_us": event.capture_unix_us,
            "relative_ns": event.nanos, "direction": event.direction.to_string(), "hex": hex,
        }))?;
        self.records = seq;
        Ok(())
    }

    pub fn finish(
        &mut self,
        reason: &str,
        error: Option<&str>,
        display_dropped: usize,
    ) -> io::Result<()> {
        if self.failed {
            // A partial line cannot be followed by a valid footer.
            return Ok(());
        }
        let mut footer = json!({
            "type": "session_end", "reason": reason, "traffic_records": self.records,
            "display_dropped": display_dropped,
        });
        if let Some(error) = error {
            footer["error"] = json!(error);
        }
        self.line(footer)
    }

    fn line(&mut self, value: Value) -> io::Result<()> {
        let result = self
            .output
            .write_all(format!("{value}\n").as_bytes())
            .and_then(|()| self.output.flush());
        self.failed |= result.is_err();
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pcap_file::pcap::{PcapReader, PcapWriter};
    use std::{fs, time::Duration};

    #[test]
    fn reports_a_failed_flush() {
        let output = io::BufWriter::new(&mut [][..]);
        assert!(Journal::start(output, "COM3", "USBPcap1", 2).is_err());
    }

    #[test]
    fn complete_lines_are_visible_before_finish_with_original_order_and_time() {
        let fixture = include_bytes!("../tests/fixtures/ft232r-a0.pcap");
        let mut reader = PcapReader::new(&fixture[..]).unwrap();
        let mut copy = PcapWriter::with_header(Vec::new(), reader.header()).unwrap();
        while let Some(packet) = reader.next_packet() {
            let mut packet = packet.unwrap();
            packet.timestamp += Duration::from_secs(1_798_563_558);
            copy.write_packet(&packet).unwrap();
        }
        let path = std::env::temp_dir().join(format!("usb-journal-{}.jsonl", std::process::id()));
        let mut journal =
            Journal::start(File::create_new(&path).unwrap(), "COM3", "USBPcap1", 2).unwrap();
        crate::capture::read_live(&copy.into_writer()[..], Some(1), 1, |event| {
            journal.record(&event)
        })
        .unwrap();
        let read = || fs::read_to_string(&path).unwrap();
        let running = read();
        journal.finish("user_stop", None, 7).unwrap();
        drop(journal);
        let finished = read();
        fs::remove_file(path).unwrap();

        let lines: Vec<Value> = running
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0]["schema_version"], 1);
        let tx = json!({"type":"traffic","seq":1,"capture_unix_us":1798563558000000_u64,
            "relative_ns":0,"direction":"TX","hex":"0103700000045EC9"});
        let rx = json!({"type":"traffic","seq":2,"capture_unix_us":1798563558001554_u64,
            "relative_ns":1554000,"direction":"RX","hex":"010308000000000000F03F91C7"});
        assert_eq!(&lines[1..], &[tx, rx]);
        let footer: Value = serde_json::from_str(finished.lines().last().unwrap()).unwrap();
        assert_eq!(footer["reason"], "user_stop");
        assert_eq!(footer["traffic_records"], 2);
        assert_eq!(footer["display_dropped"], 7);
    }
}
