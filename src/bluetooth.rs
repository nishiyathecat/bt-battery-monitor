use std::collections::HashMap;
use std::mem::size_of;
use std::ptr::null_mut;

use windows_sys::core::GUID;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInfo, SetupDiGetClassDevsW,
    SetupDiGetDeviceInstanceIdW, SetupDiGetDevicePropertyW, DIGCF_ALLCLASSES, DIGCF_PRESENT,
    HDEVINFO, SP_DEVINFO_DATA,
};
use windows_sys::Win32::Devices::Properties::{
    DEVPROPKEY, DEVPROPTYPE, DEVPROP_TYPE_BOOLEAN, DEVPROP_TYPE_BYTE, DEVPROP_TYPE_STRING,
};
use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;

const DEVPKEY_BLUETOOTH_BATTERY: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0x104EA319_6EE2_4701_BD47_8DDBF425BBE5),
    pid: 2,
};

const DEVPKEY_BLUETOOTH_IS_CONNECTED: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0x83DA6326_97A6_4088_9453_A1923F573B29),
    pid: 15,
};

const DEVPKEY_AEP_IS_CONNECTED: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0xA35996AB_11CF_4935_8B61_A6761081ECDF),
    pid: 7,
};

const DEVPKEY_FRIENDLY_NAME: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0xA45C254E_DF1C_4EFD_8020_67D146A850E0),
    pid: 14,
};

const DEVPKEY_DEVICE_CLASS: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0xA45C254E_DF1C_4EFD_8020_67D146A850E0),
    pid: 9,
};

const DEVPKEY_NAME: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0xB725F130_47EF_101A_A5F1_02608C9EEBAC),
    pid: 10,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceKind {
    Mouse,
    Headset,
    Keyboard,
    Gamepad,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BtDeviceBattery {
    pub name: String,
    pub battery: u8,
    pub kind: DeviceKind,
}

/// Queries all currently connected Bluetooth devices that expose a PnP battery level.
pub fn query_bluetooth_batteries() -> Vec<BtDeviceBattery> {
    let dev_info: HDEVINFO = unsafe {
        SetupDiGetClassDevsW(
            null_mut(),
            null_mut(),
            null_mut(),
            DIGCF_ALLCLASSES | DIGCF_PRESENT,
        )
    };

    if dev_info == INVALID_HANDLE_VALUE as isize {
        return Vec::new();
    }

    let mut devices: HashMap<String, (u8, DeviceKind)> = HashMap::new();
    let mut index: u32 = 0;

    loop {
        let mut dev_data = SP_DEVINFO_DATA {
            cbSize: size_of::<SP_DEVINFO_DATA>() as u32,
            ClassGuid: GUID::from_u128(0),
            DevInst: 0,
            Reserved: 0,
        };

        let ok = unsafe { SetupDiEnumDeviceInfo(dev_info, index, &mut dev_data) };
        if ok == 0 {
            break;
        }
        index += 1;

        let Some(instance_id) = get_instance_id(dev_info, &mut dev_data) else {
            continue;
        };
        if !instance_id.to_ascii_uppercase().contains("BTH") {
            continue;
        }

        let Some(battery) = get_battery_byte(dev_info, &mut dev_data) else {
            continue;
        };

        // Skip devices that are paired/cached in PnP but currently disconnected
        if !is_device_connected(dev_info, &mut dev_data) {
            continue;
        }

        let name = get_string_prop(dev_info, &mut dev_data, &DEVPKEY_FRIENDLY_NAME)
            .or_else(|| get_string_prop(dev_info, &mut dev_data, &DEVPKEY_NAME))
            .unwrap_or_else(|| "Bluetooth Device".to_string());

        let class_name = get_string_prop(dev_info, &mut dev_data, &DEVPKEY_DEVICE_CLASS)
            .unwrap_or_default();

        let clean_name = clean_device_name(&name);
        let kind = detect_device_kind(&clean_name, &class_name, &instance_id);

        devices
            .entry(clean_name)
            .and_modify(|(existing_bat, existing_kind)| {
                if *existing_bat == 0 && battery > 0 {
                    *existing_bat = battery;
                }
                if *existing_kind == DeviceKind::Other && kind != DeviceKind::Other {
                    *existing_kind = kind;
                }
            })
            .or_insert((battery, kind));
    }

    unsafe {
        SetupDiDestroyDeviceInfoList(dev_info);
    }

    let mut result: Vec<BtDeviceBattery> = devices
        .into_iter()
        .map(|(name, (battery, kind))| BtDeviceBattery {
            name,
            battery,
            kind,
        })
        .collect();
    result.sort_by(|a, b| a.name.cmp(&b.name));
    result
}

fn detect_device_kind(name: &str, class_name: &str, instance_id: &str) -> DeviceKind {
    let n = name.to_ascii_lowercase();
    let c = class_name.to_ascii_lowercase();
    let id = instance_id.to_ascii_lowercase();

    // Check device class first
    if c == "mouse" {
        return DeviceKind::Mouse;
    }
    if c == "keyboard" {
        return DeviceKind::Keyboard;
    }
    if c == "audioendpoint" || c == "media" {
        return DeviceKind::Headset;
    }

    // Mouse keywords (common brands/models + generic)
    let mouse_keywords = [
        "mouse", "em625", "mx master", "mx anywhere", "g pro", "viper", "deathadder",
        "basilisk", "superlight", "aerox", "mamba", "orochi", "trackball",
    ];
    if mouse_keywords.iter().any(|k| n.contains(k)) {
        return DeviceKind::Mouse;
    }

    // Headset / Earbuds / Audio keywords
    let headset_keywords = [
        "head", "ear", "pod", "bud", "soul", "s-live", "live", "audio", "mic", "wh-",
        "wf-", "qc", "airpods", "jbl", "bose", "marshall", "edifier", "anker", "soundcore",
        "beats", "sennheiser", "hyperx", "cloud", "arctis", "kraken", "barracuda",
    ];
    if headset_keywords.iter().any(|k| n.contains(k)) || id.contains("bthhf") {
        return DeviceKind::Headset;
    }

    // Keyboard keywords
    let keyboard_keywords = ["keyboard", "keychron", "kbd", "anne pro", "nuphy", "rk61", "mx keys"];
    if keyboard_keywords.iter().any(|k| n.contains(k)) {
        return DeviceKind::Keyboard;
    }

    // Gamepad keywords
    let gamepad_keywords = ["controller", "xbox", "dualsense", "dualshock", "gamepad", "8bitdo"];
    if gamepad_keywords.iter().any(|k| n.contains(k)) {
        return DeviceKind::Gamepad;
    }

    DeviceKind::Other
}

fn clean_device_name(raw: &str) -> String {
    raw.trim()
        .trim_end_matches(" Hands-Free AG Audio")
        .trim_end_matches(" Stereo")
        .trim()
        .to_string()
}

fn get_instance_id(dev_info: HDEVINFO, dev_data: &mut SP_DEVINFO_DATA) -> Option<String> {
    let mut buf = [0u16; 512];
    let mut required = 0u32;
    let ok = unsafe {
        SetupDiGetDeviceInstanceIdW(
            dev_info,
            dev_data,
            buf.as_mut_ptr(),
            buf.len() as u32,
            &mut required,
        )
    };
    if ok == 0 {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..len]))
}

