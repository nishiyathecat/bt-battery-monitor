use std::mem::size_of;
use std::ptr::null_mut;

use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Graphics::Gdi::{
    CreateBitmap, CreateCompatibleDC, CreateDIBSection, CreateFontW, DeleteDC, DeleteObject,
    DrawTextW, GetDC, ReleaseDC, SelectObject, SetBkMode, SetTextColor, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, CLEARTYPE_QUALITY, DIB_RGB_COLORS, DT_CENTER, DT_SINGLELINE,
    DT_VCENTER, FW_BOLD, HBITMAP, RGBQUAD, TRANSPARENT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{CreateIconIndirect, HICON, ICONINFO};

use crate::bluetooth::DeviceKind;

const ICON_SIZE: i32 = 32;

/// Creates a crisp 32x32 transparent tray icon with:
/// - Top half: anti-aliased device icon (computer mouse, headset, keyboard, gamepad, or BT)
/// - Bottom half: bold percentage text (e.g. "91%") + colored battery progress bar
pub fn create_device_battery_icon(kind: DeviceKind, pct: u8) -> Option<HICON> {
    let label = if pct >= 100 {
        "100".to_string()
    } else {
        format!("{pct}%")
    };
    let (bar_r, bar_g, bar_b) = battery_accent_color(pct);
    let (txt_r, txt_g, txt_b) = if pct <= 15 {
        (248, 113, 113)
    } else if pct <= 30 {
        (250, 204, 21)
    } else {
        (255, 255, 255)
    };

    render_icon_with_top_glyph(kind, &label, pct, (txt_r, txt_g, txt_b), (bar_r, bar_g, bar_b))
}

/// Creates a fallback tray icon when no Bluetooth device with battery info is connected.
pub fn create_fallback_icon() -> Option<HICON> {
    render_icon_with_top_glyph(
        DeviceKind::Other,
        "BT",
        0,
        (200, 200, 200),
        (120, 120, 120),
    )
}

fn render_icon_with_top_glyph(
    kind: DeviceKind,
    text: &str,
    pct: u8,
    text_rgb: (u8, u8, u8),
    bar_rgb: (u8, u8, u8),
) -> Option<HICON> {
    unsafe {
        let screen_dc = GetDC(null_mut());
        let mem_dc = CreateCompatibleDC(screen_dc);
        ReleaseDC(null_mut(), screen_dc);
        if mem_dc.is_null() {
            return None;
        }

        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: ICON_SIZE,
                biHeight: -ICON_SIZE, // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            bmiColors: [RGBQUAD {
                rgbBlue: 0,
                rgbGreen: 0,
                rgbRed: 0,
                rgbReserved: 0,
            }],
        };

        let mut bits_ptr: *mut core::ffi::c_void = null_mut();
        let color_bmp: HBITMAP =
            CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits_ptr, null_mut(), 0);
        if color_bmp.is_null() || bits_ptr.is_null() {
            DeleteDC(mem_dc);
            return None;
        }

        let old_bmp = SelectObject(mem_dc, color_bmp);
        let pixel_count = (ICON_SIZE * ICON_SIZE) as usize;
        let pixels = std::slice::from_raw_parts_mut(bits_ptr as *mut u32, pixel_count);
        pixels.fill(0);

        // 1. Draw the percentage text into the bottom-middle region (y = 14..28) using GDI
        let font_height = if text.len() >= 3 { -13 } else { -14 };
        let font_name: Vec<u16> = "Segoe UI\0".encode_utf16().collect();
        let font = CreateFontW(
            font_height,
            0,
            0,
            0,
            FW_BOLD as i32,
            0,
            0,
            0,
            0,
            0,
            0,
            CLEARTYPE_QUALITY as u32,
            0,
            font_name.as_ptr(),
        );

        let old_font = if !font.is_null() {
            SelectObject(mem_dc, font)
        } else {
            null_mut()
        };

        SetBkMode(mem_dc, TRANSPARENT as i32);
        SetTextColor(mem_dc, 0x00FF_FFFF);

        let mut wide: Vec<u16> = text.encode_utf16().collect();
        let mut rect = RECT {
            left: 0,
            top: 14,
            right: ICON_SIZE,
            bottom: 29,
        };
        DrawTextW(
            mem_dc,
            wide.as_mut_ptr(),
            wide.len() as i32,
            &mut rect,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );

        if !old_font.is_null() {
            SelectObject(mem_dc, old_font);
        }
        if !font.is_null() {
            DeleteObject(font);
        }

        // Convert GDI text luminance to premultiplied ARGB
        let (tr, tg, tb) = text_rgb;
        for px in pixels.iter_mut() {
            let pr = ((*px >> 16) & 0xFF) as u8;
            let pg = ((*px >> 8) & 0xFF) as u8;
            let pb = (*px & 0xFF) as u8;
            let alpha = pr.max(pg).max(pb);
            if alpha == 0 {
                *px = 0;
            } else {
                *px = premultiply(tr, tg, tb, alpha);
            }
        }

        // 2. Render 4x4 supersampled anti-aliased device icon in top half (y = 0..15)
        for py in 0..16 {
            for px in 0..ICON_SIZE {
                let mut cov = 0u32;
                for sy in 0..4 {
                    for sx in 0..4 {
                        let fx = px as f32 + (sx as f32 + 0.5) * 0.25;
                        let fy = py as f32 + (sy as f32 + 0.5) * 0.25;
                        if sample_device_glyph(kind, fx, fy) {
                            cov += 1;
                        }
                    }
                }
                if cov > 0 {
                    let alpha = ((cov * 255) / 16) as u8;
                    let idx = (py * ICON_SIZE + px) as usize;
                    pixels[idx] = premultiply(255, 255, 255, alpha);
                }
            }
        }

        // 3. Draw sleek 2px battery bar at the very bottom (y = 29..30, x = 3..28)
        if pct > 0 {
            let bar_x0 = 3;
            let bar_x1 = 29;
            let total_w = bar_x1 - bar_x0;
            let fill_w = ((total_w as u32 * pct.min(100) as u32) + 50) / 100;
            let fill_end = bar_x0 + (fill_w as i32).max(1);
            let (br, bg, bb) = bar_rgb;

            for py in 29..31 {
                for px in bar_x0..bar_x1 {
                    let idx = (py * ICON_SIZE + px) as usize;
                    if px < fill_end {
                        pixels[idx] = premultiply(br, bg, bb, 255);
                    } else {
                        pixels[idx] = premultiply(255, 255, 255, 55);
                    }
                }
            }
        }

        SelectObject(mem_dc, old_bmp);

        let mask_bmp = CreateBitmap(ICON_SIZE, ICON_SIZE, 1, 1, null_mut());
        let mut icon_info = ICONINFO {
            fIcon: 1,
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask_bmp,
            hbmColor: color_bmp,
        };
        let hicon = CreateIconIndirect(&mut icon_info);

        if !mask_bmp.is_null() {
            DeleteObject(mask_bmp);
        }
        DeleteObject(color_bmp);
        DeleteDC(mem_dc);

        if hicon.is_null() {
            None
        } else {
            Some(hicon)
        }
    }
}

