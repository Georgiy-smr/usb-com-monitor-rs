use std::{
    env,
    ffi::{OsStr, OsString},
    io,
    os::windows::process::CommandExt,
    path::PathBuf,
    process::Command,
};

use crate::{port::PortWatch, session::CREATE_NO_WINDOW};

pub fn installed_program() -> Option<OsString> {
    let roots = ["ProgramW6432", "ProgramFiles", "ProgramFiles(x86)"]
        .into_iter()
        .filter_map(env::var_os)
        .map(PathBuf::from);
    find_program(roots).map(PathBuf::into_os_string)
}

fn find_program(roots: impl IntoIterator<Item = PathBuf>) -> Option<PathBuf> {
    roots
        .into_iter()
        .filter(|root| root.is_absolute())
        .flat_map(|root| {
            [
                root.join(r"USBPcap\USBPcapCMD.exe"),
                root.join(r"Wireshark\extcap\USBPcapCMD.exe"),
            ]
        })
        .find(|path| path.is_file())
}

pub fn locate_port(program: &OsStr, port: &OsStr) -> io::Result<(String, u16, PortWatch)> {
    let watch = PortWatch::new(port);
    let port = port.to_string_lossy().to_ascii_uppercase();
    if !port.strip_prefix("COM").is_some_and(|number| {
        !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit())
    }) {
        return Err(io::Error::other("Expected a COM port name such as COM3"));
    }

    let listing = extcap(program, &["--extcap-interfaces"])?;
    let mut configs = Vec::new();
    for line in listing
        .lines()
        .filter(|line| line.starts_with("interface "))
    {
        let Some(interface) = field(line, "value") else {
            continue;
        };
        let config = extcap(
            program,
            &["--extcap-interface", interface, "--extcap-config"],
        )?;
        configs.push((interface, config));
    }
    if configs.is_empty() {
        return Err(io::Error::other(
            "USBPcapCMD found no capture interfaces. Check the USBPcap driver installation and restart Windows if the installer requested it.",
        ));
    }
    let (interface, address) = select(&port, &configs)?;
    let mut watch = watch?;
    watch.check()?;
    Ok((interface, address, watch))
}

fn extcap(program: &OsStr, args: &[&str]) -> io::Result<String> {
    let output = Command::new(program)
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()?;
    if !output.status.success() {
        return Err(io::Error::other(format!(
            "USBPcapCMD {args:?} failed with {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn select(port: &str, configs: &[(&str, String)]) -> io::Result<(String, u16)> {
    let mut found = None;
    for (interface, config) in configs {
        let rows = config
            .lines()
            .filter(|line| line.starts_with("value {arg=99}"));
        for line in rows.clone() {
            let label = field(line, "display").unwrap_or_default().trim_end();
            let name = label
                .strip_suffix(')')
                .and_then(|label| label.rsplit_once('('));
            if !name.is_some_and(|(_, name)| name.eq_ignore_ascii_case(port)) {
                continue;
            }
            // USBPcap gives selectable devices their address as the ID and uses
            // <address>_<node> for Windows child devices such as a COM port.
            let id = field(line, "value").unwrap_or_default();
            let address = id.split('_').next().unwrap_or_default();
            let selectable = rows.clone().any(|row| {
                field(row, "value") == Some(address) && field(row, "enabled") == Some("true")
            });
            let usb_address = address
                .parse::<u16>()
                .ok()
                .filter(|value| (1..=127).contains(value));
            let Some(usb_address) = usb_address.filter(|_| selectable) else {
                return Err(io::Error::other(format!(
                    "{port} has no selectable USB address on {interface}"
                )));
            };
            if found
                .replace((interface.to_string(), usb_address))
                .is_some()
            {
                return Err(io::Error::other(format!(
                    "{port} matches multiple USBPcap devices"
                )));
            }
        }
    }
    found.ok_or_else(|| io::Error::other(format!("No USBPcap device found for {port}")))
}

fn field<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    line.split('{').skip(1).find_map(|part| {
        let (name, value) = part.split_once('}')?.0.split_once('=')?;
        (name == key).then_some(value)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_both_installer_layouts_and_ignores_missing_files() -> io::Result<()> {
        let root = env::temp_dir().join(format!("usbpcap-discovery-{}", std::process::id()));
        std::fs::create_dir(&root)?;
        let result = (|| {
            assert_eq!(find_program([root.clone()]), None);
            for layout in [r"Wireshark\extcap", "USBPcap"] {
                let directory = root.join(layout);
                std::fs::create_dir_all(&directory)?;
                let executable = directory.join("USBPcapCMD.exe");
                std::fs::write(&executable, [])?;
                assert_eq!(find_program([root.clone()]), Some(executable));
            }
            Ok(())
        })();
        let cleanup = std::fs::remove_dir_all(&root);
        result.and(cleanup)
    }

    const CONFIG: &str = concat!(
        "value {arg=99}{value=4}{display=[4] USB Serial Converter}{enabled=true}\n",
        "value {arg=99}{value=4_1}{display=USB Serial Port (COM3)}{enabled=false}{parent=4}\n",
        "value {arg=99}{value=7}{display=[7] USB Serial Converter}{enabled=true}\n",
        "value {arg=99}{value=7_1}{display=USB Serial Port (COM30)}{enabled=false}{parent=7}\n"
    );

    #[test]
    fn resolves_only_the_exact_port() {
        let configs = [("USBPcap2", CONFIG.to_owned())];
        assert_eq!(select("COM3", &configs).unwrap(), ("USBPcap2".into(), 4));
        assert!(select("COM4", &configs).is_err());
    }

    #[test]
    fn rejects_ambiguous_or_unselectable_devices() {
        let configs = [
            ("USBPcap1", CONFIG.to_owned()),
            ("USBPcap2", CONFIG.to_owned()),
        ];
        assert!(
            select("COM3", &configs)
                .unwrap_err()
                .to_string()
                .contains("multiple")
        );
        let configs = [(
            "USBPcap2",
            CONFIG.replace("{value=4}{display", "{value=5}{display"),
        )];
        assert!(
            select("COM3", &configs)
                .unwrap_err()
                .to_string()
                .contains("no selectable")
        );
    }
}
