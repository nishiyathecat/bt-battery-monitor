#![windows_subsystem = "windows"]

mod bluetooth;
mod icon;

use std::cell::RefCell;
use std::mem::size_of;
use std::ptr::null_mut;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyMenu,
    DispatchMessageW, GetCursorPos, GetMessageW, KillTimer, PostQuitMessage, RegisterClassW,
    SetForegroundWindow, SetTimer, TrackPopupMenu, TranslateMessage, HICON, MF_GRAYED,
    MF_SEPARATOR, MF_STRING, MSG, TPM_BOTTOMALIGN, TPM_LEFTALIGN, WM_APP, WM_COMMAND, WM_DESTROY,
    WM_DEVICECHANGE, WM_RBUTTONUP, WM_TIMER, WNDCLASSW,
};

use bluetooth::{query_bluetooth_batteries, BtDeviceBattery};
use icon::{create_device_battery_icon, create_fallback_icon};

const WM_TRAYICON: u32 = WM_APP + 1;
const TIMER_REFRESH_ID: usize = 1;
const REFRESH_INTERVAL_MS: u32 = 10_000;

const CMD_REFRESH: usize = 1001;
const CMD_EXIT: usize = 1002;

struct TrayEntry {
    id: u32,
    hicon: HICON,
}

struct AppState {
    hwnd: HWND,
    entries: Vec<TrayEntry>,
    devices: Vec<BtDeviceBattery>,
}

thread_local! {
    static STATE: RefCell<Option<AppState>> = const { RefCell::new(None) };
}

fn main() {
    unsafe {
        let hinstance = GetModuleHandleW(null_mut());
        let class_name: Vec<u16> = "BtBatteryTrayClass\0".encode_utf16().collect();

        let wc = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: null_mut(),
            hCursor: null_mut(),
            hbrBackground: null_mut(),
            lpszMenuName: null_mut(),
            lpszClassName: class_name.as_ptr(),
        };

        RegisterClassW(&wc);

        let hwnd = CreateWindowExW(
            0,
            class_name.as_ptr(),
            class_name.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            hinstance,
            null_mut(),
        );

        if hwnd.is_null() {
            return;
        }

        STATE.with(|cell| {
            *cell.borrow_mut() = Some(AppState {
                hwnd,
                entries: Vec::new(),
                devices: Vec::new(),
            });
        });

        refresh_tray_icons();
        SetTimer(hwnd, TIMER_REFRESH_ID, REFRESH_INTERVAL_MS, None);

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

fn refresh_tray_icons() {
    let devices = query_bluetooth_batteries();

    STATE.with(|cell| {
        let mut guard = cell.borrow_mut();
        let Some(state) = guard.as_mut() else {
            return;
        };

        // Skip icon rebuild if nothing changed
        if !state.entries.is_empty() && state.devices == devices {
            return;
        }

        clear_tray_entries(state.hwnd, &mut state.entries);

        if devices.is_empty() {
            if let Some(hicon) = create_fallback_icon() {
                add_tray_icon(state.hwnd, 1, hicon, "Không có thiết bị Bluetooth nào báo % pin");
                state.entries.push(TrayEntry { id: 1, hicon });
            }
        } else {
            for (idx, dev) in devices.iter().enumerate() {
                let id = (idx as u32) + 1;
                if let Some(hicon) = create_device_battery_icon(dev.kind, dev.battery) {
                    let tip = format!("{}: {}%", dev.name, dev.battery);
                    add_tray_icon(state.hwnd, id, hicon, &tip);
                    state.entries.push(TrayEntry { id, hicon });
                }
            }
        }

        state.devices = devices;
    });
}

fn clear_tray_entries(hwnd: HWND, entries: &mut Vec<TrayEntry>) {
    unsafe {
        for entry in entries.drain(..) {
            let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
            nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
            nid.hWnd = hwnd;
            nid.uID = entry.id;
            Shell_NotifyIconW(NIM_DELETE, &nid);
            DestroyIcon(entry.hicon);
        }
    }
}

fn add_tray_icon(hwnd: HWND, id: u32, hicon: HICON, tooltip: &str) {
    unsafe {
        let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
        nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = hwnd;
        nid.uID = id;
        nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        nid.uCallbackMessage = WM_TRAYICON;
        nid.hIcon = hicon;

        let wide_tip: Vec<u16> = tooltip.encode_utf16().take(127).collect();
        for (i, &w) in wide_tip.iter().enumerate() {
            nid.szTip[i] = w;
        }

        Shell_NotifyIconW(NIM_ADD, &nid);
    }
}

fn show_context_menu(hwnd: HWND) {
    unsafe {
        let hmenu = CreatePopupMenu();
        if hmenu.is_null() {
            return;
        }

        STATE.with(|cell| {
            let guard = cell.borrow();
            if let Some(state) = guard.as_ref() {
                if state.devices.is_empty() {
                    let text: Vec<u16> = "Chưa phát hiện thiết bị Bluetooth\0".encode_utf16().collect();
                    AppendMenuW(hmenu, MF_STRING | MF_GRAYED, 0, text.as_ptr());
                } else {
                    for dev in &state.devices {
                        let line = format!("{}: {}%\0", dev.name, dev.battery);
                        let wide: Vec<u16> = line.encode_utf16().collect();
                        AppendMenuW(hmenu, MF_STRING | MF_GRAYED, 0, wide.as_ptr());
                    }
                }
            }
        });

        AppendMenuW(hmenu, MF_SEPARATOR, 0, null_mut());

        let refresh_txt: Vec<u16> = "Làm mới ngay\0".encode_utf16().collect();
        AppendMenuW(hmenu, MF_STRING, CMD_REFRESH, refresh_txt.as_ptr());

        let exit_txt: Vec<u16> = "Thoát\0".encode_utf16().collect();
        AppendMenuW(hmenu, MF_STRING, CMD_EXIT, exit_txt.as_ptr());

        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        SetForegroundWindow(hwnd);
        TrackPopupMenu(
            hmenu,
            TPM_BOTTOMALIGN | TPM_LEFTALIGN,
            pt.x,
            pt.y,
            0,
            hwnd,
            null_mut(),
        );
        DestroyMenu(hmenu);
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_TIMER => {
            if wparam == TIMER_REFRESH_ID {
                refresh_tray_icons();
            }
            0
        }
        WM_DEVICECHANGE => {
            refresh_tray_icons();
            0
        }
        WM_TRAYICON => {
            let event = (lparam & 0xFFFF) as u32;
            if event == WM_RBUTTONUP {
                show_context_menu(hwnd);
            }
            0
        }
        WM_COMMAND => {
            let cmd = wparam & 0xFFFF;
            if cmd == CMD_REFRESH {
                STATE.with(|cell| {
                    if let Some(state) = cell.borrow_mut().as_mut() {
                        // Force rebuild on manual refresh
                        clear_tray_entries(state.hwnd, &mut state.entries);
                    }
                });
                refresh_tray_icons();
            } else if cmd == CMD_EXIT {
                STATE.with(|cell| {
                    if let Some(state) = cell.borrow_mut().as_mut() {
                        clear_tray_entries(state.hwnd, &mut state.entries);
                    }
                });
                KillTimer(hwnd, TIMER_REFRESH_ID);
                PostQuitMessage(0);
            }
            0
        }
        WM_DESTROY => {
            STATE.with(|cell| {
                if let Some(state) = cell.borrow_mut().as_mut() {
                    clear_tray_entries(state.hwnd, &mut state.entries);
                }
            });
            KillTimer(hwnd, TIMER_REFRESH_ID);
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
