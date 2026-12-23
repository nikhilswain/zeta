// SPDX-License-Identifier: GPL-3.0-or-later
//! USB and Bluetooth devices Windows sees right now, read from SetupAPI
//! (read only): the devices themselves, not their hubs, interfaces or
//! Bluetooth services.

mod power;
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    DIGCF_ALLCLASSES, DIGCF_PRESENT, SETUP_DI_REGISTRY_PROPERTY, SP_DEVINFO_DATA, SPDRP_CLASS,
    SPDRP_DEVICEDESC, SPDRP_ENUMERATOR_NAME, SPDRP_FRIENDLYNAME, SPDRP_HARDWAREID, SPDRP_MFG,
    SPDRP_SERVICE, SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInfo, SetupDiGetClassDevsW,
    SetupDiGetDevicePropertyW, SetupDiGetDeviceRegistryPropertyW,
};
use windows::Win32::Devices::Properties::{DEVPKEY_Device_BusReportedDeviceDesc, DEVPROPTYPE};
use windows::Win32::Foundation::HWND;
use windows::core::PCWSTR;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Bus {
    Usb,
    Bluetooth,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    pub name: String,
    pub kind: &'static str,
    pub maker: String,
    pub bus: Bus,
    pub connected: Option<bool>,
    pub percent: Option<u8>,
}

/// Which bus a device node counts on, or `None` for one a person would not
/// call a device: hubs, a device's interfaces (`&MI_`), Bluetooth services.
pub fn bus_of(enumerator: &str, hardware_id: &str, service: &str) -> Option<Bus> {
    let hw = hardware_id.to_ascii_uppercase();
    let service = service.to_ascii_lowercase();
    match enumerator.to_ascii_uppercase().as_str() {
        "USB" if hw.contains("&MI_") || hw.contains("ROOT_HUB") => None,
        "USB" if service.starts_with("usbhub") => None,
        "USB" => Some(Bus::Usb),
        "BTHENUM" if hw.starts_with("BTHENUM\\DEV_") => Some(Bus::Bluetooth),
        "BTHLE" if hw.starts_with("BTHLE\\DEV_") => Some(Bus::Bluetooth),
        _ => None,
    }
}

/// A plain word for what it is, from its setup class and driver.
pub fn kind_of(bus: Bus, class: &str, service: &str) -> &'static str {
    if service.eq_ignore_ascii_case("usbstor") || service.eq_ignore_ascii_case("uaspstor") {
        return "Storage";
    }
    match (bus, class.to_ascii_lowercase().as_str()) {
        (Bus::Bluetooth, _) => "Paired",
        (_, "hidclass" | "keyboard" | "mouse") => "Input",
        (_, "media" | "audioendpoint") => "Audio",
        (_, "camera" | "image") => "Camera",
        (_, "wpd") => "Phone or player",
        (_, "net") => "Network",
        (_, "ports") => "Serial port",
        (_, "printer") => "Printer",
        (_, "bluetooth") => "Bluetooth adapter",
        (_, "diskdrive") => "Storage",
        _ => "Device",
    }
}

/// A composite device's class says only "USB": guess from its name instead.
pub fn kind_from_name(name: &str) -> Option<&'static str> {
    let n = name.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| n.contains(w));
    if has(&["cam", "uvc"]) {
        Some("Camera")
    } else if has(&["headset", "headphone", "speaker", "audio", "mic"]) {
        Some("Audio")
    } else if has(&["keyboard", "mouse", "receiver", "gamepad", "controller"]) {
        Some("Input")
    } else if has(&["wireless", "wi-fi", "wifi", "wlan", "bluetooth"]) {
        Some("Wireless adapter")
    } else {
        None
    }
}

fn utf16_text(buf: &[u8]) -> String {
    let wide: Vec<u16> = buf
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&c| u16::from_le_bytes(c))
        .take_while(|&c| c != 0)
        .collect();
    String::from_utf16_lossy(&wide).trim().to_string()
}