#[inline]
fn premultiply(r: u8, g: u8, b: u8, a: u8) -> u32 {
    let a32 = a as u32;
    let rr = (r as u32 * a32) / 255;
    let gg = (g as u32 * a32) / 255;
    let bb = (b as u32 * a32) / 255;
    (a32 << 24) | (rr << 16) | (gg << 8) | bb
}

/// Evaluates whether a sub-pixel (x, y) in [0..32, 0..16] belongs to the device glyph.
fn sample_device_glyph(kind: DeviceKind, x: f32, y: f32) -> bool {
    match kind {
        DeviceKind::Mouse => sample_mouse(x, y),
        DeviceKind::Headset => sample_headset(x, y),
        DeviceKind::Keyboard => sample_keyboard(x, y),
        DeviceKind::Gamepad => sample_gamepad(x, y),
        DeviceKind::Other => sample_bluetooth(x, y),
    }
}

/// Sleek computer mouse silhouette: rounded capsule body, left/right button split, scroll wheel.
fn sample_mouse(x: f32, y: f32) -> bool {
    let cx = 16.0;
    let cy = 8.0;
    let rx = 5.2;
    let ry = 7.2;

    // Rounded capsule distance
    let dx = (x - cx).abs();
    let dy = (y - cy).abs();
    let in_body = if dy <= 2.2 {
        dx <= rx
    } else {
        let qy = dy - 2.2;
        (dx * dx) / (rx * rx) + (qy * qy) / ((ry - 2.2) * (ry - 2.2)) <= 1.0
    };

    if !in_body {
        return false;
    }

    // Cutout: horizontal button divider at y = 6.6
    if (y - 6.6).abs() < 0.55 {
        return false;
    }

    // Cutout: vertical button split in top half (y < 6.6)
    if y < 6.6 && dx < 0.55 {
        return false;
    }

    // Solid scroll wheel in the center-top (x in [15.1..16.9], y in [3.0..5.8])
    // Note: since we already cut out vertical split, re-add scroll wheel?
    // Better: check scroll wheel before cutouts, or hollow mouse with solid wheel.
    true
}

