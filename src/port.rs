use std::{
    ffi::OsStr,
    io,
    os::windows::ffi::OsStrExt,
    time::{Duration, Instant},
};

const CHECK_INTERVAL: Duration = Duration::from_millis(250);
const ERROR_INSUFFICIENT_BUFFER: i32 = 122;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn QueryDosDeviceW(name: *const u16, target: *mut u16, capacity: u32) -> u32;
}

pub struct PortWatch {
    pub end_reason: Option<&'static str>,
    label: String,
    name: Vec<u16>,
    initial_mapping: Vec<u16>,
    next_check: Instant,
}

impl PortWatch {
    pub fn new(port: &OsStr) -> io::Result<Self> {
        let label = port.to_string_lossy().to_ascii_uppercase();
        let name = wide_name(OsStr::new(&label));
        let initial_mapping = mapping(&name)?
            .ok_or_else(|| io::Error::other(format!("{label} is no longer available")))?;
        Ok(Self {
            end_reason: None,
            label,
            name,
            initial_mapping,
            next_check: Instant::now(),
        })
    }

    pub fn check(&mut self) -> io::Result<()> {
        let now = Instant::now();
        if now < self.next_check {
            return Ok(());
        }
        self.next_check = now + CHECK_INTERVAL;
        let (reason, message) = match mapping(&self.name)?.as_deref() {
            Some(current) if current == self.initial_mapping => return Ok(()),
            Some(_) => ("port_changed", "changed devices"),
            None => ("adapter_disconnected", "disconnected"),
        };
        self.end_reason = Some(reason);
        Err(io::Error::other(format!(
            "{} {message}. Capture stopped.",
            self.label
        )))
    }
}

fn wide_name(name: &OsStr) -> Vec<u16> {
    name.encode_wide().chain([0]).collect()
}

pub fn available() -> io::Result<Vec<String>> {
    let mut buffer = vec![0; 32_768];
    // SAFETY: null requests all names and the buffer holds the supplied count.
    let count =
        unsafe { QueryDosDeviceW(std::ptr::null(), buffer.as_mut_ptr(), buffer.len() as u32) };
    if count == 0 {
        return Err(io::Error::last_os_error());
    }
    let mut ports: Vec<u16> = buffer[..count as usize]
        .split(|&unit| unit == 0)
        .filter_map(|name| {
            String::from_utf16_lossy(name)
                .strip_prefix("COM")?
                .parse()
                .ok()
        })
        .collect();
    ports.sort_unstable();
    ports.dedup();
    Ok(ports
        .into_iter()
        .map(|number| format!("COM{number}"))
        .collect())
}

fn mapping(name: &[u16]) -> io::Result<Option<Vec<u16>>> {
    let mut buffer = vec![0; 256];
    loop {
        // SAFETY: name is NUL-terminated, and buffer has capacity for the supplied character count.
        let written =
            unsafe { QueryDosDeviceW(name.as_ptr(), buffer.as_mut_ptr(), buffer.len() as u32) };
        if written != 0 {
            // Older mappings can follow the current mapping in the returned list.
            buffer.truncate(written as usize);
            buffer.truncate(
                buffer
                    .iter()
                    .position(|&unit| unit == 0)
                    .unwrap_or(buffer.len()),
            );
            return Ok(Some(buffer));
        }
        let error = io::Error::last_os_error();
        if error.kind() == io::ErrorKind::NotFound {
            return Ok(None);
        }
        if error.raw_os_error() != Some(ERROR_INSUFFICIENT_BUFFER) || buffer.len() >= 32_768 {
            return Err(error);
        }
        buffer.resize(buffer.len() * 2, 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_windows_device_mapping_is_detected() {
        let name = wide_name(OsStr::new("USB-COM-MONITOR-RS-NONEXISTENT-DEVICE"));
        assert!(mapping(&name).unwrap().is_none());
    }
}
