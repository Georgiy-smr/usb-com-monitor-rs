use std::{
    ffi::OsStr,
    io,
    os::windows::{
        ffi::OsStrExt,
        io::{FromRawHandle, OwnedHandle},
    },
    path::Path,
};

use windows_sys::{
    Win32::UI::{
        Shell::{SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW},
        WindowsAndMessaging::SW_SHOWNORMAL,
    },
    w,
};

pub fn launch(path: &Path, parameters: Option<&OsStr>) -> io::Result<OwnedHandle> {
    let executable: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    let parameters = parameters.map(|value| value.encode_wide().chain([0]).collect::<Vec<_>>());
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpVerb: w!("runas"),
        lpFile: executable.as_ptr(),
        lpParameters: parameters
            .as_ref()
            .map_or(std::ptr::null(), |value| value.as_ptr()),
        nShow: SW_SHOWNORMAL,
        ..Default::default()
    };
    // SAFETY: info has the required size, and the wide strings live through the call.
    if unsafe { ShellExecuteExW(&mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    if info.hProcess.is_null() {
        return Err(io::Error::other("Windows не вернула дескриптор процесса."));
    }
    // SAFETY: SEE_MASK_NOCLOSEPROCESS transfers the non-null process handle to this caller.
    Ok(unsafe { OwnedHandle::from_raw_handle(info.hProcess) })
}
