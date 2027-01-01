# USB COM Monitor

USB COM Monitor displays USB serial traffic on Windows x64 while the device's control application continues to use the COM port. It captures traffic through USBPcap and shows TX and RX in hexadecimal. The tested setup uses an FTDI FT232R adapter (`0403:6001`) with ApmSensorManager. Compatibility with other control applications and USB serial adapters depends on the hardware.

## Prepare a USB flash drive

Download `usb-com-monitor-rs-windows-x64.zip` from [Releases](https://github.com/Georgiy-smr/usb-com-monitor-rs/releases) and extract it to the flash drive. Keep `USBPcapSetup-1.5.4.0.exe` next to `usb-com-monitor-rs.exe`. You can install USBPcap from the drive without an internet connection.

## Capture traffic

1. Double-click `usb-com-monitor-rs.exe` on the flash drive and approve the Windows administrator prompt. The monitor displays the path to `USBPcapCMD.exe` when it finds it.
2. If the driver is missing, click **Install 1.5.4.0** (**Установить 1.5.4.0**) and complete the USBPcap setup. The monitor checks again when setup exits. If the installer asks you to restart Windows, do so before capturing traffic.
3. Select the COM port. On `main`, logging is enabled by default. Enter a file name such as `capture-01` to save `capture-01.jsonl` next to the executable. Click **Choose folder…** (**Выбрать папку…**) to save it elsewhere. Clear **Record journal** (**Записывать журнал**) to capture without logging.
4. Click **Start** (**Старт**) and perform the action you want to monitor in the device's control application. Once you have the TX and RX traffic you need, click **Stop** (**Стоп**) and wait for capture to finish before unplugging the flash drive.

In Preview 3, enable **Record journal** (**Записывать журнал**) and enter the full path to a new `.jsonl` file, such as `E:\capture-01.jsonl`.

Use `tools\usb-com-monitor-cli.exe` for command-line diagnostics. If USBPcap is installed in a custom location, run `tools\usb-com-monitor-cli.exe gui "D:\path\to\USBPcapCMD.exe"` from an administrator terminal. The prebuilt monitor runs without Rust installed.

The USBPcap source code and licenses are available in `usbpcap-src-incl-pdb-1.5.4.0.7z` next to the ZIP on the release page. [Upstream USBPcap 1.5.4.0 release](https://github.com/desowin/usbpcap/releases/tag/1.5.4.0)
