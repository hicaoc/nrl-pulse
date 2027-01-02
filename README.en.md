<div align="center">

<img src="packaging/icons/icon-128.png" width="96" height="96" alt="NRL Pulse Logo">

# NRL Pulse (NRL 互联)

**100% Pure-Rust + GPUI Cross-Platform Multi-Protocol Radio & Emergency Dispatch Client**

Supports **NRL2** · **FMO-V4** · **DMR (Homebrew / AMBE+2)** · **RIG Control** · **WALL Monitor** · **COM Serial Tunnel**

![Version](https://img.shields.io/badge/version-v0.3.1-ff9157)
![Rust](https://img.shields.io/badge/Rust-100%25%20GPUI%20Native-orange)
![Platform](https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux-5bc0ff)
![Protocol](https://img.shields.io/badge/protocol-NRL21%20%7C%20FMO--V4%20%7C%20DMR-2dd4bf)

[中文](README.md) · [English](README.en.md) · **[📖 Illustrated Manual (HTML, ZH)](docs/manual.html)** · [Online Manual](https://hicaoc.github.io/nrl-pulse/manual.html) · [Releases](../../releases)

</div>

---

## ✨ Pure-Rust + GPUI Native Architecture

Starting with **v0.3.0**, NRL Pulse runs entirely on **Rust + GPUI Kit** (legacy Tauri / WebView / Node code has been retired): GPU-accelerated rendering, low memory usage, monitor VSync-locked live spectrum and gradient 3D waterfall visuals, and a **built-in native auto-updater** (SHA-256 verification, silent startup check, one-click download & restart; automatically disabled on Microsoft Store / Mac App Store builds).

> **📖 Complete Illustrated Manual**: Open [docs/manual.html](docs/manual.html) offline for a 14-chapter guide with **10 annotated SVG diagrams**, live search, dark/light toggle, and copyable setup scripts. Inside the app, click **Help** in the left nav rail, **Manual ↗** in About, or press **`F1`**.

---

## 🚀 Key Features

- **NRL2 Mode**: UDP `G.711 A-law` (8 kHz) & `Opus` (16 kHz VOIP), 3-way login (**hamptt OIDC SSO / Local Server / Token**), per-server auth memory & token badges, favorites with online/total device counts, room type filters, live QTH/model display, scrollable online device strip & full tab, isolated dispatch logs.
- **FMO-V4 Mode**: One-click **hamptt auto-activate & certificate install** or 4-JSON import, verified vs unverified server badges, yellow server-admin trust setup banner with copyable `add-root` scripts, background APRS-IS discovery & clean device parsing, QSO calls, personal BEACON & server broadcast.
- **DMR Mode**: Homebrew / MMDVM with embedded **xombe AMBE+2** software vocoder, unified TS1/TS2 cards with callsign + DMR ID + name + QTH + actual incoming TG, custom Talk Group CRUD (hover edit/delete), jitter & loss telemetry.
- **RIG Control**: 12 built-in profiles (Icom `IC-718/7300/705/7100/7610/9700/7000/7200/746PRO/756PROIII/706MKIIG`, `Yaesu FT-891 / Gateway`), Realistic Faceplate & Modern Card dual skins (both include **CI-V/CAT power ON/OFF, GS-232B rotator, antenna switch & CW keyer panel**), draggable VFO flywheel & rotary pots, CI-V/HW/Gateway/Demo PTT, HEX monitor.
- **Remote Hardware CW & Auto-Decoder**: NRL Type 12 `ch=253` drives remote ESP32 hardware `esp_timer` keying (`bh4tdv_2900w` defaults: `IO42` CW KEY active HIGH, `IO2` CW LED active LOW, `IO39` PTT1 auto-PTT, `IO38` PTT2 free; all boards configurable via Web `/serial`). Includes straight key, macros, local 700 Hz raised-cosine sidetone, **Hamlib `rigctld` (`:4532`) `b <text>` / `\stop_morse`**, **K1EL WinKeyer TCP (`:4534`)** for N1MM+ / Log4OM / Win-Test / DXLog, and a **Goertzel 8 kHz CW RX auto-decoder**.
- **WALL Multi-Mode Monitor**: Pins active DMR TS1/TS2 & FMO cards above NRL rooms; fixed-slot layout (clicked rooms never disappear or jump); hover Listen/Join, Select All / Clear All, dedicated dB meter & spectrum, one-click Mute Wall.
- **COM 3-Platform Serial Gateway, Rotator/Switch & WSJT-X Support**: **Physical Serial / Virtual Serial (zero-driver POSIX PTY on macOS & Linux, auto-detected `com0com` pairs on Windows) / TCP & RFC 2217** over NRL2 **Type 12** (`packet[32]` sub-channel: `0`=UART1, `1..8`=ESP32 LAN TCP targets, `253`=remote CW, `254`=directory; `packet[33]` control bits: `DTR/RTS/CTS/DSR/DCD/RI/PTT/VALID`; zero server changes); built-in **Hamlib `rigctld` (`127.0.0.1:4532`)**, **GS-232B `rotctld` (`127.0.0.1:4533`)**, **K1EL WinKeyer (`127.0.0.1:4534`)**, and **local TCP proxy**; **Digital Mode Audio Bypass** (auto-disables AEC/RNNoise/AGC, switches Opus to `Audio 40 kbps`, dedicated virtual audio routing with TX/RX gain, one-click Linux virtual sinks).
- **Native Auto-Updater**: Silent startup check against GitHub Release `latest.json`, bottom-bar update badge, About modal progress bar, SHA-256 verification, and in-place replacement on Windows/Linux (DMG download & open on macOS). Automatically disabled for `store`, `mas`, and `\WindowsApps\` builds.
- **PTT, Spectrum, Recordings & Themes**: Hybrid PTT (`<400 ms` tap latch / `≥400 ms` hold), standalone draggable floating PTT window, 6 spectrum styles & gradient 3D waterfall with pop-out windows, unified call + recording cards, Bluetooth HFP/A2DP & WASAPI/VoiceProcessingIO AEC, 12 per-mode themes, bilingual UI, modal click/key pass-through guard.

---

## 📦 Downloads

| Platform | File | Notes |
| --- | --- | --- |
| **Windows x64** | `nrl-pulse-windows-x86_64.exe` / `.zip` | Native portable build with auto-updater |
| **Windows Store / MSIX** | `nrl-pulse-windows.msix` | Microsoft Store package (store-managed updates) |
| **macOS Apple Silicon** | `nrl-pulse-macos-arm64.dmg` | Apple Silicon DMG with update check/download |
| **macOS Intel x64** | `nrl-pulse-macos-x86_64.dmg` | Intel DMG with update check/download |
| **Linux x64** | `nrl-pulse-linux-x86_64.tar.gz` | Linux release archive (raw binary supports auto-update) |

> **macOS note**: Direct downloads are ad-hoc signed. If Gatekeeper reports the app as damaged on first launch:
> ```bash
> xattr -cr "/Applications/NRL Pulse.app"
> ```

---

## 🛠 Building from Source

```bash
cd rust-desktop
export CMAKE_POLICY_VERSION_MINIMUM=3.5   # PowerShell: $env:CMAKE_POLICY_VERSION_MINIMUM="3.5"
cargo test -p nrl-core --lib
cargo build --release -p nrl-gpui

# Store channels (disable built-in auto-updater; mas also disables registration)
cargo build --release -p nrl-gpui --features store
cargo build --release -p nrl-gpui --features mas
```

**Linux build dependencies (Ubuntu/Debian)**:
```bash
sudo apt-get install -y \
  libx11-dev libx11-xcb-dev libxcb1-dev libxcb-render0-dev libxcb-shape0-dev \
  libxcb-xfixes0-dev libxcb-keysyms1-dev libxkbcommon-dev libxkbcommon-x11-dev \
  libwayland-dev libvulkan-dev libfontconfig1-dev libfreetype6-dev \
  libasound2-dev libudev-dev libssl-dev libzstd-dev libopus-dev \
  pkg-config cmake autoconf automake libtool
```

---

## 🙏 Acknowledgments (NRL Team)

| Role | Callsign |
| --- | --- |
| Software | **BH4RPN** |
| Operations | **BG6FCS, BA4TMI** |
| Hardware | **BH4TDV** |
| Apple | **BG4QG** |
| Android | **BA4QGT, BI4UMD, BH4RPN, etc.** |
| Testing | **BA4RN** |
| Installation | **BD4RFG** |

Thanks to **BD4VKI, BA4QAO**, and all amateur radio developers, testers, and contributors! 73!

---

© 2024–2027 **BH4RPN** · NRL21 Protocol © BH4RPN
