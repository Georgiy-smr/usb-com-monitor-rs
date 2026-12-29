use std::{fs, path::PathBuf, process::Command};

#[test]
fn displays_only_uart_bytes_for_the_selected_device() {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/ft232r-a0.pcapng");
    let output = Command::new(env!("CARGO_BIN_EXE_usb-com-monitor-rs"))
        .arg(fixture)
        .args(["1", "1"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{:?}", output.stderr);
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        concat!(
            "0.000 ms TX 01 03 70 00 00 04 5E C9\n",
            "1.554 ms RX 01 03 08 00 00 00 00 00 00 F0 3F 91 C7\n"
        )
    );
}

#[test]
fn rejects_a_truncated_capture() {
    let fixture = include_bytes!("fixtures/ft232r-a0.pcapng");
    let path = std::env::temp_dir().join(format!(
        "usb-com-monitor-truncated-{}.pcapng",
        std::process::id()
    ));
    fs::write(&path, &fixture[..fixture.len() - 1]).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_usb-com-monitor-rs"))
        .arg(&path)
        .args(["1", "1"])
        .output();
    fs::remove_file(path).unwrap();
    let output = output.unwrap();
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
}