/// Every USB and Bluetooth device present, sorted by bus, then name.
pub fn present() -> Vec<Device> {
    let mut out = Vec::new();
    let mut levels = power::Levels::default();
    // SAFETY: a device list we own and destroy below; each property read
    // goes into a local buffer of the length passed.
    unsafe {
        let Ok(set) = SetupDiGetClassDevsW(
            None,
            PCWSTR::null(),
            HWND::default(),
            DIGCF_PRESENT | DIGCF_ALLCLASSES,
        ) else {
            return Vec::new();
        };
        let text = |data: &SP_DEVINFO_DATA, what: SETUP_DI_REGISTRY_PROPERTY| {
            let mut buf = [0u8; 1024];
            SetupDiGetDeviceRegistryPropertyW(set, data, what, None, Some(&mut buf), None)
                .map(|()| utf16_text(&buf))
                .unwrap_or_default()
        };
        let mut index = 0;
        loop {
            let mut data = SP_DEVINFO_DATA {
                cbSize: size_of::<SP_DEVINFO_DATA>() as u32,
                ..Default::default()
            };
            if SetupDiEnumDeviceInfo(set, index, &mut data).is_err() {
                break;
            }
            index += 1;
            let service = text(&data, SPDRP_SERVICE);
            let enumerator = text(&data, SPDRP_ENUMERATOR_NAME);
            let bus = bus_of(&enumerator, &text(&data, SPDRP_HARDWAREID), &service);
            if bus.is_none() && !enumerator.starts_with("BTH") && enumerator != "HID" {
                continue;
            }
            let (id, percent) = levels.read(set, &data, bus.is_some());
            let Some(bus) = bus else { continue };
            let connected = match bus {
                Bus::Usb => Some(true),
                Bus::Bluetooth => power::connected(set, &data),
            };
            let reported = {
                let mut buf = [0u8; 512];
                let mut kind = DEVPROPTYPE::default();
                SetupDiGetDevicePropertyW(
                    set,
                    &data,
                    &DEVPKEY_Device_BusReportedDeviceDesc,
                    &mut kind,
                    Some(&mut buf),
                    None,
                    0,
                )
                .map(|()| utf16_text(&buf))
                .unwrap_or_default()
            };
            let name = [
                text(&data, SPDRP_FRIENDLYNAME),
                reported,
                text(&data, SPDRP_DEVICEDESC),
            ]
            .into_iter()
            .find(|n| !n.is_empty())
            .unwrap_or_default();
            if name.is_empty() {
                continue;
            }
            let maker = text(&data, SPDRP_MFG);
            let kind = match kind_of(bus, &text(&data, SPDRP_CLASS), &service) {
                "Device" => kind_from_name(&name).unwrap_or("Device"),
                kind => kind,
            };
            out.push((
                id,
                Device {
                    connected,
                    percent,
                    kind,
                    maker: if maker.starts_with('(') {
                        String::new()
                    } else {
                        maker
                    },
                    name,
                    bus,
                },
            ));
        }
        let _ = SetupDiDestroyDeviceInfoList(set);
    }
    let mut out = out
        .into_iter()
        .map(|(id, mut device)| {
            device.percent = device.percent.or_else(|| levels.get(id));
            device
        })
        .collect::<Vec<_>>();
    out.sort_by_key(|d| (d.bus, d.name.to_lowercase()));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn devices_not_their_hubs_interfaces_or_services() {
        let usb = "USB\\VID_046D&PID_C52B&REV_1211";
        assert_eq!(bus_of("USB", usb, "usbccgp"), Some(Bus::Usb));
        assert_eq!(
            bus_of("USB", "USB\\VID_046D&PID_C52B&MI_00", "HidUsb"),
            None
        );
        assert_eq!(bus_of("USB", "USB\\ROOT_HUB30&VID8086", "USBHUB3"), None);
        assert_eq!(bus_of("USB", "USB\\VID_05E3&PID_0610", "USBHUB3"), None);
        assert_eq!(
            bus_of("BTHENUM", "BTHENUM\\Dev_A0B1C2D3E4F5", "BthEnum"),
            Some(Bus::Bluetooth)
        );
        assert_eq!(
            bus_of(
                "BTHENUM",
                "BTHENUM\\{0000110b-0000-1000-8000-00805f9b34fb}_VID",
                "BthA2dp"
            ),
            None
        );
        assert_eq!(
            bus_of("BTHLE", "BTHLE\\Dev_c0ffee000001", ""),
            Some(Bus::Bluetooth)
        );
        assert_eq!(bus_of("PCI", "PCI\\VEN_8086", "pci"), None);
    }

    #[test]
    fn kinds_in_plain_words() {
        assert_eq!(kind_of(Bus::Usb, "USB", "USBSTOR"), "Storage");
        assert_eq!(kind_of(Bus::Usb, "HIDClass", "HidUsb"), "Input");
        assert_eq!(kind_of(Bus::Usb, "Camera", "usbvideo"), "Camera");
        assert_eq!(kind_of(Bus::Usb, "USB", "usbccgp"), "Device");
        assert_eq!(kind_of(Bus::Bluetooth, "Bluetooth", "BthEnum"), "Paired");
        assert_eq!(kind_from_name("USB2.0 HD UVC WebCam"), Some("Camera"));
        assert_eq!(kind_from_name("Wireless_Device"), Some("Wireless adapter"));
        assert_eq!(kind_from_name("Flash Disk"), None);
    }

    #[test]
    fn reads_what_is_plugged_in() {
        // Every PC has some USB device or none; only the shape is checked.
        for d in present() {
            assert!(!d.name.is_empty());
            assert!(d.percent.is_none_or(|value| value <= 100));
        }
    }
}