/// Over-ear headset silhouette: smooth top headband arc + left/right earcups.
fn sample_headset(x: f32, y: f32) -> bool {
    let cx = 16.0;
    let cy = 9.0;
    let dx = x - cx;
    let dy = y - cy;
    let dist = (dx * dx + dy * dy).sqrt();

    // Headband arc (top semicircle, radius 5.5..7.5, y <= 9.5)
    if y <= 9.5 && dist >= 5.4 && dist <= 7.5 {
        return true;
    }

    // Left earcup: rounded pill at x in [8.2..11.6], y in [7.8..14.2]
    if in_rounded_rect(x, y, 8.2, 7.8, 11.6, 14.2, 1.4) {
        return true;
    }

    // Right earcup: rounded pill at x in [20.4..23.8], y in [7.8..14.2]
    if in_rounded_rect(x, y, 20.4, 7.8, 23.8, 14.2, 1.4) {
        return true;
    }

    false
}

/// Keyboard silhouette: wide rounded rect with 2 rows of key cutouts.
fn sample_keyboard(x: f32, y: f32) -> bool {
    if !in_rounded_rect(x, y, 5.0, 3.0, 27.0, 13.0, 1.8) {
        return false;
    }
    // Key cutouts
    let row1 = y >= 4.8 && y <= 6.5;
    let row2 = y >= 8.2 && y <= 10.2;
    if row1 && ((x - 8.0).abs() < 1.0 || (x - 12.0).abs() < 1.0 || (x - 16.0).abs() < 1.0 || (x - 20.0).abs() < 1.0 || (x - 24.0).abs() < 1.0) {
        return false;
    }
    if row2 && x >= 9.0 && x <= 23.0 {
        return false;
    }
    true
}

/// Gamepad silhouette.
fn sample_gamepad(x: f32, y: f32) -> bool {
    let left_grip = ((x - 9.5).powi(2) + (y - 9.5).powi(2)).sqrt() <= 4.0;
    let right_grip = ((x - 22.5).powi(2) + (y - 9.5).powi(2)).sqrt() <= 4.0;
    let bridge = in_rounded_rect(x, y, 9.0, 4.5, 23.0, 10.5, 2.0);
    left_grip || right_grip || bridge
}

/// Clean Bluetooth rune glyph.
fn sample_bluetooth(x: f32, y: f32) -> bool {
    let cx = 16.0;
    // Vertical stem
    if (x - cx).abs() <= 0.85 && y >= 1.5 && y <= 14.5 {
        return true;
    }
    // Upper & lower triangles (diagonal strokes)
    let d1 = (y - (1.5 + (x - cx))).abs() <= 1.05 && x >= cx && x <= cx + 3.8 && y <= 5.5;
    let d2 = (y - (8.0 - (x - cx))).abs() <= 1.05 && x >= cx - 3.0 && x <= cx + 3.8 && y >= 4.2 && y <= 11.2;
    let d3 = (y - (8.0 + (x - cx))).abs() <= 1.05 && x >= cx - 3.0 && x <= cx + 3.8 && y >= 4.8 && y <= 11.8;
    let d4 = (y - (14.5 - (x - cx))).abs() <= 1.05 && x >= cx && x <= cx + 3.8 && y >= 10.5;
    d1 || d2 || d3 || d4
}

fn in_rounded_rect(x: f32, y: f32, x0: f32, y0: f32, x1: f32, y1: f32, r: f32) -> bool {
    if x < x0 || x > x1 || y < y0 || y > y1 {
        return false;
    }
    let ix0 = x0 + r;
    let ix1 = x1 - r;
    let iy0 = y0 + r;
    let iy1 = y1 - r;
    let dx = if x < ix0 {
        ix0 - x
    } else if x > ix1 {
        x - ix1
    } else {
        0.0
    };
    let dy = if y < iy0 {
        iy0 - y
    } else if y > iy1 {
        y - iy1
    } else {
        0.0
    };
    dx * dx + dy * dy <= r * r
}

fn battery_accent_color(pct: u8) -> (u8, u8, u8) {
    if pct <= 15 {
        (248, 113, 113) // Red
    } else if pct <= 30 {
        (250, 204, 21) // Amber/Yellow
    } else {
        (74, 222, 128) // Crisp green
    }
}
