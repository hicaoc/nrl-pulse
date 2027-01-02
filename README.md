<div align="center">

<img src="packaging/icons/icon-128.png" width="96" height="96" alt="NRL Pulse Logo">

# NRL 互联（NRL Pulse）

**纯 Rust + GPUI 原生跨平台业余无线电 / 应急通信桌面客户端**

同时支持 **NRL2** · **FMO-V4** · **DMR (Homebrew / AMBE+2)** · **RIG 电台远程控制** · **WALL 多模监控大屏** · **COM 串口透传**

![Version](https://img.shields.io/badge/version-v0.3.1-ff9157)
![Rust](https://img.shields.io/badge/Rust-100%25%20GPUI%20Native-orange)
![Platform](https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux-5bc0ff)
![Protocol](https://img.shields.io/badge/protocol-NRL21%20%7C%20FMO--V4%20%7C%20DMR-2dd4bf)

[中文](README.md) · [English](README.en.md) · **[📖 图文使用手册 (HTML)](docs/manual.html)** · [在线手册](https://hicaoc.github.io/nrl-pulse/manual.html) · [下载 Releases](../../releases)

</div>

---

## ✨ 100% 纯 Rust + GPUI 原生架构

自 **v0.3.0** 起，NRL 互联已全面切换至 **纯 Rust + GPUI Kit** 原生桌面架构（移除旧版 Tauri / WebView / Node 依赖）：GPU 加速渲染、极低内存占用、显示器刷新率（VSync）同步的实时频谱 / 彩色渐变 3D 瀑布图，并内置 **原生自动更新器**（支持 SHA-256 校验、启动静默检测、一键下载替换重启；微软商店 / Mac App Store 渠道自动禁用交由商店托管）。

> **📖 完整图文手册**：打开 [docs/manual.html](docs/manual.html) 即可离线阅读包含 **14 个章节、10 张高清 SVG 架构/界面图解、全文搜索、深浅色切换与一键复制脚本** 的完整操作与功能说明手册。在客户端内点击左侧导航 **「手册」**、关于弹窗 **「使用手册 ↗」** 或按 **`F1`** 即可一键打开！

---

## 🚀 核心功能一览

### 1. NRL2 互联模式
- **UDP 低延迟语音**：支持 `G.711 A-law`（8 kHz）与 `Opus`（16 kHz / 20 ms / 32–40 kbps VBR / VOIP / complexity 10）
- **三合一登录方式**：
  1. **hamptt 账号密码（OIDC 统一登录）** — 与移动端对齐，自动换取 Token
  2. **本服务器账号密码** — 直连独立私有服务器验证
  3. **Token 令牌登录** — 免密码长期令牌快速接入
- **多服务器鉴权记忆**：按服务器地址独立保存账号、密码与 Token，服务器列表直显 Token 状态徽章
- **收藏服务器与房间调度**：左侧显示收藏服务器（含在线/总设备数），右侧提供带**类型筛选**与搜索的群组房间列表
- **在线设备与 QTH / 型号**：主舞台实时显示发言者 **QTH、设备型号与 DMR ID**；底部提供横向滚动在线设备条，右侧提供 **「在线设备」** 完整列表（支持仅在线/全部筛选）
- **调度消息**：群组文本收发（`Ctrl+Enter` 快捷发送），右侧日志按模式完全隔离

### 2. FMO 模式（FMO-V4）
- **两种证书配置方式**：
  - **一键自动安装（推荐）**：在「设置 → FMO」登录 `hamptt.com` 账号，自动绑定设备并下载安装根/中间/用户证书，同时提供官网注册入口
  - **手动导入 JSON**：导入 `cert_user.json` / `cert_int.json` / `cert_root.json` / `cert_devicekey.json`
- **验证状态区分 & 一键加信任脚本**：明确区分已验证/未验证服务器；服务器列表上方内置黄色高亮提示 **「验证失败？服务器管理员一键接入」**，提供 Linux/macOS 与 Windows 一键复制脚本
- **APRS-IS 自动发现与设备解析**：后台自动连接 `rotate.aprs2.net:10152` 实时解析 FMO-V4 广播与来话呼号关联的 APRS 设备信息（自动精简解析长 `CERT:` 字段）
- **语音与进阶功能**：MQTT `FMO/RAW`（Opus SILK NB 8kHz / IMA ADPCM）、服务器收藏与悬停删除、**QSO 单呼/自动接听**、**个人 APRS 信标 (BEACON)** 与 **服务器 STATION 广播**

### 3. DMR 数字通信模式
- **Homebrew / MMDVM 协议**：内嵌纯软件 **xombe AMBE+2** 声码器，无需外接硬件狗
- **双时隙 TS1 / TS2 一体化卡片**：来话呼号放大高亮，同步显示 **DMR ID、姓名、QTH、AMBE+ 徽章**；多静态组守候时动态标注**实际来话 TG**，按 PTT 时卡片高度严格锁定不跳变
- **常用 Talk Group 管理**：支持增删改与自定义名称（悬停显示编辑/删除）
- **网络质量统计**：顶部及通话记录中均完整记录抖动与丢包率

### 4. RIG 电台远程控制
- **内置 12 款机型**：Icom `IC-718 / IC-7300 / IC-705 / IC-7100 / IC-7610 / IC-9700 / IC-7000 / IC-7200 / IC-746PRO / IC-756PROIII / IC-706MKIIG` 以及 `Yaesu FT-891 / 网关`
- **双皮肤界面**：**拟真物理面板**（拉丝金属机箱、点阵 VFO A/B、LED S/PWR/SWR/ALC 表、VFO 飞轮拖动、AF/RF/SQL/PWR 旋钮、12 波段 & 6 模式）与 **现代卡片视图**（多模式频率靠右显示），两套皮肤均内置 **CI-V/CAT 开关机、GS-232B 旋转器、天线切换器与 CW 键控面板**
- **远程硬件 CW 键控与自动译码**：经 NRL Type 12 `ch=253` 直控远端 ESP32 硬件定时器拍发（`2900W` 默认 `IO42` 键控高有效、`IO2` CW LED 低有效、`IO39` PTT1 自动联动，全板卡可网页重配 GPIO）；支持直键、常用宏、700 Hz 本地侧音、**Hamlib `rigctld`（`:4532`）`b <text>`**、**K1EL WinKeyer TCP（`:4534`）**（兼容 N1MM+ / Log4OM / Win-Test / DXLog）以及 **Goertzel CW RX 自动译码**
- **灵活 PTT 与调试**：支持 CI-V 软 PTT、硬件 PTT、网关 PTT、演示模式 (Demo PTT) 及原始 HEX 指令监视台

### 5. WALL 多模监控大屏
- **跨模式一屏总览**：若已连接 DMR 或 FMO，大屏自动在最上方置顶显示 **DMR TS1 / TS2 与 FMO 通话卡片**
- **固定槽位不漂移**：点击 NRL 活跃房间「收听」后卡片**不消失、不位移**；新活跃房间自动寻找空槽位填充
- **快捷控制**：悬停显示「收听 / 加入」、顶部「全选 / 全部取消」、独立音量 dB 表与频谱、底部「静音大屏」一键消音

### 6. COM 串口透传、音频、自动更新与主题
- **COM 三平台串口网关 + 多子通道扩展 + WSJT-X 数字模式**：支持 **物理串口 / 虚拟串口（macOS·Linux 免驱 PTY、Windows `com0com` 自动配对）/ TCP & RFC 2217** 双向透传至 NRL2 **Type 12**（`packet[32]` 子通道：`0`=UART1、`1..8`=ESP32 局域网 TCP 目标、`253`=远程 CW、`254`=目录；`packet[33]` 透传 `DTR/RTS/CTS/DSR/DCD/RI/PTT` 控制位，零服务端改造）；内置 **Hamlib `rigctld`（`127.0.0.1:4532`）**、**GS-232B `rotctld`（`127.0.0.1:4533`）**、**K1EL WinKeyer（`127.0.0.1:4534`）** 与 **本地 TCP 映射代理**；支持 **数字模式直通**（自动禁用 AEC/RNNoise/AGC、切换 Opus `Audio 40kbps`、独立虚拟声卡与 TX/RX 增益微调，Linux 一键创建虚拟声卡）
- **混合 PTT + 独立悬浮窗**：轻按（`<400 ms`）锁定发射/再按取消，长按（`≥400 ms`）松开停止；可自定义热键（默认 `Space`）与独立可拖动 PTT 悬浮窗
- **6 种实时频谱与 3D 瀑布图**：柱状 / 镜像 / LED / 曲线 / 2D 瀑布 / **彩色渐变 3D 瀑布图**（时间从前往后、VSync 刷新率同步、自适应高度）；NRL / FMO / DMR / WALL 顶部均配备独立 dB 表与频谱，并可 **「↗弹出」** 各自独立大屏窗口
- **统一通话记录与录音**：单条卡片整合呼号、时长、大小、QTH/型号/DMR ID、抖动丢包与内联波形条，悬停播放/删除
- **音频设备与蓝牙**：输入/输出设备热切换、蓝牙 `HFP`（双向）与 `A2DP`（仅播放）识别、系统默认输入自动启用 **WASAPI / VoiceProcessingIO AEC**、RNNoise 降噪与抖动缓冲
- **原生自动更新**：启动 4 秒后静默检查 GitHub Release `latest.json`，发现新版本时在右下角显示绿色提示徽章；在「关于」弹窗内支持下载进度条、**SHA-256 完整性校验**与 Windows/Linux 自动替换重启（macOS 自动打开 DMG）
- **12 套主题 + 双语 + 防穿透**：6 深色 / 3 浅色 / 3 亮色按模式独立记忆；模式来话与编码语义色标；中英实时切换；弹窗打开时阻断底层 PTT 误触

---

## 📦 全平台下载

前往 [Releases](../../releases) 页面下载对应版本：

| 平台 | 文件 | 说明 |
| --- | --- | --- |
| **Windows x64** | `nrl-pulse-windows-x86_64.exe` / `.zip` | 原生便携版，支持应用内自动更新 |
| **Windows 商店 / MSIX** | `nrl-pulse-windows.msix` | 微软商店格式（由商店托管更新） |
| **macOS Apple Silicon** | `nrl-pulse-macos-arm64.dmg` | M 系列芯片，支持检测更新并下载 DMG |
| **macOS Intel x64** | `nrl-pulse-macos-x86_64.dmg` | Intel 芯片，支持检测更新并下载 DMG |
| **Linux x64** | `nrl-pulse-linux-x86_64.tar.gz` | 桌面发行包（裸二进制支持应用内更新） |

> **macOS 提示**：直接下载版采用 ad-hoc 签名，首次打开若提示“无法验证/已损坏”，请执行：
> ```bash
> xattr -cr "/Applications/NRL Pulse.app"
> ```

---

## 🛠 从源码构建

```bash
cd rust-desktop
# macOS / Linux / Windows 兼容 audiopus_sys 内置 opus 的 CMake 声明
export CMAKE_POLICY_VERSION_MINIMUM=3.5   # PowerShell: $env:CMAKE_POLICY_VERSION_MINIMUM="3.5"

# 运行核心引擎单元测试
cargo test -p nrl-core --lib

# 构建 Release 客户端
cargo build --release -p nrl-gpui

# 商店构建（禁用应用内自动更新；MAS 同时关闭注册入口）
cargo build --release -p nrl-gpui --features store
cargo build --release -p nrl-gpui --features mas
```

**Linux 构建依赖（Ubuntu/Debian）**：
```bash
sudo apt-get install -y \
  libx11-dev libx11-xcb-dev libxcb1-dev libxcb-render0-dev libxcb-shape0-dev \
  libxcb-xfixes0-dev libxcb-keysyms1-dev libxkbcommon-dev libxkbcommon-x11-dev \
  libwayland-dev libvulkan-dev libfontconfig1-dev libfreetype6-dev \
  libasound2-dev libudev-dev libssl-dev libzstd-dev libopus-dev \
  pkg-config cmake autoconf automake libtool
```

---

## 📁 目录结构

```text
nrl-pulse/
├── rust-desktop/          # 纯 Rust + GPUI 原生桌面客户端
│   ├── nrl-core/          # 协议、音频、AEC、RNNoise、AMBE+2 (xombe)、自动更新器
│   └── nrl-gpui/          # 原生 GPU 界面（NRL / FMO / DMR / RIG / WALL / COM）
├── packaging/
│   ├── icons/             # 应用图标与微软商店磁贴素材
│   └── store/             # Windows MSIX 与 Mac App Store (MAS) 签名打包脚本
├── docs/
│   ├── manual.html        # 离线完整图文操作与功能手册（已内嵌至程序）
│   └── room-monitor.md    # 房间监听协议补充说明
├── scripts/               # 版本号更新与发布辅助脚本
└── .github/workflows/     # 全平台自动化构建、MSIX/MAS、latest.json 与 Release 发布
```

---

## 📡 协议规格

- **NRL21**：UDP 20 ms 帧 · type 1（G.711 A-law 8 kHz）· type 8（Opus 16 kHz VOIP）· type 2（心跳）· type 5（文本）· type 11（AT）· type 12（串口/TCP/控制线/CW 扩展透传：`packet[32]` 子通道 `0` UART1 / `1..8` TCP / `253` CW / `254` 目录，`packet[33]` 控制位 `DTR/RTS/CTS/DSR/DCD/RI/PTT/VALID`）
- **FMO-V4**：APRS-IS（`rotate.aprs2.net:10152`）发现 · Ed25519 + CBOR SAS 认证 · MQTT `FMO/RAW`（Opus SILK NB 8 kHz / IMA ADPCM 80 ms）· `FMO/TELE` · `FMO/SERVER_INFO`
- **DMR Homebrew / MMDVM**：UDP 双时隙（TS1 / TS2）· 内置 `xombe` AMBE+2 声码器 · RadioID 数据库解析

---

## 🙏 特别鸣谢（NRL Team）

| 角色 | 呼号 |
| --- | --- |
| 软件开发 | **BH4RPN** |
| 运维 | **BG6FCS、BA4TMI** |
| 硬件 | **BH4TDV** |
| 苹果端 | **BG4QG** |
| 安卓端 | **BA4QGT、BI4UMD、BH4RPN 等** |
| 测试 | **BA4RN** |
| 安装 | **BD4RFG** |

感谢 **BD4VKI、BA4QAO** 及所有参与开发、测试与反馈的业余无线电爱好者！73!

---

© 2024–2027 **BH4RPN** · NRL21 Protocol © BH4RPN
