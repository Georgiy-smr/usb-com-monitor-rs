#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    use std::{process::ExitCode, ptr::null_mut};
    use windows_sys::{
        Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MessageBoxW},
        w,
    };

    match usb_com_monitor_rs::run_elevated_monitor() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            let message: Vec<_> = format!("Не удалось открыть монитор.\n{error}")
                .encode_utf16()
                .chain([0])
                .collect();
            // SAFETY: the caption and message are NUL-terminated and live through the call.
            unsafe {
                MessageBoxW(
                    null_mut(),
                    message.as_ptr(),
                    w!("USB COM Monitor"),
                    MB_ICONERROR,
                );
            }
            ExitCode::FAILURE
        }
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("USB COM Monitor GUI requires Windows.");
}
