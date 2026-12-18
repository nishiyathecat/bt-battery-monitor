[README.md](https://github.com/user-attachments/files/36559685/README.md)
# BT Battery Tray

Ultra-lightweight Windows 11 system tray utility written in pure Rust (`windows-sys` only) that displays Bluetooth device battery percentages directly on your taskbar — just like the Wi-Fi and speaker icons.

## Features

- **Device-specific icons** rendered with 4x4 supersampled anti-aliasing:
  - Computer Mouse (`Mouse`)
  - Over-ear Headset / Earbuds (`Headset`)
  - Keyboard (`Keyboard`)
  - Gamepad (`Gamepad`)
  - Generic Bluetooth (`Other`)
- **Clear battery percentage + color-coded progress bar** directly under each icon:
  - Green (`> 30%`)
  - Yellow (`16% – 30%`)
  - Red (`<= 15%`)
- **Tiny footprint**: ~280 KB `.exe`, ~2 MB Private Memory, ~0% CPU (refreshes every 30 seconds).
- **Zero runtime dependencies**: uses native Win32 PnP (`SetupDiGetDevicePropertyW`) and GDI/Shell APIs — no WMI/CIM, no WebView, no Electron.

## Build from Source

Requires Rust (`stable-x86_64-pc-windows-gnu` or `stable-x86_64-pc-windows-msvc`):

```powershell
cargo build --release
```

The compiled binary will be at `target/release/bt-battery-tray.exe`.

## Usage

1. Run `bt-battery-tray.exe` (runs silently in the background with no console window).
2. If the icons appear inside the `^` overflow menu, drag them out next to your Wi-Fi icon, or enable them in **Settings → Personalization → Taskbar → Other system tray icons**.
3. Hover over an icon to see the device name and exact percentage; right-click to **Refresh** or **Exit**.
4. *(Optional)* Auto-start with Windows: press `Win + R`, type `shell:startup`, and place a shortcut to `bt-battery-tray.exe` inside.

## License

MIT — see [LICENSE](LICENSE).
