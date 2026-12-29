# VG236 Driver

[Español](README.md) · **English**

Windows monitor driver, written in Rust, for the **ASUS VG236H** connected over HDMI (`MONITOR\ACI23F7`). It replaces the generic Windows driver and makes NVIDIA cards send the monitor full-range color.

Personal project, not affiliated with ASUS.

## What it changes

| | Generic | This driver |
|---|---|---|
| Color sent by the graphics card (NVIDIA, HDMI) | Limited RGB (16-235) | Full RGB (0-255) |
| Declared maximum resolution | 1600x1200 | 1920x1080 |
| Color profile | none | calculated from the monitor's own data |
| Name | Generic Monitor (ASUS VG236) | ASUS VG236H |

It does not change the 60 Hz limit: the panel reaches 120 Hz, but only over dual-link DVI. Over HDMI the monitor declares 1080p at 60 Hz as its maximum.

## Usage

Download `vg236.exe` from [the latest release](https://github.com/termal73/vg236-driver/releases/latest), check it against `SHA256SUMS`, and run it from a terminal with the monitor connected. The program's messages are in Spanish:

```
vg236 estado            Show which driver and signal the monitor uses
vg236 instalar          Install the driver (asks for administrator permission)
vg236 desinstalar       Go back to the generic Windows driver
vg236 generar <folder>  Save the driver package without installing it
```

The `.exe` has no commercial signature, so Windows may warn that the publisher is unknown.

## Before you install

Windows only accepts signed drivers. That is why `instalar` **adds a certificate to your computer's trusted roots and trusted publishers**:

- It is created on your PC, a different one for each installation. It can only sign code and cannot issue other certificates.
- Its private key lives in the program's memory and is never saved, so nobody can sign anything else with it.
- `desinstalar` removes it, along with the driver, the color profile and the corrected EDID.

After uninstalling, the graphics card may keep sending the full-range signal until you restart or reconnect the cable.

## How it works

A Windows monitor driver has no code of its own: it is an INF, a color profile and a signed catalog on top of Microsoft's `monitor.sys`. `vg236.exe` reads the EDID of the connected monitor and generates all three during installation.

The original EDID includes a TV block (CEA-861), which is why NVIDIA sends limited-range color. The driver declares an EDID without that block. The monitor itself is not modified.

Packages created with `generar` include your monitor's serial number, because it is part of the EDID. Do not publish them.

## What has been tested

Windows 11, one ASUS VG236H over HDMI and an NVIDIA RTX 3060 Ti: install, update and uninstall. It has not been tested with other graphics cards, or with the monitor over DVI, where it identifies itself differently.

## Building

```
cargo test
cargo build --release --locked
```

## License

[GPL-3.0](LICENSE)
