<div align="center">

<img src="src-tauri/icons/icon-128.png" width="96" height="96" alt="NRL Pulse Logo">

# NRL Pulse (NRL 互联)

**Cross-Platform Multi-Protocol Native Desktop Client for Amateur Radio & Emergency Dispatch**

Supports **NRL2** · **FMO-V4** · **DMR (Homebrew / AMBE+2)** · **RIG Control** · **WALL Monitor** · **COM Serial Tunnel**

![Version](https://img.shields.io/badge/version-v0.3.0-ff9157)
![Rust](https://img.shields.io/badge/Rust-GPUI%20Native-orange)
![Platform](https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux-5bc0ff)
![Protocol](https://img.shields.io/badge/protocol-NRL21%20%7C%20FMO--V4%20%7C%20DMR-2dd4bf)

[中文](README.md) · [English](README.en.md) · **[📖 Illustrated Manual (HTML, ZH)](docs/manual.html)** · [Online Manual](https://hicaoc.github.io/nrl-pulse/manual.html) · [Releases](../../releases)

</div>

---

## ✨ What's New in v0.3.0: Pure-Rust + GPUI Native Desktop

Starting from **v0.3.0**, NRL Pulse ships a brand-new **pure-Rust + GPUI Kit** native desktop client (`rust-desktop/`) featuring GPU-accelerated rendering, low memory usage, and monitor VSync-locked live spectrum / gradient 3D waterfall visuals — alongside the existing **Tauri** installer / store / auto-updater line (`src-tauri/`).

> **📖 Complete Illustrated Manual**: Open [docs/manual.html](docs/manual.html) offline for a 14-chapter guide with **10 annotated SVG diagrams**, live full-text search, dark/light reading toggle, and copyable setup scripts. Inside the GPUI app, click **Help** in the left nav rail, **Manual ↗** in the About modal, or press **`F1`**.

---

## 🚀 Key Features

### 1. NRL2 Mode
- **Low-latency UDP voice**: `G.711 A-law` (8 kHz) and `Opus` (16 kHz / 20 ms / 32–40 kbps VBR / VOIP / complexity 10)
- **Three-way login**:
  1. **hamptt Account (OIDC SSO)** — aligned with mobile, automatically exchanges OAuth token
  2. **Server Local Account** — direct login to standalone NRL servers
  3. **Token Login** — passwordless long-term token auth
- **Per-server auth memory**: remembers username, password, and token independently per server with live token badges
- **Favorites & room switching**: favorite servers show online/total device counts on the left; room switcher includes type filters and search on the right
- **Online devices, QTH & model**: main stage displays active speaker **QTH, device model, and DMR ID**; scrollable online strip plus dedicated **Online Devices** tab (`Online Only / All`)
- **Dispatch messages**: group text chat (`Ctrl+Enter` to send); logs are strictly isolated per mode

### 2. FMO Mode (FMO-V4)
- **Certificate setup (two options)**:
  - **One-click auto-install (recommended)**: sign in with `hamptt.com` in Settings → FMO to bind the device and install root/intermediate/user certificates automatically (with quick register link)
  - **Manual JSON import**: import `cert_user.json`, `cert_int.json`, `cert_root.json`, and `cert_devicekey.json`
- **Verified vs unverified distinction**: highlighted yellow setup card **“Verification failed? One-click server trust setup”** provides copyable Linux/macOS and Windows `add-root` scripts for server admins
- **APRS-IS auto-discovery & parsing**: connects automatically in the background to `rotate.aprs2.net:10152`, discovers FMO-V4 servers, and resolves associated APRS devices (with clean parsing of verbose `CERT:` payloads)
- **Voice & advanced features**: MQTT `FMO/RAW` (Opus SILK NB 8 kHz / IMA ADPCM), favorites with hover-delete, **QSO direct call / auto-answer**, **personal APRS BEACON**, and **server STATION broadcast**

### 3. DMR Mode
- **Homebrew / MMDVM protocol**: embedded software **xombe AMBE+2** vocoder (no USB dongle needed)
- **Unified TS1 / TS2 slot cards**: oversized incoming callsign paired with **DMR ID, name, QTH, and AMBE+ badge**; dynamically shows the **actual incoming TG** when monitoring multiple static groups; locked card height prevents jumping on PTT
- **Custom Talk Group CRUD**: add, edit, and delete favorite TGs with custom names (hover to edit/delete)
- **Network stats**: jitter and packet loss displayed at the top and stored inside call records

### 4. RIG Control
- **12 built-in profiles**: Icom `IC-718 / IC-7300 / IC-705 / IC-7100 / IC-7610 / IC-9700 / IC-7000 / IC-7200 / IC-746PRO / IC-756PROIII / IC-706MKIIG` and `Yaesu FT-891 / Gateway`
- **Dual skins**: **Realistic Faceplate** (brushed metal, dot-matrix VFO A/B, LED S/PWR/SWR/ALC meters, draggable VFO flywheel, rotary AF/RF/SQL/PWR pots, 12 bands & 6 modes) and **Modern Card** view
- **Flexible PTT & debugging**: CI-V soft PTT, hardware PTT, gateway PTT, Demo PTT mode, and raw HEX command monitor

### 5. WALL Multi-Mode Monitor
- **Unified live dashboard**: automatically pins connected **DMR TS1 / TS2 and FMO** cards above NRL rooms
- **Fixed-slot room grid**: clicking Listen on an active room never removes or shifts it; newly active rooms fill open slots
- **Batch controls**: hover Listen / Join buttons, **Select All / Clear All**, dedicated Wall dB meter & spectrum, and one-click **Mute Wall** in the bottom voice bar

### 6. COM Serial Tunnel
- Dedicated left-rail workspace bridging a physical serial port ↔ NRL2 **Type 12** frames
- Configurable baud rate (1200–115200), data bits, parity, stop bits, flow control
- Real-time RX/TX byte counters, HEX/ASCII frame monitor, and manual frame sender

### 7. PTT, Spectrum, Recordings & Themes
- **Hybrid PTT + standalone floating window**: tap (`<400 ms`) to latch TX on/off, hold (`≥400 ms`) to talk and release to stop; customizable hotkey (default `Space`); standalone draggable floating PTT window
- **6 spectrum / waveform styles & gradient 3D waterfall**: Bars / Mirror / LED / Curve / 2D Waterfall / **Gradient 3D Waterfall** (front-to-back time axis, display VSync synced, height-adaptive); dedicated top dB meter + spectrum on NRL, FMO, DMR, and WALL with independent pop-out windows
- **Unified call + recording entries**: single card combining callsign, duration, size, QTH/model/DMR ID, jitter/loss, and inline waveform; hover to play or delete; recording toggle, custom folder, and clear-all in Settings
- **Audio devices & Bluetooth**: hot-switchable input/output devices in Settings → Audio, Bluetooth `HFP` vs `A2DP` detection, **Windows WASAPI / macOS VoiceProcessingIO AEC** (on system default input), RNNoise suppression, and jitter buffer
- **12 theme presets & bilingual UI**: 6 Dark + 3 Soft Light + 3 Bright Vivid themes persisted independently per mode; semantic RX callsign and codec color tags; live **中文 / English** toggle
- **Modal click/key guard**: all modal backdrops block pointer and keyboard events to prevent accidental PTT triggers underneath

---

## 📦 Downloads

Download from the [Releases](../../releases) page:

| Platform | Pure-Rust GPUI Native (Recommended) | Tauri (Auto-Updater / Store) |
| --- | --- | --- |
| **Windows x64** | `nrl-pulse-gpui-windows-x86_64.exe` / `.zip` | `nrl-pulse-windows-setup.exe` / `nrl-pulse-windows.exe` / `.msix` |
| **macOS Apple Silicon** | `nrl-pulse-gpui-macos-arm64.dmg` | `nrl-pulse-mac-arm.dmg` |
| **macOS Intel x64** | `nrl-pulse-gpui-macos-x86_64.dmg` | `nrl-pulse-mac-x64.dmg` |
| **Linux x64** | `nrl-pulse-gpui-linux-x86_64.tar.gz` | `nrl-pulse-linux` |

> **macOS note**: The GPUI build is ad-hoc signed. If Gatekeeper reports the app as damaged on first launch, run:
> ```bash
> xattr -cr "/Applications/NRL Pulse.app"
> ```

---

## 🛠 Building from Source

### GPUI Native Client (`rust-desktop/`)

```bash
cd rust-desktop
export CMAKE_POLICY_VERSION_MINIMUM=3.5   # PowerShell: $env:CMAKE_POLICY_VERSION_MINIMUM="3.5"
cargo test -p nrl-core --lib
cargo build --release -p nrl-gpui
```

**Linux system dependencies (Ubuntu/Debian)**:
```bash
sudo apt-get install -y \
  libx11-dev libx11-xcb-dev libxcb1-dev libxcb-render0-dev libxcb-shape0-dev \
  libxcb-xfixes0-dev libxcb-keysyms1-dev libxkbcommon-dev libxkbcommon-x11-dev \
  libwayland-dev libvulkan-dev libfontconfig1-dev libfreetype6-dev \
  libasound2-dev libudev-dev libssl-dev libzstd-dev libopus-dev \
  pkg-config cmake autoconf automake libtool
```

### Tauri Client

```bash
pnpm install
CMAKE_POLICY_VERSION_MINIMUM=3.5 pnpm tauri dev
CMAKE_POLICY_VERSION_MINIMUM=3.5 pnpm tauri build
```

---

## 📡 Protocols

- **NRL21**: UDP 20 ms frames · type 1 (`G.711 A-law`, 8 kHz) · type 8 (`Opus`, 16 kHz VOIP) · type 2 (heartbeat) · type 5 (text) · type 11 (AT) · type 12 (serial tunnel)
- **FMO-V4**: APRS-IS (`rotate.aprs2.net:10152`) discovery · Ed25519 + CBOR SAS auth · MQTT `FMO/RAW` (Opus SILK NB 8 kHz / IMA ADPCM 80 ms) · `FMO/TELE` · `FMO/SERVER_INFO`
- **DMR Homebrew / MMDVM**: UDP dual-timeslot (TS1 / TS2) · embedded `xombe` AMBE+2 vocoder · RadioID lookup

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