fn is_device_connected(dev_info: HDEVINFO, dev_data: &mut SP_DEVINFO_DATA) -> bool {
    if let Some(conn) = get_bool_prop(dev_info, dev_data, &DEVPKEY_BLUETOOTH_IS_CONNECTED) {
        return conn;
    }
    if let Some(conn) = get_bool_prop(dev_info, dev_data, &DEVPKEY_AEP_IS_CONNECTED) {
        return conn;
    }
    true
}

fn get_bool_prop(
    dev_info: HDEVINFO,
    dev_data: &mut SP_DEVINFO_DATA,
    key: &DEVPROPKEY,
) -> Option<bool> {
    let mut prop_type: DEVPROPTYPE = 0;
    let mut buf = [0u8; 4];
    let mut required = 0u32;

    let ok = unsafe {
        SetupDiGetDevicePropertyW(
            dev_info,
            dev_data,
            key,
            &mut prop_type,
            buf.as_mut_ptr(),
            buf.len() as u32,
            &mut required,
            0,
        )
    };

    if ok != 0 && prop_type == DEVPROP_TYPE_BOOLEAN && required >= 1 {
        return Some(buf[0] != 0);
    }
    None
}

fn get_battery_byte(dev_info: HDEVINFO, dev_data: &mut SP_DEVINFO_DATA) -> Option<u8> {
    let mut prop_type: DEVPROPTYPE = 0;
    let mut buf = [0u8; 4];
    let mut required = 0u32;

    let ok = unsafe {
        SetupDiGetDevicePropertyW(
            dev_info,
            dev_data,
            &DEVPKEY_BLUETOOTH_BATTERY,
            &mut prop_type,
            buf.as_mut_ptr(),
            buf.len() as u32,
            &mut required,
            0,
        )
    };

    if ok != 0 && prop_type == DEVPROP_TYPE_BYTE && required >= 1 {
        let val = buf[0];
        if val <= 100 {
            return Some(val);
        }
    }
    None
}

fn get_string_prop(
    dev_info: HDEVINFO,
    dev_data: &mut SP_DEVINFO_DATA,
    key: &DEVPROPKEY,
) -> Option<String> {
    let mut prop_type: DEVPROPTYPE = 0;
    let mut buf = [0u8; 512];
    let mut required = 0u32;

    let ok = unsafe {
        SetupDiGetDevicePropertyW(
            dev_info,
            dev_data,
            key,
            &mut prop_type,
            buf.as_mut_ptr(),
            buf.len() as u32,
            &mut required,
            0,
        )
    };

    if ok == 0 || prop_type != DEVPROP_TYPE_STRING || required < 2 {
        return None;
    }

    let u16_len = (required as usize).min(buf.len()) / 2;
    let words: Vec<u16> = buf[..u16_len * 2]
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .take_while(|&w| w != 0)
        .collect();

    if words.is_empty() {
        None
    } else {
        Some(String::from_utf16_lossy(&words))
    }
}
