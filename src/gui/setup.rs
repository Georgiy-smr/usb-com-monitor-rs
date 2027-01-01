use std::{
    env,
    ffi::OsString,
    io,
    os::windows::{
        ffi::OsStrExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::{Path, PathBuf},
    ptr::null_mut,
    time::Duration,
};

use eframe::egui;
use windows_sys::{
    Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, WAIT_OBJECT_0, WAIT_TIMEOUT},
        System::{
            Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RegGetValueW},
            Threading::WaitForSingleObject,
        },
        UI::Shell::{
            SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW,
        },
    },
    w,
};

use crate::usbpcap;

const INSTALLER: &str = "USBPcapSetup-1.5.4.0.exe";

pub(super) fn prepare(program: Option<OsString>) -> (Option<OsString>, Option<Setup>) {
    if program.is_some() {
        return (program, None);
    }
    let (installer, message) = match check() {
        Ok(Some(program)) => return (Some(program), None),
        Ok(None) => match env::current_exe()
            .ok()
            .map(|exe| exe.with_file_name(INSTALLER))
        {
            Some(path) if path.is_file() => (
                Some(path),
                format!("Для захвата нужен USBPcap. Запустить {INSTALLER}?"),
            ),
            _ => (
                None,
                format!(
                    "USBPcap не установлен. Распакуйте {INSTALLER} рядом с монитором и запустите монитор снова."
                ),
            ),
        },
        Err(error) => (None, error.to_string()),
    };
    (
        None,
        Some(Setup {
            open: true,
            installer,
            process: None,
            message,
        }),
    )
}

pub(super) struct Setup {
    pub open: bool,
    installer: Option<PathBuf>,
    process: Option<OwnedHandle>,
    message: String,
}

impl Setup {
    pub fn show(&mut self, ctx: &egui::Context) -> Option<OsString> {
        if let Some(process) = &self.process {
            // SAFETY: the owned process handle is valid, and timeout zero only polls.
            match unsafe { WaitForSingleObject(process.as_raw_handle(), 0) } {
                WAIT_TIMEOUT => ctx.request_repaint_after(Duration::from_millis(250)),
                WAIT_OBJECT_0 => {
                    self.process = None;
                    match check() {
                        Ok(Some(program)) => return Some(program),
                        Ok(None) => self.message = "Установка не завершена. Если установщик запросил перезагрузку, перезагрузите Windows перед повторным запуском монитора.".into(),
                        Err(error) => self.message = error.to_string(),
                    }
                }
                _ => {
                    self.message = format!(
                        "Не удалось проверить завершение установки: {}",
                        io::Error::last_os_error()
                    );
                    self.process = None;
                }
            }
        }
        if !self.open {
            return None;
        }
        let response = egui::Modal::new(egui::Id::new("usbpcap_setup")).show(ctx, |ui| {
            ui.set_max_width(430.0);
            ui.heading("Установка USBPcap");
            ui.label(&self.message);
            ui.horizontal(|ui| {
                if self.process.is_none() {
                    if let Some(installer) = &self.installer
                        && ui.button("Установить 1.5.4.0").clicked()
                    {
                        match launch(installer) {
                            Ok(process) => {
                                self.process = Some(process);
                                self.message = "Завершите установку в окне USBPcap.".into();
                                ctx.request_repaint_after(Duration::from_millis(250));
                            }
                            Err(error) => self.message = format!("Установщик не запущен: {error}"),
                        }
                    }
                    if self.process.is_none() && ui.button("Закрыть").clicked() {
                        self.open = false;
                    }
                }
            });
        });
        if self.process.is_none() && response.should_close() {
            self.open = false;
        }
        None
    }
}

fn check() -> io::Result<Option<OsString>> {
    let mut size = 0;
    // SAFETY: the subkey and value names are NUL-terminated. A null output requests the size.
    let result = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!(r"SYSTEM\CurrentControlSet\Services\USBPcap"),
            w!("Type"),
            RRF_RT_REG_DWORD,
            null_mut(),
            null_mut(),
            &mut size,
        )
    };
    match result {
        0 => usbpcap::installed_program().map(Some).ok_or_else(|| {
            io::Error::other("Драйвер USBPcap зарегистрирован, но USBPcapCMD.exe не найден. Проверьте установку или укажите путь к USBPcapCMD.exe командой gui.")
        }),
        ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Ok(None),
        error => Err(io::Error::other(format!("Не удалось проверить USBPcap: {}", io::Error::from_raw_os_error(error as i32)))),
    }
}

fn launch(path: &Path) -> io::Result<OwnedHandle> {
    let executable: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpVerb: w!("runas"),
        lpFile: executable.as_ptr(),
        nShow: 1,
        ..Default::default()
    };
    // SAFETY: info has the required size, and the wide strings live through the call.
    if unsafe { ShellExecuteExW(&mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    if info.hProcess.is_null() {
        return Err(io::Error::other("Windows не вернула процесс установщика."));
    }
    // SAFETY: SEE_MASK_NOCLOSEPROCESS transfers the non-null process handle to this caller.
    Ok(unsafe { OwnedHandle::from_raw_handle(info.hProcess) })
}
