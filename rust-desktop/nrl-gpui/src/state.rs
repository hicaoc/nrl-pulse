use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui_kit::{Context, SharedString};
use nrl_core::config::RuntimeConfig;
use nrl_core::dmr::config::network_presets;
use nrl_core::dmr::{DmrNetworkPreset, DmrStateSnapshot, DmrTalkgroup};
use nrl_core::models::{
    ChatMessageEvent, RealtimeAudioState, SerialTunnelSnapshot, SessionSnapshot, TimelineEvent,
};
use nrl_core::platform::{
    self, PlatformDevice, PlatformGroup, PlatformServer, PlatformUser,
};
use nrl_core::{CoreHandle, RuntimeState};
use serde::{Deserialize, Serialize};

use crate::monitor::{self, MonitorEvent, MonitorRoom};

pub const SPECTRUM_COLS: usize = 96;
pub const WATERFALL_ROWS: usize = 96;
/// Real-time interval per waterfall slice (62.5ms -> 40 slices = exact 2.50s on any display Hz).
pub const WATERFALL_SLICE_SECS: f32 = 0.0625;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SpectrumStyle {
    #[default]
    Bars,
    Mirror,
    Led,
    Curve,
    Waterfall,
    Waterfall3D,
}

impl SpectrumStyle {
    pub const ALL: &'static [SpectrumStyle] = &[
        SpectrumStyle::Bars,
        SpectrumStyle::Mirror,
        SpectrumStyle::Led,
        SpectrumStyle::Curve,
        SpectrumStyle::Waterfall,
        SpectrumStyle::Waterfall3D,
    ];

    pub fn label(self, zh: bool) -> &'static str {
        match self {
            SpectrumStyle::Bars => if zh { "柱状" } else { "Bars" },
            SpectrumStyle::Mirror => if zh { "镜像" } else { "Mirror" },
            SpectrumStyle::Led => "LED",
            SpectrumStyle::Curve => if zh { "曲线" } else { "Curve" },
            SpectrumStyle::Waterfall => if zh { "瀑布" } else { "Waterfall" },
            SpectrumStyle::Waterfall3D => if zh { "3D瀑布" } else { "3D" },
        }
    }
}

pub struct SpectrumSmoother {
    pub target: [f32; SPECTRUM_COLS],
    pub display: [f32; SPECTRUM_COLS],
    pub peaks: [f32; SPECTRUM_COLS],
    pub peak_hold_s: [f32; SPECTRUM_COLS],
    pub history: VecDeque<[f32; SPECTRUM_COLS]>,
    pub wf_elapsed_s: f32,
}

impl Default for SpectrumSmoother {
    fn default() -> Self {
        let mut history = VecDeque::with_capacity(WATERFALL_ROWS);
        for _ in 0..WATERFALL_ROWS {
            history.push_back([0.0; SPECTRUM_COLS]);
        }
        Self {
            target: [0.0; SPECTRUM_COLS],
            display: [0.0; SPECTRUM_COLS],
            peaks: [0.0; SPECTRUM_COLS],
            peak_hold_s: [0.0; SPECTRUM_COLS],
            history,
            wf_elapsed_s: 0.0,
        }
    }
}

impl SpectrumSmoother {
    /// Loudness-weighted linear interpolation + 3-tap spatial smoothing.
    /// Prevents noise-floor jumps when runtime.rs normalizes quiet frames by global_max.
    pub fn set_target(&mut self, raw: &[f32], level: f32) {
        if raw.is_empty() || level <= 0.005 {
            self.clear_target();
            return;
        }
        let gain = (level.powf(0.55) * 1.35).clamp(0.0, 1.0);
        let mut interp = [0.0_f32; SPECTRUM_COLS];
        let src_len = raw.len();
        if src_len == 1 {
            interp.fill(raw[0].clamp(0.0, 1.0));
        } else {
            let max_idx = (src_len - 1) as f32;
            for (i, slot) in interp.iter_mut().enumerate() {
                let pos = (i as f32 / (SPECTRUM_COLS - 1) as f32) * max_idx;
                let lo = pos.floor() as usize;
                let hi = (lo + 1).min(src_len - 1);
                let frac = pos - lo as f32;
                let v = raw[lo] * (1.0 - frac) + raw[hi] * frac;
                *slot = v.clamp(0.0, 1.0);
            }
        }
        for i in 0..SPECTRUM_COLS {
            let prev = interp[i.saturating_sub(1)];
            let cur = interp[i];
            let next = interp[(i + 1).min(SPECTRUM_COLS - 1)];
            let smoothed = (prev * 0.12 + cur * 0.76 + next * 0.12) * gain;
            self.target[i] = smoothed.clamp(0.0, 1.0);
        }
    }

    pub fn clear_target(&mut self) {
        self.target = [0.0; SPECTRUM_COLS];
    }

    /// Frame-rate-independent asymmetric attack/release temporal smoothing driven by real `dt`.
    pub fn step_dt(&mut self, dt_s: f32) {
        let dt = dt_s.clamp(0.0, 0.1);
        let attack_alpha = 1.0 - (-dt / 0.017).exp();
        let release_alpha = 1.0 - (-dt / 0.053).exp();
        for i in 0..SPECTRUM_COLS {
            let t = self.target[i];
            let d = self.display[i];
            let alpha = if t > d { attack_alpha } else { release_alpha };
            let next = d + (t - d) * alpha;
            self.display[i] = if next < 0.003 { 0.0 } else { next.clamp(0.0, 1.0) };

            if self.display[i] >= self.peaks[i] {
                self.peaks[i] = self.display[i];
                self.peak_hold_s[i] = 0.22;
            } else if self.peak_hold_s[i] > 0.0 {
                self.peak_hold_s[i] = (self.peak_hold_s[i] - dt).max(0.0);
            } else {
                self.peaks[i] = (self.peaks[i] - 1.25 * dt).max(self.display[i]);
            }
        }

        // Fixed wall-clock slice interval so waterfall scrolls at identical real speed on 60/120/144/240Hz
        self.wf_elapsed_s += dt;
        while self.wf_elapsed_s >= WATERFALL_SLICE_SECS {
            self.wf_elapsed_s -= WATERFALL_SLICE_SECS;
            self.history.push_front(self.display);
            while self.history.len() > WATERFALL_ROWS {
                self.history.pop_back();
            }
        }
    }

    pub fn waterfall_phase(&self) -> f32 {
        (self.wf_elapsed_s / WATERFALL_SLICE_SECS).clamp(0.0, 0.999)
    }
}

fn default_nrl_theme() -> crate::theme::ThemePreset {
    crate::theme::ThemePreset::ObsidianAmber
}
fn default_wall_theme() -> crate::theme::ThemePreset {
    crate::theme::ThemePreset::EmeraldRadar
}
fn default_fmo_theme() -> crate::theme::ThemePreset {
    crate::theme::ThemePreset::OceanSapphire
}
fn default_dmr_theme() -> crate::theme::ThemePreset {
    crate::theme::ThemePreset::AuroraTeal
}
fn default_rig_theme() -> crate::theme::ThemePreset {
    crate::theme::ThemePreset::GraphiteSteel
}
fn default_serial_theme() -> crate::theme::ThemePreset {
    crate::theme::ThemePreset::NebulaIndigo
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ModeThemes {
    #[serde(default = "default_nrl_theme")]
    pub nrl: crate::theme::ThemePreset,
    #[serde(default = "default_wall_theme")]
    pub monitor: crate::theme::ThemePreset,
    #[serde(default = "default_fmo_theme")]
    pub fmo: crate::theme::ThemePreset,
    #[serde(default = "default_dmr_theme")]
    pub dmr: crate::theme::ThemePreset,
    #[serde(default = "default_rig_theme")]
    pub rig: crate::theme::ThemePreset,
    #[serde(default = "default_serial_theme")]
    pub serial: crate::theme::ThemePreset,
}

impl Default for ModeThemes {
    fn default() -> Self {
        Self {
            nrl: default_nrl_theme(),
            monitor: default_wall_theme(),
            fmo: default_fmo_theme(),
            dmr: default_dmr_theme(),
            rig: default_rig_theme(),
            serial: default_serial_theme(),
        }
    }
}

impl ModeThemes {
    pub fn get(&self, mode: AppMode) -> crate::theme::ThemePreset {
        match mode {
            AppMode::Nrl => self.nrl,
            AppMode::Monitor => self.monitor,
            AppMode::Fmo => self.fmo,
            AppMode::Dmr => self.dmr,
            AppMode::Rig => self.rig,
            AppMode::Serial => self.serial,
        }
    }

    pub fn set(&mut self, mode: AppMode, preset: crate::theme::ThemePreset) {
        match mode {
            AppMode::Nrl => self.nrl = preset,
            AppMode::Monitor => self.monitor = preset,
            AppMode::Fmo => self.fmo = preset,
            AppMode::Dmr => self.dmr = preset,
            AppMode::Rig => self.rig = preset,
            AppMode::Serial => self.serial = preset,
        }
    }

    pub fn set_all(&mut self, preset: crate::theme::ThemePreset) {
        self.nrl = preset;
        self.monitor = preset;
        self.fmo = preset;
        self.dmr = preset;
        self.rig = preset;
        self.serial = preset;
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct UiPrefs {
    #[serde(default = "default_spectrum_style")]
    pub spectrum_style: SpectrumStyle,
    #[serde(default)]
    pub mode_themes: ModeThemes,
}

fn default_spectrum_style() -> SpectrumStyle {
    SpectrumStyle::Bars
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct NrlServerAuth {
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password: String,
    #[serde(default)]
    pub token: String,
    #[serde(default)]
    pub api_base: String,
    #[serde(default)]
    pub callsign: String,
    #[serde(default)]
    pub current_group_id: i32,
    /// "hamptt" | "local" | ""
    #[serde(default)]
    pub auth_kind: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NrlLoginMethod {
    #[default]
    Hamptt,
    Local,
    Token,
}

pub fn parse_nrl_callsign_ssid(raw: &str) -> (String, Option<u8>) {
    let trimmed = raw.trim();
    if let Some((cs, suffix)) = trimmed.rsplit_once('-') {
        if let Ok(ssid) = suffix.trim().parse::<u8>() {
            return (cs.trim().to_ascii_uppercase(), Some(ssid));
        }
    }
    (trimmed.to_ascii_uppercase(), None)
}

pub fn norm_server_host(host: &str) -> String {
    host.trim().to_lowercase()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AppMode {
    Nrl,
    Monitor,
    Fmo,
    Dmr,
    Rig,
    Serial,
}

#[derive(Clone, Debug)]
pub struct ActiveVoiceSource {
    pub mode: AppMode,
    pub is_tx: bool,
    pub channel: String,
    pub speaker: String,
    pub codec: String,
    #[allow(dead_code)]
    pub level: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SerialDisplayFmt {
    Hex,
    Ascii,
    Both,
}

#[derive(Clone, Debug)]
pub struct SerialFrameEntry {
    pub time: String,
    pub dir: String,
    pub bytes: Vec<u8>,
}

pub struct SerialUiState {
    pub draft: nrl_core::config::SerialTunnelConfig,
    pub available_ports: Vec<String>,
    pub com0com_pairs: Vec<nrl_core::models::Com0ComPair>,
    pub frames: Vec<SerialFrameEntry>,
    pub display_fmt: SerialDisplayFmt,
    pub paused: bool,
    pub send_hex: bool,
    pub append_crlf: bool,
    pub send_to_local: bool,
    pub busy: bool,
    pub last_rx_bytes: u64,
    pub last_tx_bytes: u64,
    pub rx_bps: u64,
    pub tx_bps: u64,
    pub rx_pulse_ticks: u8,
    pub tx_pulse_ticks: u8,
    pub rate_tick_counter: u8,
    pub port_input_sync_dirty: bool,
}

impl SerialUiState {
    pub fn from_config(cfg: &nrl_core::config::SerialTunnelConfig) -> Self {
        let ports = nrl_core::serial_tunnel::available_port_names();
        let com0com_pairs = nrl_core::serial_tunnel::detect_com0com_pairs();
        let mut draft = cfg.clone();
        if draft.port_name.trim().is_empty() {
            if let Some(first) = ports.first() {
                draft.port_name = first.clone();
            }
        }
        Self {
            draft,
            available_ports: ports,
            com0com_pairs,
            frames: Vec::new(),
            display_fmt: SerialDisplayFmt::Both,
            paused: false,
            send_hex: true,
            append_crlf: false,
            send_to_local: false,
            busy: false,
            last_rx_bytes: 0,
            last_tx_bytes: 0,
            rx_bps: 0,
            tx_bps: 0,
            rx_pulse_ticks: 0,
            tx_pulse_ticks: 0,
            rate_tick_counter: 0,
            port_input_sync_dirty: false,
        }
    }
}

pub const MONITOR_BASE_SLOTS: usize = 12;
pub const MONITOR_LINGER_SECS: u64 = 15;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MonitorTab {
    Active,
    All,
    Calls,
}

pub struct MonitorUiState {
    pub connected: bool,
    pub connecting: bool,
    pub error: String,
    pub server_host: String,
    pub rooms: Vec<MonitorRoom>,
    pub subscribed_keys: HashSet<String>,
    pub slots: Vec<Option<String>>,
    pub last_active: HashMap<String, std::time::Instant>,
    pub tab: MonitorTab,
    pub slot_tick_counter: u8,
    pub total_subs: usize,
    pub connected_clients: usize,
    pub online_devices: usize,
    pub audio_enabled: Arc<AtomicBool>,
    pub audio_pulse_s: f32,
    pub rx_level: f32,
    pub rx_peak: f32,
    pub spectrum: SpectrumSmoother,
    pub cmd_tx: Option<tokio::sync::mpsc::UnboundedSender<String>>,
    pub cancel_tx: Option<tokio::sync::watch::Sender<bool>>,
    pub generation: u64,
}

impl Default for MonitorUiState {
    fn default() -> Self {
        Self {
            connected: false,
            connecting: false,
            error: String::new(),
            server_host: String::new(),
            rooms: Vec::new(),
            subscribed_keys: HashSet::new(),
            slots: vec![None; MONITOR_BASE_SLOTS],
            last_active: HashMap::new(),
            tab: MonitorTab::Active,
            slot_tick_counter: 0,
            total_subs: 0,
            connected_clients: 0,
            online_devices: 0,
            audio_enabled: Arc::new(AtomicBool::new(true)),
            audio_pulse_s: 0.0,
            rx_level: 0.0,
            rx_peak: 0.0,
            spectrum: SpectrumSmoother::default(),
            cmd_tx: None,
            cancel_tx: None,
            generation: 0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Zh,
    En,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NrlTab {
    Messages,
    Devices,
    Servers,
    Logs,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FmoTab {
    Servers,
    Users,
    Qso,
    Logs,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DmrTab {
    Calls,
    Logs,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsTab {
    Nrl,
    Fmo,
    Dmr,
    Audio,
    Recordings,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct FmoServerItem {
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub callsign: String,
    #[serde(default)]
    pub host: String,
    #[serde(default)]
    pub port: u16,
    #[serde(default)]
    pub online: i64,
    #[serde(default)]
    pub total: i64,
    #[serde(default)]
    pub cover_km: i64,
}

impl FmoServerItem {
    pub fn probe_key(&self) -> String {
        let port = if self.port == 0 { 1883 } else { self.port };
        format!("{}:{}", self.host, port)
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct FmoClientItem {
    #[serde(default)]
    pub callsign: String,
    #[serde(default)]
    pub uid: u32,
    #[serde(default)]
    pub status_text: String,
    #[serde(default)]
    pub comment: String,
    #[serde(default)]
    pub freq: f64,
    #[serde(default)]
    pub rig: String,
    #[serde(default)]
    pub ant: String,
    #[serde(default)]
    pub height: Option<i64>,
    #[serde(default)]
    pub last_seen: i64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct FmoAprsDevice {
    #[serde(default)]
    pub callsign: String,
    #[serde(default)]
    pub base_call: String,
    #[serde(default)]
    pub dest: String,
    #[serde(default)]
    pub device_model: String,
    #[serde(default)]
    pub symbol: String,
    #[serde(default)]
    pub symbol_label: String,
    #[serde(default)]
    pub grid: String,
    #[serde(default)]
    pub rig: String,
    #[serde(default)]
    pub ant: String,
    #[serde(default)]
    pub freq: f64,
    #[serde(default)]
    pub comment: String,
    #[serde(default)]
    pub last_seen: i64,
}

#[derive(Clone, Debug, Default)]
pub struct FmoProbeInfo {
    pub status: String,
    pub error: String,
}

#[derive(Clone, Debug, Default)]
pub struct FmoViewState {
    pub callsign: String,
    pub uid: u32,
    pub passcode: String,
    pub cert_names: Vec<String>,
    pub aprs_host: String,
    pub aprs_state: String,
    pub aprs_tx_state: String,
    pub mqtt_state: String,
    pub mqtt_detail: String,
    pub server_name: String,
    pub server_host: String,
    pub server_port: u16,
    pub selected_key: String,
    pub active_speaker: String,
    pub speaker_geo_line: String,
    pub speaker_aprs_for: String,
    pub speaker_aprs_devices: Vec<FmoAprsDevice>,
    pub latency_ms: u32,
    pub jitter_ms: u32,
    pub packet_loss: f32,
    pub queued_frames: u32,
    pub rx_level: f32,
    pub tx_level: f32,
    pub rx_spectrum: Vec<f32>,
    pub rx_frames: u64,
    pub tx_frames: u64,
    pub server_info_cnt: u64,
    pub rx_text_cnt: u64,
    pub rx_muted: bool,
    pub rx_codec: String,
    pub servers: Vec<FmoServerItem>,
    pub favorites: Vec<FmoServerItem>,
    pub clients: Vec<FmoClientItem>,
    pub probes: std::collections::HashMap<String, FmoProbeInfo>,
    pub qso_phase: String,
    pub qso_peer: String,
    pub qso_log: Vec<(String, String, String, String)>,
    pub last_msg: String,
    pub show_join_help: bool,
    pub copied_join_cmd: Option<String>,
    pub hamptt_busy: bool,
    pub hamptt_status: Option<(String, bool)>,
}

impl FmoViewState {
    pub fn probe_of(&self, s: &FmoServerItem) -> Option<&FmoProbeInfo> {
        self.probes
            .get(&s.probe_key())
            .or_else(|| self.probes.get(&s.key))
    }

    pub fn is_favorited(&self, s: &FmoServerItem) -> bool {
        let pk = s.probe_key();
        self.favorites
            .iter()
            .any(|fav| fav.probe_key() == pk || (!s.key.is_empty() && fav.key == s.key))
    }

    pub fn resolved_server_name(&self) -> String {
        let raw_name = self.server_name.trim();
        let raw_host = self.server_host.trim();
        if !raw_name.is_empty() && !raw_name.eq_ignore_ascii_case(raw_host) {
            return raw_name.to_string();
        }
        let lookup = |list: &[FmoServerItem]| -> Option<String> {
            list.iter()
                .find(|s| {
                    (!self.selected_key.is_empty() && s.key == self.selected_key)
                        || (!raw_host.is_empty()
                            && s.host.trim().eq_ignore_ascii_case(raw_host)
                            && (self.server_port == 0 || s.port == self.server_port))
                })
                .and_then(|s| {
                    if !s.name.trim().is_empty() {
                        Some(s.name.trim().to_string())
                    } else if !s.callsign.trim().is_empty() {
                        Some(s.callsign.trim().to_string())
                    } else {
                        None
                    }
                })
        };
        if let Some(n) = lookup(&self.servers).or_else(|| lookup(&self.favorites)) {
            return n;
        }
        if !raw_name.is_empty() {
            return raw_name.to_string();
        }
        self.server_addr_text()
    }

    pub fn server_addr_text(&self) -> String {
        let host = self.server_host.trim();
        if host.is_empty() {
            String::new()
        } else if self.server_port > 0 {
            format!("{host}:{}", self.server_port)
        } else {
            host.to_string()
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RigSkin {
    RealisticPanel,
    ModernCard,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RigPotKind {
    RfPower,
    AfGain,
    RfGain,
    Sql,
    MicGain,
    NrLevel,
}

#[derive(Clone, Copy, Debug)]
pub enum RigDragMode {
    None,
    VfoDial {
        #[allow(dead_code)]
        center: gpui_kit::Point<gpui_kit::Pixels>,
        #[allow(dead_code)]
        prev_angle: f32,
        accum_deg: f32,
        prev_x: f32,
    },
    Pot {
        kind: RigPotKind,
        start_y: f32,
        base_pct: u32,
    },
}

#[derive(Clone, Debug)]
pub struct RigModelInfo {
    pub id: &'static str,
    pub brand: &'static str,
    pub model: &'static str,
    pub subtitle: &'static str,
    pub civ_addr: u8,
    pub default_freq_hz: u64,
    pub max_watts: u32,
    pub supports_soft_ptt: bool,
    pub supports_tuner: bool,
    pub supports_filter: bool,
    pub is_yaesu: bool,
}

pub const RIG_VFO_STEPS: &[(&str, i64, u8)] = &[
    ("10Hz", 10, 2),
    ("100Hz", 100, 2),
    ("1kHz", 1_000, 1),
    ("10kHz", 10_000, 1),
    ("100kHz", 100_000, 1),
    ("1MHz", 1_000_000, 0),
];

pub const RIG_CATALOG: &[RigModelInfo] = &[
    RigModelInfo { id: "icom_ic718", brand: "Icom", model: "IC-718", subtitle: "HF 100W · 经典短波 · 无软PTT", civ_addr: 0x5E, default_freq_hz: 7_050_000, max_watts: 100, supports_soft_ptt: false, supports_tuner: false, supports_filter: false, is_yaesu: false },
    RigModelInfo { id: "icom_ic7300", brand: "Icom", model: "IC-7300", subtitle: "HF+6m 100W · 双VFO / 软PTT / 内置天调", civ_addr: 0x94, default_freq_hz: 14_270_000, max_watts: 100, supports_soft_ptt: true, supports_tuner: true, supports_filter: true, is_yaesu: false },
    RigModelInfo { id: "icom_ic705", brand: "Icom", model: "IC-705", subtitle: "HF+V/U 10W QRP · 便携全模式 / D-STAR", civ_addr: 0xA4, default_freq_hz: 438_500_000, max_watts: 10, supports_soft_ptt: true, supports_tuner: true, supports_filter: true, is_yaesu: false },
    RigModelInfo { id: "icom_ic7100", brand: "Icom", model: "IC-7100", subtitle: "HF+V/U 100W · 分体车台", civ_addr: 0x88, default_freq_hz: 145_000_000, max_watts: 100, supports_soft_ptt: true, supports_tuner: false, supports_filter: true, is_yaesu: false },
    RigModelInfo { id: "icom_ic7610", brand: "Icom", model: "IC-7610", subtitle: "HF+6m 100W · 双接收旗舰 SDR", civ_addr: 0x98, default_freq_hz: 14_074_000, max_watts: 100, supports_soft_ptt: true, supports_tuner: true, supports_filter: true, is_yaesu: false },
    RigModelInfo { id: "icom_ic9700", brand: "Icom", model: "IC-9700", subtitle: "2m/70cm/23cm · V/U 全模式", civ_addr: 0xA2, default_freq_hz: 145_500_000, max_watts: 100, supports_soft_ptt: true, supports_tuner: false, supports_filter: true, is_yaesu: false },
    RigModelInfo { id: "icom_ic7000", brand: "Icom", model: "IC-7000", subtitle: "HF+V/U 100W · 紧凑全波段", civ_addr: 0x70, default_freq_hz: 7_050_000, max_watts: 100, supports_soft_ptt: true, supports_tuner: false, supports_filter: true, is_yaesu: false },
    RigModelInfo { id: "icom_ic7200", brand: "Icom", model: "IC-7200", subtitle: "HF+6m 100W · 三防野外短波", civ_addr: 0x76, default_freq_hz: 7_050_000, max_watts: 100, supports_soft_ptt: true, supports_tuner: false, supports_filter: true, is_yaesu: false },
    RigModelInfo { id: "icom_ic746pro", brand: "Icom", model: "IC-746PRO", subtitle: "HF+6m+2m 100W · DSP 短波", civ_addr: 0x66, default_freq_hz: 14_270_000, max_watts: 100, supports_soft_ptt: true, supports_tuner: true, supports_filter: true, is_yaesu: false },
    RigModelInfo { id: "icom_ic756pro3", brand: "Icom", model: "IC-756PROIII", subtitle: "HF+6m 100W · 经典基地台", civ_addr: 0x6E, default_freq_hz: 14_270_000, max_watts: 100, supports_soft_ptt: true, supports_tuner: true, supports_filter: true, is_yaesu: false },
    RigModelInfo { id: "icom_ic706mkiig", brand: "Icom", model: "IC-706MKIIG", subtitle: "HF+V/U 100W · 经典车台", civ_addr: 0x58, default_freq_hz: 7_050_000, max_watts: 100, supports_soft_ptt: false, supports_tuner: false, supports_filter: false, is_yaesu: false },
    RigModelInfo { id: "yaesu_ft891", brand: "Yaesu", model: "FT-891 / 网关", subtitle: "JSON 网关软 PTT 控制", civ_addr: 0x00, default_freq_hz: 7_050_000, max_watts: 100, supports_soft_ptt: true, supports_tuner: false, supports_filter: false, is_yaesu: true },
];

#[derive(Clone, Debug)]
pub struct RigUiState {
    pub skin: RigSkin,
    pub show_hex_console: bool,
    pub profile_idx: usize,
    pub dropdown_open: bool,
    pub frequency_hz: u64,
    pub vfo_b_hz: u64,
    pub mode: String,
    pub vfo_b_mode: String,
    pub tuning_seg: u8,
    pub step_index: usize,
    pub dial_angle_deg: f32,
    pub dial_locked: bool,
    pub s_meter: f32,
    pub tx_power_pct: u32,
    pub swr: f32,
    pub alc_pct: u32,
    pub sql_open: bool,
    pub data_mode: bool,
    pub filter_idx: u8,
    pub split_on: bool,
    pub preamp: u8,
    pub att: u8,
    pub agc: u8,
    pub nb: bool,
    pub nr: bool,
    pub anf: bool,
    pub comp: bool,
    pub vox: bool,
    pub bk_in: bool,
    pub tuner: bool,
    pub tuning: bool,
    pub rig_power_on: bool,
    // 6 rotary potentiometers (0..100)
    pub rf_power: u32,
    pub af_gain: u32,
    pub rf_gain: u32,
    pub sql: u32,
    pub mic_gain: u32,
    pub nr_level: u32,
    pub demo_mode: bool,
    pub tx_active: bool,
    pub hex_logs: Vec<(String, String, String)>,
    pub drag: RigDragMode,
}

impl Default for RigUiState {
    fn default() -> Self {
        Self {
            skin: RigSkin::RealisticPanel,
            show_hex_console: false,
            profile_idx: 1,
            dropdown_open: false,
            frequency_hz: 14_270_000,
            vfo_b_hz: 7_050_000,
            mode: "USB".into(),
            vfo_b_mode: "LSB".into(),
            tuning_seg: 1,
            step_index: 2, // 1kHz
            dial_angle_deg: 0.0,
            dial_locked: false,
            s_meter: 0.44,
            tx_power_pct: 0,
            swr: 1.2,
            alc_pct: 0,
            sql_open: true,
            data_mode: false,
            filter_idx: 1,
            split_on: false,
            preamp: 1,
            att: 0,
            agc: 2,
            nb: false,
            nr: true,
            anf: false,
            comp: false,
            vox: false,
            bk_in: false,
            tuner: true,
            tuning: false,
            rig_power_on: true,
            rf_power: 60,
            af_gain: 55,
            rf_gain: 85,
            sql: 15,
            mic_gain: 50,
            nr_level: 35,
            demo_mode: true,
            tx_active: false,
            hex_logs: vec![(
                chrono::Local::now().format("%H:%M:%S").to_string(),
                "SYS".into(),
                "已就绪 · 拖动 VFO 金属飞梭或 6 个旋转电位器调节".into(),
            )],
            drag: RigDragMode::None,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub enum UpdateStatus {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available(nrl_core::updater::UpdateInfo),
    Downloading {
        info: nrl_core::updater::UpdateInfo,
        downloaded: u64,
        total: Option<u64>,
    },
    Applying,
    ReadyToOpen(String),
    Error(String),
}

pub struct AppState {
    pub rt: tokio::runtime::Handle,
    pub handle: CoreHandle,
    pub runtime: RuntimeState,

    pub active_mode: AppMode,
    pub lang: Lang,
    pub nrl_tab: NrlTab,
    pub fmo_tab: FmoTab,
    pub dmr_tab: DmrTab,
    pub settings_tab: SettingsTab,

    pub show_login_modal: bool,
    pub show_settings_modal: bool,
    pub show_theme_modal: bool,
    pub show_about_modal: bool,
    pub update_status: UpdateStatus,
    pub floating_ptt_open: bool,
    pub mode_themes: ModeThemes,

    pub config: RuntimeConfig,
    pub nrl_snapshot: SessionSnapshot,
    pub nrl_logs: Vec<TimelineEvent>,
    pub fmo_logs: Vec<TimelineEvent>,
    pub chat_messages: Vec<ChatMessageEvent>,
    pub serial_tunnel: SerialTunnelSnapshot,
    pub rigctld: nrl_core::models::RigctldSnapshot,
    pub remote_ctrl: nrl_core::models::RemoteCtrlLines,
    pub remote_tcp_targets: Vec<nrl_core::models::RemoteTcpTarget>,
    pub rotator: nrl_core::models::RotatorSnapshot,
    pub subch_proxy: nrl_core::models::SubChProxySnapshot,
    pub cw: nrl_core::models::CwKeyerSnapshot,
    pub last_switch_reply: String,
    pub nrl_rx_peak: f32,
    pub nrl_tx_peak: f32,
    pub fmo_rx_peak: f32,
    pub fmo_tx_peak: f32,
    pub fmo_audio_hold_s: f32,
    pub spectrum_style: SpectrumStyle,
    pub spectrum_popup_request: Option<AppMode>,
    pub nrl_spectrum: SpectrumSmoother,
    pub fmo_spectrum: SpectrumSmoother,
    pub anim_tick: u64,

    // Platform (NRL management)
    pub platform_logged_in: bool,
    pub platform_api_base: String,
    pub platform_token: String,
    pub platform_user: Option<PlatformUser>,
    pub platform_servers: Vec<PlatformServer>,
    pub platform_groups: Vec<PlatformGroup>,
    pub platform_devices: Vec<PlatformDevice>,
    pub nrl_devices_online_only: bool,
    pub nrl_device_cache: HashMap<String, PlatformDevice>,
    pub nrl_device_pending: HashSet<String>,
    pub nrl_device_failed: HashMap<String, std::time::Instant>,
    pub platform_current_group_id: i32,
    pub nrl_group_type_filter: Option<i32>,
    pub nrl_favorites: Vec<PlatformServer>,
    pub nrl_server_auths: HashMap<String, NrlServerAuth>,
    pub login_modal_prefill_dirty: bool,
    pub login_error: String,
    pub login_busy: bool,
    pub nrl_login_method: NrlLoginMethod,

    // FMO
    pub fmo: FmoViewState,

    // DMR
    pub dmr_state_ref: Option<Arc<nrl_core::dmr::DmrState>>,
    pub dmr_snapshot: DmrStateSnapshot,
    pub dmr_presets: Vec<DmrNetworkPreset>,
    pub dmr_rx_slot1: f32,
    pub dmr_rx_slot2: f32,
    pub dmr_rx_level: f32,
    pub dmr_rx_peak: f32,
    pub dmr_tx_level: f32,
    pub dmr_tx_peak: f32,
    pub dmr_audio_hold_s: f32,
    pub dmr_spectrum: SpectrumSmoother,
    pub last_spectrum_frame_at: std::time::Instant,
    pub dmr_editing_tg_id: Option<u32>,
    pub dmr_error: String,

    // Monitor
    pub monitor: MonitorUiState,

    // Serial Tunnel
    pub serial: SerialUiState,

    // Rig
    pub rig: RigUiState,

    // Hover states for clean hover-revealed row/card actions
    pub hovered_fmo_server: Option<String>,
    pub hovered_nrl_server: Option<String>,
    pub hovered_monitor_room: Option<String>,
    pub hovered_recording_id: Option<String>,
    pub hovered_dmr_tg_id: Option<u32>,

    // Call recordings (NRL / WALL / FMO / DMR)
    pub recordings: Vec<nrl_core::recordings::RecordingItem>,
    pub playing_recording_path: Option<String>,
    pub playing_recording_cancel: Option<Arc<AtomicBool>>,

    // Audio devices
    pub audio_input_devices: Vec<nrl_core::audio::AudioDeviceInfo>,
    pub audio_output_devices: Vec<nrl_core::audio::AudioDeviceInfo>,
    pub audio_switching: bool,

    // Status toast
    pub toast: Option<(String, bool)>,
    pub toast_expires_at: Option<std::time::Instant>,
    pub local_ptt_active: bool,
    pub ptt_optimistic_tx: Option<bool>,
    pub ptt_gesture: crate::widgets::hybrid_ptt::HybridPttState,
}

impl AppState {
    pub fn new(
        rt: tokio::runtime::Handle,
        handle: CoreHandle,
        runtime: RuntimeState,
    ) -> Self {
        let config = nrl_core::config::load_or_default(&handle);
        let nrl_favorites = load_nrl_favorites(handle.config_dir());
        let ui_prefs = load_ui_prefs(handle.config_dir());
        let mut nrl_server_auths = load_nrl_server_auths(handle.config_dir());
        // Seed per-server auth from legacy single-server config fields if missing
        if !config.auth_token.trim().is_empty() {
            let seed_host = if !config.auth_server.trim().is_empty() {
                config.auth_server.as_str()
            } else {
                config.server.as_str()
            };
            let key = norm_server_host(seed_host);
            if !key.is_empty() {
                let needs_seed = nrl_server_auths
                    .get(&key)
                    .map(|a| a.token.trim().is_empty())
                    .unwrap_or(true);
                if needs_seed {
                    let entry = nrl_server_auths.entry(key).or_default();
                    entry.token = config.auth_token.clone();
                    if entry.api_base.is_empty() {
                        entry.api_base = config.api_base.clone();
                    }
                    if entry.username.is_empty() {
                        entry.username = config.login_username.clone();
                    }
                    if entry.callsign.is_empty() {
                        entry.callsign = config.callsign.clone();
                    }
                    if entry.current_group_id == 0 {
                        entry.current_group_id = config.current_group_id;
                    }
                    save_nrl_server_auths(handle.config_dir(), &nrl_server_auths);
                }
            }
        }
        let dmr_presets = network_presets();
        let boot = rt.block_on(runtime.bootstrap());
        let initial_snap = boot.snapshot;
        let initial_timeline = boot.timeline;
        let dmr_state_ref = rt.block_on(runtime.dmr_state());
        let dmr_snap = if let Some(ref dmr) = dmr_state_ref {
            dmr.snapshot()
        } else {
            nrl_core::dmr::DmrState::new(handle.config_dir().join("dmr")).snapshot()
        };
        let serial_snap = rt.block_on(runtime.serial_tunnel_snapshot());
        let serial_ui = SerialUiState::from_config(&config.serial_tunnel);
        let fmo_view = rt.block_on(async {
            let mut v = FmoViewState::default();
            if let Some(fmo) = runtime.fmo_state().await {
                let s = fmo.full_snapshot().await;
                apply_fmo_snapshot_json(&mut v, &s);
            }
            v
        });

        let active_mode = if config.protocol == "fmo" {
            AppMode::Fmo
        } else {
            AppMode::Nrl
        };

        let initial_recordings =
            nrl_core::recordings::list_recordings(&config.voice_save_path, 200);
        let init_cfg = config.clone();
        let rt_cfg = runtime.clone();
        rt.spawn(async move {
            rt_cfg.set_config(init_cfg).await;
        });

        let mut app = Self {
            rt,
            handle,
            runtime,
            active_mode,
            lang: Lang::Zh,
            nrl_tab: NrlTab::Messages,
            fmo_tab: FmoTab::Servers,
            dmr_tab: DmrTab::Calls,
            settings_tab: SettingsTab::Nrl,
            show_login_modal: false,
            show_settings_modal: false,
            show_theme_modal: false,
            show_about_modal: false,
            update_status: UpdateStatus::Idle,
            floating_ptt_open: false,
            mode_themes: ui_prefs.mode_themes,
            config: config.clone(),
            nrl_snapshot: initial_snap,
            nrl_logs: Vec::new(),
            fmo_logs: Vec::new(),
            chat_messages: Vec::new(),
            serial_tunnel: serial_snap,
            rigctld: nrl_core::models::RigctldSnapshot {
                bind_addr: config.rigctld_bind.clone(),
                port: config.rigctld_port,
                civ_addr: config.rigctld_civ_addr,
                ..Default::default()
            },
            remote_ctrl: nrl_core::models::RemoteCtrlLines::default(),
            remote_tcp_targets: Vec::new(),
            rotator: nrl_core::models::RotatorSnapshot {
                bind_addr: config.rotator.bind_addr.clone(),
                port: config.rotator.port,
                transport: config.rotator.transport.clone(),
                sub_channel: config.rotator.sub_channel,
                speed: config.rotator.speed,
                ..Default::default()
            },
            subch_proxy: nrl_core::models::SubChProxySnapshot {
                bind_addr: config.tcp_map.bind_addr.clone(),
                local_port: config.tcp_map.local_port,
                sub_channel: config.tcp_map.sub_channel,
                ..Default::default()
            },
            cw: nrl_core::models::CwKeyerSnapshot {
                wpm: config.cw.wpm,
                lead_ms: config.cw.lead_ms,
                hang_ms: config.cw.hang_ms,
                auto_ptt: config.cw.auto_ptt,
                sidetone_enabled: config.cw.sidetone_enabled,
                sidetone_hz: config.cw.sidetone_hz,
                rx_decode_enabled: config.cw.rx_decode_enabled,
                winkeyer_bind: config.cw.winkeyer_bind.clone(),
                winkeyer_port: config.cw.winkeyer_port,
                ..Default::default()
            },
            last_switch_reply: String::new(),
            nrl_rx_peak: 0.0,
            nrl_tx_peak: 0.0,
            fmo_rx_peak: 0.0,
            fmo_tx_peak: 0.0,
            fmo_audio_hold_s: 0.0,
            spectrum_style: ui_prefs.spectrum_style,
            spectrum_popup_request: None,
            nrl_spectrum: SpectrumSmoother::default(),
            fmo_spectrum: SpectrumSmoother::default(),
            anim_tick: 0,
            platform_logged_in: false,
            platform_api_base: String::new(),
            platform_token: String::new(),
            platform_user: None,
            platform_servers: Vec::new(),
            platform_groups: Vec::new(),
            platform_devices: Vec::new(),
            nrl_devices_online_only: true,
            nrl_device_cache: HashMap::new(),
            nrl_device_pending: HashSet::new(),
            nrl_device_failed: HashMap::new(),
            platform_current_group_id: 0,
            nrl_group_type_filter: None,
            nrl_favorites,
            nrl_server_auths,
            login_modal_prefill_dirty: false,
            login_error: String::new(),
            login_busy: false,
            nrl_login_method: NrlLoginMethod::Hamptt,
            fmo: fmo_view,
            dmr_state_ref,
            dmr_snapshot: dmr_snap,
            dmr_presets,
            dmr_rx_slot1: 0.0,
            dmr_rx_slot2: 0.0,
            dmr_rx_level: 0.0,
            dmr_rx_peak: 0.0,
            dmr_tx_level: 0.0,
            dmr_tx_peak: 0.0,
            dmr_audio_hold_s: 0.0,
            dmr_spectrum: SpectrumSmoother::default(),
            last_spectrum_frame_at: std::time::Instant::now(),
            dmr_editing_tg_id: None,
            dmr_error: String::new(),
            monitor: MonitorUiState::default(),
            serial: serial_ui,
            rig: RigUiState::default(),
            hovered_fmo_server: None,
            hovered_nrl_server: None,
            hovered_monitor_room: None,
            hovered_recording_id: None,
            hovered_dmr_tg_id: None,
            recordings: initial_recordings,
            playing_recording_path: None,
            playing_recording_cancel: None,
            audio_input_devices: Vec::new(),
            audio_output_devices: Vec::new(),
            audio_switching: false,
            toast: None,
            toast_expires_at: None,
            local_ptt_active: false,
            ptt_optimistic_tx: None,
            ptt_gesture: crate::widgets::hybrid_ptt::HybridPttState::default(),
        };
        for ev in initial_timeline.into_iter().rev() {
            app.push_timeline_event(ev);
        }
        app
    }

    pub fn zh(&self) -> bool {
        self.lang == Lang::Zh
    }

    pub fn tr<'a>(&self, zh: &'a str, en: &'a str) -> &'a str {
        if self.zh() { zh } else { en }
    }

    pub fn active_proto_str(&self) -> &'static str {
        match self.active_mode {
            AppMode::Nrl | AppMode::Monitor | AppMode::Rig | AppMode::Serial => "nrl",
            AppMode::Fmo => "fmo",
            AppMode::Dmr => "dmr",
        }
    }

    pub fn is_mode_tx(&self, mode: AppMode) -> bool {
        match mode {
            AppMode::Nrl | AppMode::Monitor | AppMode::Rig | AppMode::Serial => {
                if mode == AppMode::Rig && self.rig.demo_mode {
                    return self.rig.tx_active;
                }
                self.nrl_snapshot.is_transmitting && self.nrl_snapshot.tx_protocol == "nrl"
                    || self.nrl_snapshot.bridge_tx_nrl
            }
            AppMode::Fmo => {
                self.nrl_snapshot.is_transmitting && self.nrl_snapshot.tx_protocol == "fmo"
                    || self.nrl_snapshot.bridge_tx_fmo
            }
            AppMode::Dmr => {
                self.nrl_snapshot.is_transmitting && self.nrl_snapshot.tx_protocol == "dmr"
                    || self.dmr_snapshot.is_transmitting
            }
        }
    }

    pub fn active_voice_sources(&self) -> Vec<ActiveVoiceSource> {
        let mut out: Vec<ActiveVoiceSource> = Vec::new();
        let zh = self.zh();

        // 1. NRL
        let nrl_channel = {
            let g = self
                .platform_groups
                .iter()
                .find(|g| g.id == self.platform_current_group_id)
                .map(|g| format!("{} · {}", g.id, g.name));
            g.unwrap_or_else(|| {
                if !self.config.server_name.trim().is_empty() {
                    self.config.server_name.trim().to_string()
                } else if !self.config.server.trim().is_empty() {
                    self.config.server.trim().to_string()
                } else {
                    "NRL".to_string()
                }
            })
        };
        if self.is_mode_tx(AppMode::Nrl) {
            out.push(ActiveVoiceSource {
                mode: AppMode::Nrl,
                is_tx: true,
                channel: nrl_channel,
                speaker: format!("{}-{}", self.config.callsign, self.config.ssid),
                codec: if self.config.voice_codec == "opus" {
                    "OPUS".to_string()
                } else {
                    "G.711".to_string()
                },
                level: self.nrl_snapshot.tx_level,
            });
        } else {
            let spk = self.nrl_snapshot.active_speaker.trim();
            if !spk.is_empty() || self.nrl_snapshot.rx_level > 0.015 {
                let speaker = if !spk.is_empty() {
                    if self.nrl_snapshot.active_speaker_ssid > 0 {
                        format!("{spk}-{}", self.nrl_snapshot.active_speaker_ssid)
                    } else {
                        spk.to_string()
                    }
                } else if zh {
                    "语音接收中".to_string()
                } else {
                    "RX Audio".to_string()
                };
                out.push(ActiveVoiceSource {
                    mode: AppMode::Nrl,
                    is_tx: false,
                    channel: nrl_channel,
                    speaker,
                    codec: if self.config.voice_codec == "opus" {
                        "OPUS".to_string()
                    } else {
                        "G.711".to_string()
                    },
                    level: self.nrl_snapshot.rx_level,
                });
            }
        }

        // 2. WALL (Monitor)
        let wall_audio_on = self.monitor.audio_enabled.load(Ordering::Relaxed);
        if wall_audio_on {
            let mut wall_added = 0usize;
            for r in self
                .monitor
                .rooms
                .iter()
                .filter(|r| self.monitor.subscribed_keys.contains(&r.room_key) && r.active)
            {
                if wall_added >= 3 {
                    break;
                }
                let channel = if r.room_id != 0 {
                    if r.room_name.trim().is_empty() {
                        format!("#{}", r.room_id)
                    } else {
                        format!("#{} {}", r.room_id, r.room_name.trim())
                    }
                } else if !r.room_name.trim().is_empty() {
                    r.room_name.trim().to_string()
                } else {
                    r.room_key.clone()
                };
                let spk = r.speaker_text();
                let speaker = if !spk.is_empty() {
                    spk
                } else if zh {
                    "通联中".to_string()
                } else {
                    "Speaking".to_string()
                };
                out.push(ActiveVoiceSource {
                    mode: AppMode::Monitor,
                    is_tx: false,
                    channel,
                    speaker,
                    codec: "PCM".to_string(),
                    level: self.monitor.rx_level.max(0.25),
                });
                wall_added += 1;
            }
            if wall_added == 0
                && (self.monitor.audio_pulse_s > 0.0 || self.monitor.rx_level > 0.015)
            {
                let channel = if self.monitor.subscribed_keys.len() == 1 {
                    let only_key = self.monitor.subscribed_keys.iter().next().unwrap();
                    if let Some(r) = self.monitor.rooms.iter().find(|r| &r.room_key == only_key) {
                        if r.room_id != 0 {
                            format!("#{} {}", r.room_id, r.room_name.trim())
                        } else if !r.room_name.trim().is_empty() {
                            r.room_name.trim().to_string()
                        } else {
                            only_key.clone()
                        }
                    } else {
                        only_key.clone()
                    }
                } else if zh {
                    format!("大屏监听 ({} 房间)", self.monitor.subscribed_keys.len())
                } else {
                    format!("Monitor ({} rooms)", self.monitor.subscribed_keys.len())
                };
                out.push(ActiveVoiceSource {
                    mode: AppMode::Monitor,
                    is_tx: false,
                    channel,
                    speaker: if zh {
                        "音频播放中".to_string()
                    } else {
                        "Audio Playing".to_string()
                    },
                    codec: "PCM".to_string(),
                    level: self.monitor.rx_level,
                });
            }
        }

        // 3. FMO
        let fmo_ch = {
            let n = self.fmo.resolved_server_name();
            if !n.is_empty() {
                n
            } else {
                "FMO".to_string()
            }
        };
        let fmo_codec = if !self.fmo.rx_codec.is_empty() {
            self.fmo.rx_codec.clone()
        } else {
            "OPUS".to_string()
        };
        if self.is_mode_tx(AppMode::Fmo) {
            out.push(ActiveVoiceSource {
                mode: AppMode::Fmo,
                is_tx: true,
                channel: fmo_ch,
                speaker: self.fmo.callsign.clone(),
                codec: fmo_codec,
                level: self.fmo.tx_level,
            });
        } else {
            let spk = self.fmo.active_speaker.trim();
            if !spk.is_empty() || (!self.fmo.rx_muted && self.fmo.rx_level > 0.015) {
                out.push(ActiveVoiceSource {
                    mode: AppMode::Fmo,
                    is_tx: false,
                    channel: fmo_ch,
                    speaker: if !spk.is_empty() {
                        spk.to_string()
                    } else if zh {
                        "语音接收中".to_string()
                    } else {
                        "RX Audio".to_string()
                    },
                    codec: fmo_codec,
                    level: self.fmo.rx_level,
                });
            }
        }

        // 4. DMR
        let dcfg = &self.dmr_snapshot.config;
        let resolve_dmr_tg_name = |id: u32, fallback: &str| -> String {
            if !fallback.trim().is_empty() {
                return fallback.trim().to_string();
            }
            if id == dcfg.slot1_talkgroup && !dcfg.slot1_name.trim().is_empty() {
                return dcfg.slot1_name.trim().to_string();
            }
            if id == dcfg.slot2_talkgroup && !dcfg.slot2_name.trim().is_empty() {
                return dcfg.slot2_name.trim().to_string();
            }
            dcfg.favorite_talkgroups
                .iter()
                .find(|t| t.id == id && !t.name.trim().is_empty())
                .map(|t| t.name.trim().to_string())
                .unwrap_or_default()
        };
        if self.is_mode_tx(AppMode::Dmr) {
            let slot = if dcfg.slot == 1 { 1 } else { 2 };
            let (tg, tg_raw) = if slot == 1 {
                (dcfg.slot1_talkgroup, dcfg.slot1_name.as_str())
            } else {
                (dcfg.slot2_talkgroup, dcfg.slot2_name.as_str())
            };
            let tg_nm = resolve_dmr_tg_name(tg, tg_raw);
            let channel = if tg_nm.is_empty() {
                format!("TS{slot} · TG{tg}")
            } else {
                format!("TS{slot} · TG{tg} {tg_nm}")
            };
            let speaker = if dcfg.dmr_id > 0 {
                format!("{} · ID {}", dcfg.callsign, dcfg.dmr_id)
            } else {
                dcfg.callsign.clone()
            };
            out.push(ActiveVoiceSource {
                mode: AppMode::Dmr,
                is_tx: true,
                channel,
                speaker,
                codec: "AMBE+".to_string(),
                level: self.dmr_tx_level,
            });
        } else {
            let mut dmr_added = 0usize;
            for (call_opt, slot_lvl) in [
                (self.dmr_snapshot.active_slot1.as_ref(), self.dmr_rx_slot1),
                (self.dmr_snapshot.active_slot2.as_ref(), self.dmr_rx_slot2),
            ] {
                if let Some(call) = call_opt {
                    let tg_nm = resolve_dmr_tg_name(call.talkgroup_id, &call.talkgroup_name);
                    let channel = if tg_nm.is_empty() {
                        format!("TS{} · TG{}", call.slot, call.talkgroup_id)
                    } else {
                        format!("TS{} · TG{} {tg_nm}", call.slot, call.talkgroup_id)
                    };
                    let speaker = if call.source_id > 0 {
                        format!("{} · ID {}", call.speaker, call.source_id)
                    } else {
                        call.speaker.clone()
                    };
                    out.push(ActiveVoiceSource {
                        mode: AppMode::Dmr,
                        is_tx: false,
                        channel,
                        speaker,
                        codec: "AMBE+".to_string(),
                        level: slot_lvl.max(self.dmr_rx_level),
                    });
                    dmr_added += 1;
                }
            }
            if dmr_added == 0 && dcfg.rx_play && self.dmr_rx_level > 0.015 {
                let slot = if dcfg.slot == 1 { 1 } else { 2 };
                let (tg, tg_raw) = if slot == 1 {
                    (dcfg.slot1_talkgroup, dcfg.slot1_name.as_str())
                } else {
                    (dcfg.slot2_talkgroup, dcfg.slot2_name.as_str())
                };
                let tg_nm = resolve_dmr_tg_name(tg, tg_raw);
                let channel = if tg_nm.is_empty() {
                    format!("TS{slot} · TG{tg}")
                } else {
                    format!("TS{slot} · TG{tg} {tg_nm}")
                };
                out.push(ActiveVoiceSource {
                    mode: AppMode::Dmr,
                    is_tx: false,
                    channel,
                    speaker: if zh {
                        "语音接收中".to_string()
                    } else {
                        "RX Audio".to_string()
                    },
                    codec: "AMBE+".to_string(),
                    level: self.dmr_rx_level,
                });
            }
        }

        out
    }

    pub fn mode_voice_activity(&self, mode: AppMode) -> Option<bool> {
        let mut has_rx = false;
        for src in self.active_voice_sources() {
            if src.mode == mode {
                if src.is_tx {
                    return Some(true);
                }
                has_rx = true;
            }
        }
        if has_rx {
            Some(false)
        } else {
            None
        }
    }

    pub fn mode_status_color(&self, mode: AppMode) -> gpui_kit::Hsla {
        let p = crate::theme::palette();
        if self.is_mode_tx(mode) {
            return p.tx;
        }
        match mode {
            AppMode::Nrl => match self.nrl_snapshot.connection.as_str() {
                "connected" => p.ok,
                "connecting" | "recovering" => p.warn,
                _ => p.offline,
            },
            AppMode::Monitor => {
                if self.monitor.connected {
                    if self.monitor.rooms.iter().any(|r| r.active) {
                        p.rx_wall
                    } else {
                        p.wall
                    }
                } else if self.monitor.connecting {
                    p.warn
                } else if !self.monitor.error.is_empty() {
                    p.tx
                } else {
                    p.offline
                }
            }
            AppMode::Fmo => match self.fmo.mqtt_state.as_str() {
                "connected" => p.ok,
                "connecting" => p.warn,
                _ => p.offline,
            },
            AppMode::Dmr => match self.dmr_snapshot.connection.as_str() {
                "connected" => p.ok,
                "connecting" | "authenticating" | "configuring" | "reconnecting" => p.warn,
                "error" => p.tx,
                _ => p.offline,
            },
            AppMode::Rig => {
                if self.rig.demo_mode {
                    p.fmo
                } else {
                    p.offline
                }
            }
            AppMode::Serial => {
                if self.serial_tunnel.running && self.serial_tunnel.status == "connected" {
                    p.ok
                } else if self.serial_tunnel.running {
                    p.warn
                } else if self.serial_tunnel.status == "error"
                    || !self.serial_tunnel.last_error.is_empty()
                {
                    p.tx
                } else {
                    p.offline
                }
            }
        }
    }

    pub fn set_mode(&mut self, mode: AppMode, cx: &mut Context<Self>) {
        self.active_mode = mode;
        self.ptt_optimistic_tx = None;
        if mode == AppMode::Monitor {
            self.ensure_monitor_connected(cx);
        } else if mode == AppMode::Serial {
            self.refresh_serial_ports(cx);
            self.poll_serial_snapshot(cx);
        }
        cx.notify();
    }

    pub fn open_settings_for_active_mode(&mut self, cx: &mut Context<Self>) {
        self.settings_tab = match self.active_mode {
            AppMode::Fmo => SettingsTab::Fmo,
            AppMode::Dmr => SettingsTab::Dmr,
            AppMode::Nrl | AppMode::Monitor | AppMode::Rig | AppMode::Serial => SettingsTab::Nrl,
        };
        self.show_settings_modal = true;
        self.refresh_audio_devices(cx);
        cx.notify();
    }

    pub fn refresh_audio_devices(&mut self, cx: &mut Context<Self>) {
        let rt = self.rt.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn_blocking(|| {
                    (
                        nrl_core::audio::list_input_devices(),
                        nrl_core::audio::list_output_devices(),
                    )
                })
                .await;
            if let Ok((inputs, outputs)) = res {
                let _ = this.update(cx, |s, cx| {
                    s.audio_input_devices = inputs;
                    s.audio_output_devices = outputs;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn select_audio_devices(
        &mut self,
        input_device: String,
        output_device: String,
        cx: &mut Context<Self>,
    ) {
        if self.audio_switching {
            return;
        }
        self.audio_switching = true;
        cx.notify();

        let rt = self.rt.clone();
        let runtime = self.runtime.clone();
        let in_cmp = input_device.clone();
        let out_cmp = output_device.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move { runtime.set_audio_devices(input_device, output_device).await })
                .await;
            let _ = this.update(cx, |s, cx| {
                s.audio_switching = false;
                match res {
                    Ok(Ok(snap)) => {
                        s.nrl_snapshot = snap;
                        s.config.input_device = in_cmp;
                        s.config.output_device = out_cmp;
                        s.refresh_audio_devices(cx);
                        let msg = if s.zh() {
                            "音频设备已切换"
                        } else {
                            "Audio device updated"
                        };
                        s.set_toast(msg.to_string(), false, cx);
                    }
                    Ok(Err(e)) => s.set_toast(e, true, cx),
                    Err(e) => s.set_toast(e.to_string(), true, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn current_group_name(&self) -> String {
        self.platform_groups
            .iter()
            .find(|g| g.id == self.platform_current_group_id)
            .map(|g| format!("{} · {}", g.id, g.name))
            .unwrap_or_else(|| {
                if self.zh() {
                    "未选择房间".into()
                } else {
                    "No room".into()
                }
            })
    }

    pub fn theme_for_mode(&self, mode: AppMode) -> crate::theme::ThemePreset {
        self.mode_themes.get(mode)
    }

    fn persist_ui_prefs(&self) {
        save_ui_prefs(
            self.handle.config_dir(),
            &UiPrefs {
                spectrum_style: self.spectrum_style,
                mode_themes: self.mode_themes.clone(),
            },
        );
    }

    pub fn set_mode_theme(
        &mut self,
        mode: AppMode,
        preset: crate::theme::ThemePreset,
        cx: &mut Context<Self>,
    ) {
        if self.mode_themes.get(mode) != preset {
            self.mode_themes.set(mode, preset);
            self.persist_ui_prefs();
            cx.notify();
        }
    }

    pub fn apply_theme_to_all_modes(
        &mut self,
        preset: crate::theme::ThemePreset,
        cx: &mut Context<Self>,
    ) {
        self.mode_themes.set_all(preset);
        self.persist_ui_prefs();
        let zh = self.zh();
        let msg = if zh {
            format!("已将「{}」应用到全部模式", preset.label(true))
        } else {
            format!("Applied \"{}\" to all modes", preset.label(false))
        };
        self.set_toast(msg, false, cx);
    }

    pub fn reset_mode_themes(&mut self, cx: &mut Context<Self>) {
        self.mode_themes = ModeThemes::default();
        self.persist_ui_prefs();
        let msg = self
            .tr("已恢复各模式默认配色", "Reset mode themes to defaults")
            .to_string();
        self.set_toast(msg, false, cx);
    }

    pub fn set_spectrum_style(&mut self, style: SpectrumStyle, cx: &mut Context<Self>) {
        if self.spectrum_style != style {
            self.spectrum_style = style;
            self.persist_ui_prefs();
            cx.notify();
        }
    }

    pub fn open_spectrum_popup(&mut self, mode: AppMode, cx: &mut Context<Self>) {
        self.spectrum_popup_request = Some(mode);
        cx.notify();
    }

    pub fn set_nrl_group_type_filter(&mut self, group_type: Option<i32>, cx: &mut Context<Self>) {
        if self.nrl_group_type_filter != group_type {
            self.nrl_group_type_filter = group_type;
            cx.notify();
        }
    }

    pub fn set_toast(&mut self, msg: impl Into<String>, is_error: bool, cx: &mut Context<Self>) {
        let ttl_ms = if is_error { 4500 } else { 2500 };
        self.toast = Some((msg.into(), is_error));
        self.toast_expires_at = Some(
            std::time::Instant::now() + std::time::Duration::from_millis(ttl_ms),
        );
        cx.notify();
    }

    pub fn clear_toast(&mut self, cx: &mut Context<Self>) {
        if self.toast.is_some() || self.toast_expires_at.is_some() {
            self.toast = None;
            self.toast_expires_at = None;
            cx.notify();
        }
    }

    fn push_timeline_event(&mut self, ev: TimelineEvent) {
        let is_bridge =
            ev.title.contains("互转") || ev.title.to_lowercase().contains("bridge");
        let is_fmo =
            ev.title.contains("FMO") || ev.title.contains("APRS") || ev.title.contains("QSO");
        if is_fmo || is_bridge {
            self.fmo_logs.insert(0, ev.clone());
            self.fmo_logs.truncate(200);
        }
        if !is_fmo || is_bridge {
            self.nrl_logs.insert(0, ev);
            self.nrl_logs.truncate(200);
        }
    }

    pub fn apply_core_event(
        &mut self,
        name: &str,
        payload: serde_json::Value,
        cx: &mut Context<Self>,
    ) {
        match name {
            "runtime://snapshot" => {
                if let Ok(snap) = serde_json::from_value::<SessionSnapshot>(payload) {
                    self.nrl_rx_peak = self.nrl_rx_peak.max(snap.rx_level);
                    self.nrl_tx_peak = self.nrl_tx_peak.max(snap.tx_level);
                    if snap.is_transmitting && snap.tx_protocol == "nrl" {
                        self.nrl_spectrum
                            .set_target(&snap.tx_spectrum, snap.tx_level);
                    } else {
                        self.nrl_spectrum
                            .set_target(&snap.rx_spectrum, snap.rx_level);
                    }
                    self.nrl_snapshot = snap;
                    self.ptt_optimistic_tx = None;
                }
            }
            "runtime://audio-state" => {
                if let Ok(a) = serde_json::from_value::<RealtimeAudioState>(payload) {
                    self.nrl_snapshot.active_speaker = a.active_speaker;
                    self.nrl_snapshot.active_speaker_ssid = a.active_speaker_ssid;
                    self.nrl_snapshot.rx_level = a.rx_level;
                    self.nrl_snapshot.tx_level = a.tx_level;
                    self.nrl_snapshot.rx_spectrum = a.rx_spectrum;
                    self.nrl_snapshot.tx_spectrum = a.tx_spectrum;
                    self.nrl_snapshot.queued_frames = a.queued_frames;
                    self.nrl_snapshot.uplink_kbps = a.uplink_kbps;
                    self.nrl_snapshot.downlink_kbps = a.downlink_kbps;
                    self.nrl_snapshot.is_transmitting = a.is_transmitting;
                    self.nrl_snapshot.tx_protocol = a.tx_protocol;
                    self.nrl_rx_peak = self.nrl_rx_peak.max(a.rx_level);
                    self.nrl_tx_peak = self.nrl_tx_peak.max(a.tx_level);
                    if self.nrl_snapshot.is_transmitting
                        && self.nrl_snapshot.tx_protocol == "nrl"
                    {
                        self.nrl_spectrum
                            .set_target(&self.nrl_snapshot.tx_spectrum, self.nrl_snapshot.tx_level);
                    } else if self.nrl_snapshot.is_transmitting
                        && self.nrl_snapshot.tx_protocol == "fmo"
                    {
                        self.fmo.tx_level = a.tx_level;
                        self.fmo_tx_peak = self.fmo_tx_peak.max(a.tx_level);
                        self.fmo_spectrum
                            .set_target(&self.nrl_snapshot.tx_spectrum, a.tx_level);
                    } else {
                        self.nrl_spectrum
                            .set_target(&self.nrl_snapshot.rx_spectrum, self.nrl_snapshot.rx_level);
                    }
                    let spk = self.nrl_snapshot.active_speaker.trim().to_string();
                    let spk_ssid = self.nrl_snapshot.active_speaker_ssid;
                    if !spk.is_empty() {
                        self.ensure_nrl_device_loaded(&spk, spk_ssid, cx);
                    }
                }
            }
            "runtime://timeline" => {
                if let Ok(ev) = serde_json::from_value::<TimelineEvent>(payload) {
                    self.push_timeline_event(ev);
                }
            }
            "runtime://chat-message" => {
                if let Ok(msg) = serde_json::from_value::<ChatMessageEvent>(payload) {
                    if msg.type_.as_deref() == Some("voice") {
                        let meta_parts: Vec<&str> = msg.meta.split('-').collect();
                        let proto = meta_parts
                            .first()
                            .map(|s| s.trim().to_ascii_uppercase())
                            .filter(|s| matches!(s.as_str(), "NRL" | "WALL" | "FMO" | "DMR"))
                            .unwrap_or_else(|| "NRL".to_string());
                        let has_file = msg
                            .file_path
                            .as_deref()
                            .map(|s| !s.trim().is_empty())
                            .unwrap_or(false);
                        // DMR calls without a WAV file already live in DmrState::recent_calls
                        if proto == "DMR" && !has_file {
                            return;
                        }
                        let callsign = if meta_parts.len() >= 3 {
                            let base = meta_parts[1].trim();
                            let ssid = meta_parts[2].trim();
                            if ssid.is_empty() || ssid == "0" {
                                base.to_string()
                            } else {
                                format!("{base}-{ssid}")
                            }
                        } else {
                            msg.meta.clone()
                        };
                        let fp_str = msg.file_path.clone().unwrap_or_default();
                        let item_id = if !fp_str.is_empty() {
                            fp_str.clone()
                        } else {
                            msg.id.clone()
                        };
                        let size_bytes = if !fp_str.is_empty() {
                            let est = ((msg.duration.unwrap_or(0.0) * 16000.0) as u64) + 44;
                            std::fs::metadata(&fp_str)
                                .ok()
                                .map(|m| m.len())
                                .filter(|&n| n > 44)
                                .unwrap_or(est)
                        } else {
                            0
                        };
                        let (channel, badge, codec, detail) = match proto.as_str() {
                            "NRL" => {
                                let ch = self
                                    .platform_groups
                                    .iter()
                                    .find(|g| g.id == self.platform_current_group_id)
                                    .map(|g| format!("{} · {}", g.id, g.name))
                                    .unwrap_or_else(|| {
                                        if !self.config.server_name.trim().is_empty() {
                                            self.config.server_name.trim().to_string()
                                        } else {
                                            self.config.server.clone()
                                        }
                                    });
                                let (cs_base, ssid_opt) = if msg.side == "self" {
                                    (self.config.callsign.clone(), Some(self.config.ssid))
                                } else {
                                    parse_nrl_callsign_ssid(&callsign)
                                };
                                let dev = ssid_opt
                                    .and_then(|s| self.lookup_nrl_device(&cs_base, s).cloned());
                                if dev.is_none() {
                                    if let Some(s) = ssid_opt {
                                        self.ensure_nrl_device_loaded(&cs_base, s, cx);
                                    }
                                }
                                let (bdg, det) =
                                    self.format_nrl_record_meta(dev.as_ref(), msg.side == "self");
                                let cd = if self.config.voice_codec == "opus" {
                                    "OPUS".to_string()
                                } else {
                                    "G.711".to_string()
                                };
                                (ch, bdg, cd, det)
                            }
                            "FMO" => {
                                let srv_name = {
                                    let r = self.fmo.resolved_server_name();
                                    if !r.is_empty() {
                                        r
                                    } else if !self.fmo.server_host.trim().is_empty() {
                                        format!(
                                            "{}:{}",
                                            self.fmo.server_host.trim(),
                                            self.fmo.server_port
                                        )
                                    } else {
                                        "FMO".to_string()
                                    }
                                };
                                let cd = if self
                                    .fmo
                                    .rx_codec
                                    .to_ascii_uppercase()
                                    .contains("OPUS")
                                {
                                    "OPUS".to_string()
                                } else {
                                    "ADPCM".to_string()
                                };
                                let cs_base = callsign
                                    .split('-')
                                    .next()
                                    .unwrap_or(&callsign)
                                    .to_ascii_uppercase();
                                let matched_client = if msg.side == "self" {
                                    None
                                } else {
                                    self.fmo.clients.iter().find(|cl| {
                                        cl.callsign.eq_ignore_ascii_case(&callsign)
                                            || cl
                                                .callsign
                                                .split('-')
                                                .next()
                                                .unwrap_or("")
                                                .eq_ignore_ascii_case(&cs_base)
                                    })
                                };
                                let uid = if msg.side == "self" {
                                    self.fmo.uid
                                } else {
                                    matched_client.map(|cl| cl.uid).unwrap_or(0)
                                };
                                let bdg = if uid > 0 {
                                    format!("UID {uid}")
                                } else {
                                    String::new()
                                };
                                let mut det_parts: Vec<String> = Vec::new();
                                let geo_matches = self
                                    .fmo
                                    .active_speaker
                                    .split('-')
                                    .next()
                                    .unwrap_or("")
                                    .eq_ignore_ascii_case(&cs_base)
                                    || self
                                        .fmo
                                        .speaker_aprs_for
                                        .split('-')
                                        .next()
                                        .unwrap_or("")
                                        .eq_ignore_ascii_case(&cs_base);
                                if geo_matches && !self.fmo.speaker_geo_line.trim().is_empty() {
                                    det_parts.push(self.fmo.speaker_geo_line.trim().to_string());
                                }
                                if let Some(cl) = matched_client {
                                    if cl.freq > 0.0 {
                                        det_parts.push(format!("{:.4}MHz", cl.freq));
                                    }
                                    if !cl.rig.trim().is_empty() {
                                        det_parts.push(cl.rig.trim().to_string());
                                    }
                                    if !cl.ant.trim().is_empty() {
                                        let ant = cl.ant.trim();
                                        if ant.chars().all(|c| c.is_ascii_digit()) {
                                            det_parts.push(format!("天线:{ant}"));
                                        } else {
                                            det_parts.push(ant.to_string());
                                        }
                                    }
                                } else if geo_matches {
                                    if let Some(dev) = self.fmo.speaker_aprs_devices.iter().find(|d| {
                                        d.base_call.eq_ignore_ascii_case(&cs_base)
                                    }) {
                                        if dev.freq > 0.0 {
                                            det_parts.push(format!("{:.4}MHz", dev.freq));
                                        }
                                        if !dev.rig.trim().is_empty() {
                                            det_parts.push(dev.rig.trim().to_string());
                                        }
                                        if !dev.ant.trim().is_empty() {
                                            let ant = dev.ant.trim();
                                            if ant.chars().all(|c| c.is_ascii_digit()) {
                                                det_parts.push(format!("天线:{ant}"));
                                            } else {
                                                det_parts.push(ant.to_string());
                                            }
                                        }
                                    }
                                }
                                let det = if det_parts.is_empty() {
                                    if !self.fmo.server_host.trim().is_empty() {
                                        format!(
                                            "{}:{}",
                                            self.fmo.server_host.trim(),
                                            self.fmo.server_port
                                        )
                                    } else {
                                        String::new()
                                    }
                                } else {
                                    det_parts.join(" · ")
                                };
                                (srv_name, bdg, cd, det)
                            }
                            "WALL" => {
                                let matched_room = self
                                    .monitor
                                    .rooms
                                    .iter()
                                    .find(|r| {
                                        r.speaker_text()
                                            .to_ascii_uppercase()
                                            .contains(&callsign.to_ascii_uppercase())
                                    })
                                    .or_else(|| {
                                        self.monitor.rooms.iter().find(|r| {
                                            self.monitor.subscribed_keys.contains(&r.room_key)
                                                && r.active
                                        })
                                    });
                                if let Some(r) = matched_room {
                                    (
                                        if r.room_name.trim().is_empty() {
                                            self.monitor.server_host.clone()
                                        } else {
                                            r.room_name.trim().to_string()
                                        },
                                        if r.room_id != 0 {
                                            format!("#{}", r.room_id)
                                        } else {
                                            String::new()
                                        },
                                        "OPUS".to_string(),
                                        r.server_name.trim().to_string(),
                                    )
                                } else {
                                    (
                                        self.monitor.server_host.clone(),
                                        String::new(),
                                        "OPUS".to_string(),
                                        String::new(),
                                    )
                                }
                            }
                            _ => (String::new(), String::new(), "AMBE+".to_string(), String::new()),
                        };
                        let (jitter_ms, packet_loss) = if proto == "DMR" && msg.side != "self" {
                            (self.dmr_snapshot.jitter_ms, self.dmr_snapshot.packet_loss)
                        } else {
                            (0, 0.0)
                        };
                        let item = nrl_core::recordings::RecordingItem {
                            id: item_id.clone(),
                            protocol: proto.clone(),
                            side: msg.side.clone(),
                            callsign,
                            date: chrono::Local::now().format("%Y-%m-%d").to_string(),
                            time: msg.time.clone(),
                            duration_sec: msg.duration.unwrap_or(0.0),
                            file_path: fp_str,
                            size_bytes,
                            waveform: msg.waveform.clone().unwrap_or_default(),
                            channel,
                            badge,
                            codec,
                            detail,
                            jitter_ms,
                            packet_loss,
                        };
                        if has_file {
                            let save_path = self.config.voice_save_path.clone();
                            let item_for_meta = item.clone();
                            self.rt.spawn_blocking(move || {
                                nrl_core::recordings::save_recording_meta(
                                    &save_path,
                                    &item_for_meta,
                                );
                            });
                        }
                        if !self.recordings.iter().any(|r| r.id == item_id) {
                            self.recordings.insert(0, item);
                            self.recordings.truncate(250);
                        }
                    } else {
                        let meta_upper = msg.meta.to_ascii_uppercase();
                        if !msg.text.trim().is_empty()
                            && !meta_upper.starts_with("FMO-")
                            && !meta_upper.starts_with("DMR-")
                            && !meta_upper.starts_with("WALL-")
                        {
                            self.chat_messages.push(msg);
                            if self.chat_messages.len() > 60 {
                                let excess = self.chat_messages.len() - 60;
                                self.chat_messages.drain(0..excess);
                            }
                        }
                    }
                }
            }
            "runtime://config" => {
                if let Ok(cfg) = serde_json::from_value::<RuntimeConfig>(payload) {
                    self.config = cfg;
                }
            }
            "runtime://rigctld-state" => {
                if let Ok(st) = serde_json::from_value::<nrl_core::models::RigctldSnapshot>(payload)
                {
                    if st.frequency_hz > 0 && st.frequency_hz != self.rig.frequency_hz {
                        self.rig.frequency_hz = st.frequency_hz;
                    }
                    if !st.mode.is_empty() && st.mode != self.rig.mode {
                        let mapped = match st.mode.as_str() {
                            "PKTUSB" | "USB-D" => "USB",
                            "PKTLSB" | "LSB-D" => "LSB",
                            other => other,
                        };
                        if matches!(mapped, "LSB" | "USB" | "AM" | "CW" | "RTTY" | "FM") {
                            self.rig.mode = mapped.to_string();
                        }
                    }
                    self.rigctld = st;
                }
            }
            "runtime://remote-ctrl" => {
                if let Ok(st) = serde_json::from_value::<nrl_core::models::RemoteCtrlLines>(payload)
                {
                    self.remote_ctrl = st;
                }
            }
            "runtime://remote-tcp-targets" => {
                if let Ok(list) =
                    serde_json::from_value::<Vec<nrl_core::models::RemoteTcpTarget>>(payload)
                {
                    self.remote_tcp_targets = list;
                }
            }
            "runtime://rotctld-state" => {
                if let Ok(st) = serde_json::from_value::<nrl_core::models::RotatorSnapshot>(payload)
                {
                    self.rotator = st;
                }
            }
            "runtime://cw-state" => {
                if let Ok(snap) = serde_json::from_value::<nrl_core::models::CwKeyerSnapshot>(payload)
                {
                    self.cw = snap;
                }
            }
            "runtime://switch-reply" => {
                if let Some(s) = payload.as_str() {
                    self.last_switch_reply = s.to_string();
                }
            }
            "runtime://serial-tunnel" => {
                if let Ok(st) = serde_json::from_value::<SerialTunnelSnapshot>(payload) {
                    if st.rx_bytes > self.serial_tunnel.rx_bytes {
                        self.serial.rx_pulse_ticks = 6;
                    }
                    if st.tx_bytes > self.serial_tunnel.tx_bytes {
                        self.serial.tx_pulse_ticks = 6;
                    }
                    self.serial_tunnel = st;
                }
            }
            "runtime://serial-frame" => {
                if !self.serial.paused {
                    let dir = payload
                        .get("dir")
                        .and_then(|v| v.as_str())
                        .unwrap_or("rx_net")
                        .to_string();
                    let bytes: Vec<u8> = payload
                        .get("bytes")
                        .and_then(|v| v.as_array())
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|x| x.as_u64().map(|b| b as u8))
                                .collect()
                        })
                        .unwrap_or_default();
                    if !bytes.is_empty() {
                        if dir == "tx_net" {
                            self.serial.rx_pulse_ticks = 6;
                        } else {
                            self.serial.tx_pulse_ticks = 6;
                        }
                        self.serial.frames.insert(
                            0,
                            SerialFrameEntry {
                                time: chrono::Local::now().format("%H:%M:%S%.3f").to_string(),
                                dir,
                                bytes,
                            },
                        );
                        self.serial.frames.truncate(200);
                    }
                }
            }
            "dmr://snapshot" => {
                if let Ok(snap) = serde_json::from_value::<DmrStateSnapshot>(payload) {
                    self.dmr_snapshot = snap;
                    self.ptt_optimistic_tx = None;
                }
            }
            "dmr://audio-state" => {
                let slot = payload.get("slot").and_then(|v| v.as_u64()).unwrap_or(0) as u8;
                let rx_level = payload
                    .get("rxLevel")
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0) as f32;
                let tx_level = payload
                    .get("txLevel")
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0) as f32;
                let rx_spec: Vec<f32> = payload
                    .get("rxSpectrum")
                    .and_then(|v| v.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|x| x.as_f64().map(|n| n as f32))
                            .collect()
                    })
                    .unwrap_or_default();
                let tx_spec: Vec<f32> = payload
                    .get("txSpectrum")
                    .and_then(|v| v.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|x| x.as_f64().map(|n| n as f32))
                            .collect()
                    })
                    .unwrap_or_default();
                self.dmr_rx_level = rx_level;
                self.dmr_tx_level = tx_level;
                self.dmr_rx_peak = self.dmr_rx_peak.max(rx_level);
                self.dmr_tx_peak = self.dmr_tx_peak.max(tx_level);
                if slot == 1 {
                    self.dmr_rx_slot1 = rx_level;
                } else if slot == 2 {
                    self.dmr_rx_slot2 = rx_level;
                }
                if tx_level > 0.005 {
                    self.dmr_audio_hold_s = 0.22;
                    self.dmr_spectrum.set_target(&tx_spec, tx_level);
                } else if rx_level > 0.005 {
                    self.dmr_audio_hold_s = 0.22;
                    self.dmr_spectrum.set_target(&rx_spec, rx_level);
                } else {
                    self.dmr_audio_hold_s = 0.0;
                    self.dmr_spectrum.clear_target();
                }
            }
            "dmr://levels" => {
                if let Some(s1) = payload.get("slot1").and_then(|v| v.as_f64()) {
                    self.dmr_rx_slot1 = s1 as f32;
                }
                if let Some(s2) = payload.get("slot2").and_then(|v| v.as_f64()) {
                    self.dmr_rx_slot2 = s2 as f32;
                }
                if let Some(tx) = payload.get("tx").and_then(|v| v.as_f64()) {
                    self.dmr_tx_level = tx as f32;
                }
            }
            "fmo://audio-state" => {
                apply_fmo_stats_json(&mut self.fmo, &payload);
                self.fmo_rx_peak = self.fmo_rx_peak.max(self.fmo.rx_level);
                self.fmo_tx_peak = self.fmo_tx_peak.max(self.fmo.tx_level);
                if self.fmo.tx_level > 0.005 {
                    self.fmo_audio_hold_s = 0.45;
                    let spec: Vec<f32> = payload
                        .get("txSpectrum")
                        .and_then(|v| v.as_array())
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|x| x.as_f64().map(|n| n as f32))
                                .collect()
                        })
                        .unwrap_or_default();
                    let target_spec = if spec.is_empty() {
                        &self.fmo.rx_spectrum
                    } else {
                        &spec
                    };
                    self.fmo_spectrum.set_target(target_spec, self.fmo.tx_level);
                } else if self.fmo.rx_level > 0.005 || !self.fmo.active_speaker.trim().is_empty() {
                    self.fmo_audio_hold_s = 0.45;
                    self.fmo_spectrum
                        .set_target(&self.fmo.rx_spectrum, self.fmo.rx_level);
                }
            }
            "fmo://event" => {
                apply_fmo_event(&mut self.fmo, &payload);
                if self.fmo.mqtt_state != "connected" {
                    self.fmo.rx_level = 0.0;
                    self.fmo.tx_level = 0.0;
                    self.fmo.active_speaker.clear();
                    self.fmo.speaker_geo_line.clear();
                    self.fmo.rx_codec.clear();
                    self.fmo_audio_hold_s = 0.0;
                    self.fmo_spectrum.clear_target();
                } else {
                    self.fmo_rx_peak = self.fmo_rx_peak.max(self.fmo.rx_level);
                    self.fmo_tx_peak = self.fmo_tx_peak.max(self.fmo.tx_level);
                    let lvl = self.fmo.rx_level.max(self.fmo.tx_level);
                    if lvl > 0.005 {
                        self.fmo_spectrum.set_target(&self.fmo.rx_spectrum, lvl);
                    }
                }
            }
            _ => {}
        }
    }

    /// Advances all spectrum smoothers & peak meters using real wall-clock delta time.
    /// Safe to call from multiple windows on the same VSync tick (deduped below 1ms).
    pub fn step_spectrum_vsync(&mut self) -> bool {
        let now = std::time::Instant::now();
        let raw_dt = now.duration_since(self.last_spectrum_frame_at).as_secs_f32();
        if raw_dt < 0.001 {
            return false;
        }
        self.last_spectrum_frame_at = now;
        let dt = raw_dt.min(0.1);

        let peak_decay = 0.25 * dt;
        let slot_decay = 0.75 * dt;
        let level_decay = 2.5 * dt;

        self.nrl_rx_peak = (self.nrl_rx_peak - peak_decay).max(self.nrl_snapshot.rx_level);
        self.nrl_tx_peak = (self.nrl_tx_peak - peak_decay).max(self.nrl_snapshot.tx_level);
        if self.fmo_audio_hold_s > 0.0 {
            self.fmo_audio_hold_s = (self.fmo_audio_hold_s - dt).max(0.0);
        } else {
            self.fmo.rx_level = (self.fmo.rx_level - level_decay).max(0.0);
            if !self.is_mode_tx(AppMode::Fmo) {
                self.fmo.tx_level = (self.fmo.tx_level - level_decay).max(0.0);
            }
            if self.fmo.rx_level <= 0.005 && !self.fmo.active_speaker.is_empty() {
                self.fmo.active_speaker.clear();
                self.fmo.speaker_geo_line.clear();
            }
        }
        self.fmo_rx_peak = (self.fmo_rx_peak - peak_decay).max(self.fmo.rx_level);
        self.fmo_tx_peak = (self.fmo_tx_peak - peak_decay).max(self.fmo.tx_level);
        self.dmr_rx_slot1 = (self.dmr_rx_slot1 - slot_decay).max(0.0);
        self.dmr_rx_slot2 = (self.dmr_rx_slot2 - slot_decay).max(0.0);

        if self.dmr_audio_hold_s > 0.0 {
            self.dmr_audio_hold_s = (self.dmr_audio_hold_s - dt).max(0.0);
        } else {
            self.dmr_rx_level = (self.dmr_rx_level - level_decay).max(0.0);
            if !(self.nrl_snapshot.is_transmitting && self.nrl_snapshot.tx_protocol == "dmr") {
                self.dmr_tx_level = (self.dmr_tx_level - level_decay).max(0.0);
            }
        }
        self.dmr_rx_peak = (self.dmr_rx_peak - peak_decay).max(self.dmr_rx_level);
        self.dmr_tx_peak = (self.dmr_tx_peak - peak_decay).max(self.dmr_tx_level);

        if self.nrl_snapshot.rx_level <= 0.005 && self.nrl_snapshot.tx_level <= 0.005 {
            self.nrl_spectrum.clear_target();
        }
        self.nrl_spectrum.step_dt(dt);
        if self.fmo.rx_level <= 0.005 && self.fmo.tx_level <= 0.005 {
            self.fmo_spectrum.clear_target();
        }
        self.fmo_spectrum.step_dt(dt);
        if self.dmr_rx_level <= 0.005 && self.dmr_tx_level <= 0.005 {
            self.dmr_spectrum.clear_target();
        }
        self.dmr_spectrum.step_dt(dt);

        if self.monitor.audio_pulse_s > 0.0 {
            self.monitor.audio_pulse_s = (self.monitor.audio_pulse_s - dt).max(0.0);
        } else {
            self.monitor.rx_level = (self.monitor.rx_level - level_decay).max(0.0);
        }
        self.monitor.rx_peak = (self.monitor.rx_peak - peak_decay).max(self.monitor.rx_level);
        if self.monitor.rx_level <= 0.005 {
            self.monitor.spectrum.clear_target();
        }
        self.monitor.spectrum.step_dt(dt);
        true
    }

    /// Low-frequency (10Hz) background housekeeping decoupled from display VSync.
    pub fn housekeeping_tick(&mut self) {
        if let Some(exp) = self.toast_expires_at {
            if std::time::Instant::now() >= exp {
                self.toast = None;
                self.toast_expires_at = None;
            }
        }
        self.anim_tick = self.anim_tick.wrapping_add(1);
        self.monitor.slot_tick_counter = self.monitor.slot_tick_counter.wrapping_add(1);
        if self.monitor.slot_tick_counter >= 10 {
            self.monitor.slot_tick_counter = 0;
            if !self.monitor.rooms.is_empty() {
                self.reconcile_monitor_slots();
            }
        }
        if self.serial.rx_pulse_ticks > 0 {
            self.serial.rx_pulse_ticks -= 1;
        }
        if self.serial.tx_pulse_ticks > 0 {
            self.serial.tx_pulse_ticks -= 1;
        }
        self.serial.rate_tick_counter = self.serial.rate_tick_counter.wrapping_add(1);
        if self.serial.rate_tick_counter >= 10 {
            self.serial.rate_tick_counter = 0;
            let cur_rx = self.serial_tunnel.rx_bytes;
            let cur_tx = self.serial_tunnel.tx_bytes;
            self.serial.rx_bps = cur_rx.saturating_sub(self.serial.last_rx_bytes);
            self.serial.tx_bps = cur_tx.saturating_sub(self.serial.last_tx_bytes);
            self.serial.last_rx_bytes = cur_rx;
            self.serial.last_tx_bytes = cur_tx;
        }
        if self.rig.demo_mode && self.active_mode == AppMode::Rig {
            let phase = self.anim_tick as f32 * 0.24;
            if self.rig.tx_active {
                self.rig.tx_power_pct = ((self.rig.rf_power as f32) * (0.86 + phase.sin() * 0.08)).clamp(5.0, 100.0) as u32;
                self.rig.swr = 1.25 + (phase * 0.7).sin().abs() * 0.18;
                self.rig.alc_pct = (28.0 + phase.cos() * 14.0).clamp(0.0, 100.0) as u32;
                self.rig.s_meter = 0.08;
            } else {
                self.rig.tx_power_pct = 0;
                self.rig.alc_pct = 0;
                self.rig.swr = 1.0;
                let wave = 0.34 + (phase * 0.6).sin() * 0.09 + (phase * 1.4).cos() * 0.05;
                self.rig.s_meter = if self.rig.sql_open { wave.clamp(0.08, 0.92) } else { 0.04 };
            }
        }
        // Fallback decay when all windows are minimized/hidden and VSync stops firing
        if self.last_spectrum_frame_at.elapsed().as_secs_f32() >= 0.12 {
            let _ = self.step_spectrum_vsync();
        }
    }

    pub fn any_modal_open(&self) -> bool {
        self.show_login_modal
            || self.show_settings_modal
            || self.show_theme_modal
            || self.show_about_modal
    }

    pub fn on_ptt_mouse_down(&mut self, proto: &'static str, cx: &mut Context<Self>) {
        if self.any_modal_open() {
            return;
        }
        let currently_tx = self.is_mode_tx(self.active_mode);
        if let Some(target) = self.ptt_gesture.on_down(currently_tx) {
            self.set_tx_proto(proto, target, cx);
        }
    }

    pub fn on_ptt_mouse_up(&mut self, proto: &'static str, cx: &mut Context<Self>) {
        if let Some(target) = self.ptt_gesture.on_up() {
            self.set_tx_proto(proto, target, cx);
        }
    }

    pub fn rig_pot_value(&self, kind: RigPotKind) -> u32 {
        match kind {
            RigPotKind::RfPower => self.rig.rf_power,
            RigPotKind::AfGain => self.rig.af_gain,
            RigPotKind::RfGain => self.rig.rf_gain,
            RigPotKind::Sql => self.rig.sql,
            RigPotKind::MicGain => self.rig.mic_gain,
            RigPotKind::NrLevel => self.rig.nr_level,
        }
    }

    pub fn rig_push_hex_log(&mut self, dir: &str, text: String) {
        let ts = chrono::Local::now().format("%H:%M:%S").to_string();
        self.rig.hex_logs.push((ts, dir.to_string(), text));
        if self.rig.hex_logs.len() > 80 {
            let extra = self.rig.hex_logs.len() - 80;
            self.rig.hex_logs.drain(0..extra);
        }
    }

    fn send_rig_civ(&mut self, cmd_bytes: Vec<u8>, cx: &mut Context<Self>) {
        let profile = &RIG_CATALOG[self.rig.profile_idx.min(RIG_CATALOG.len() - 1)];
        let hex_str = cmd_bytes
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect::<Vec<_>>()
            .join(" ");
        self.rig_push_hex_log("TX", hex_str);
        if !self.rig.demo_mode && !profile.is_yaesu {
            let rt = self.rt.clone();
            let runtime = self.runtime.clone();
            cx.spawn(async move |_, _| {
                let _ = rt
                    .spawn(async move { runtime.send_serial_tunnel_bytes(cmd_bytes).await })
                    .await;
            })
            .detach();
        }
    }

    fn civ_frame(&self, cmd: u8, sub: Option<u8>, data: &[u8]) -> Vec<u8> {
        let addr = RIG_CATALOG[self.rig.profile_idx.min(RIG_CATALOG.len() - 1)].civ_addr;
        let mut frame = vec![0xFE, 0xFE, addr, 0xE0, cmd];
        if let Some(s) = sub {
            frame.push(s);
        }
        frame.extend_from_slice(data);
        frame.push(0xFD);
        frame
    }

    pub fn rig_step_freq(&mut self, delta_steps: i32, cx: &mut Context<Self>) {
        if self.rig.dial_locked || delta_steps == 0 {
            return;
        }
        let step_hz = RIG_VFO_STEPS[self.rig.step_index.min(RIG_VFO_STEPS.len() - 1)].1;
        let next = (self.rig.frequency_hz as i64 + delta_steps as i64 * step_hz)
            .clamp(30_000, 470_000_000) as u64;
        self.rig.frequency_hz = next;
        self.rig.dial_angle_deg += delta_steps as f32 * 12.0;
        let bcd = encode_civ_freq_bcd(next);
        let frame = self.civ_frame(0x05, None, &bcd);
        self.send_rig_civ(frame, cx);
        cx.notify();
    }

    pub fn rig_set_freq(&mut self, hz: u64, cx: &mut Context<Self>) {
        let clamped = hz.clamp(30_000, 470_000_000);
        self.rig.frequency_hz = clamped;
        let bcd = encode_civ_freq_bcd(clamped);
        let frame = self.civ_frame(0x05, None, &bcd);
        self.send_rig_civ(frame, cx);
        self.sync_rigctld_state();
        cx.notify();
    }

    pub fn rig_set_mode(&mut self, mode: &str, cx: &mut Context<Self>) {
        self.rig.mode = mode.to_string();
        let code = match mode {
            "LSB" => 0x00,
            "USB" => 0x01,
            "AM" => 0x02,
            "CW" => 0x03,
            "RTTY" => 0x04,
            "FM" => 0x05,
            _ => 0x01,
        };
        let frame = self.civ_frame(0x06, None, &[code, self.rig.filter_idx]);
        self.send_rig_civ(frame, cx);
        self.sync_rigctld_state();
        cx.notify();
    }

    fn sync_rigctld_state(&self) {
        let rt = self.rt.clone();
        let runtime = self.runtime.clone();
        let freq = self.rig.frequency_hz;
        let mode = self.rig.mode.clone();
        let s_meter = self.rig.s_meter;
        let profile = &RIG_CATALOG[self.rig.profile_idx.min(RIG_CATALOG.len() - 1)];
        let civ = profile.civ_addr;
        let is_yaesu = profile.is_yaesu;
        rt.spawn(async move {
            runtime
                .sync_rigctld_from_ui(freq, &mode, s_meter, civ, is_yaesu)
                .await;
        });
    }

    pub fn rig_set_pot(&mut self, kind: RigPotKind, pct: u32, cx: &mut Context<Self>) {
        let clamped = pct.min(100);
        let sub = match kind {
            RigPotKind::RfPower => { self.rig.rf_power = clamped; 0x0A }
            RigPotKind::AfGain => { self.rig.af_gain = clamped; 0x01 }
            RigPotKind::RfGain => { self.rig.rf_gain = clamped; 0x02 }
            RigPotKind::Sql => { self.rig.sql = clamped; 0x03 }
            RigPotKind::MicGain => { self.rig.mic_gain = clamped; 0x0B }
            RigPotKind::NrLevel => { self.rig.nr_level = clamped; 0x06 }
        };
        let raw = ((clamped as f32 / 100.0) * 255.0).round() as u16;
        let hi = (((raw / 100) % 10) as u8) & 0x0F;
        let lo = ((((raw / 10) % 10) << 4) | (raw % 10)) as u8;
        let frame = self.civ_frame(0x14, Some(sub), &[hi, lo]);
        self.send_rig_civ(frame, cx);
        cx.notify();
    }

    pub fn rig_toggle(&mut self, name: &'static str, cx: &mut Context<Self>) {
        match name {
            "PRE" => {
                self.rig.preamp = (self.rig.preamp + 1) % 3;
                let frame = self.civ_frame(0x16, Some(0x02), &[self.rig.preamp]);
                self.send_rig_civ(frame, cx);
            }
            "ATT" => {
                self.rig.att = if self.rig.att == 0 { 1 } else { 0 };
                let frame = self.civ_frame(0x11, None, &[if self.rig.att == 0 { 0x00 } else { 0x20 }]);
                self.send_rig_civ(frame, cx);
            }
            "AGC" => {
                self.rig.agc = (self.rig.agc % 3) + 1;
                let frame = self.civ_frame(0x16, Some(0x12), &[self.rig.agc]);
                self.send_rig_civ(frame, cx);
            }
            "NB" => {
                self.rig.nb = !self.rig.nb;
                let frame = self.civ_frame(0x16, Some(0x22), &[u8::from(self.rig.nb)]);
                self.send_rig_civ(frame, cx);
            }
            "NR" => {
                self.rig.nr = !self.rig.nr;
                let frame = self.civ_frame(0x16, Some(0x40), &[u8::from(self.rig.nr)]);
                self.send_rig_civ(frame, cx);
            }
            "ANF" => {
                self.rig.anf = !self.rig.anf;
                let frame = self.civ_frame(0x16, Some(0x41), &[u8::from(self.rig.anf)]);
                self.send_rig_civ(frame, cx);
            }
            "COMP" => {
                self.rig.comp = !self.rig.comp;
                let frame = self.civ_frame(0x16, Some(0x44), &[u8::from(self.rig.comp)]);
                self.send_rig_civ(frame, cx);
            }
            "VOX" => {
                self.rig.vox = !self.rig.vox;
                let frame = self.civ_frame(0x16, Some(0x46), &[u8::from(self.rig.vox)]);
                self.send_rig_civ(frame, cx);
            }
            "BK_IN" => {
                self.rig.bk_in = !self.rig.bk_in;
                let frame = self.civ_frame(0x16, Some(0x47), &[u8::from(self.rig.bk_in)]);
                self.send_rig_civ(frame, cx);
            }
            "ATU" => {
                self.rig.tuner = !self.rig.tuner;
                let frame = self.civ_frame(0x1C, Some(0x01), &[u8::from(self.rig.tuner)]);
                self.send_rig_civ(frame, cx);
            }
            "TUNE" => {
                self.rig.tuning = !self.rig.tuning;
                let frame = self.civ_frame(0x1C, Some(0x01), &[2]);
                self.send_rig_civ(frame, cx);
            }
            "DATA" => {
                self.rig.data_mode = !self.rig.data_mode;
                let frame = self.civ_frame(0x1A, Some(0x06), &[u8::from(self.rig.data_mode), self.rig.filter_idx]);
                self.send_rig_civ(frame, cx);
            }
            "SPLIT" => {
                self.rig.split_on = !self.rig.split_on;
                let frame = self.civ_frame(0x0F, None, &[u8::from(self.rig.split_on)]);
                self.send_rig_civ(frame, cx);
            }
            "SWAP" => {
                std::mem::swap(&mut self.rig.frequency_hz, &mut self.rig.vfo_b_hz);
                std::mem::swap(&mut self.rig.mode, &mut self.rig.vfo_b_mode);
                let frame = self.civ_frame(0x07, None, &[0xB0]);
                self.send_rig_civ(frame, cx);
            }
            "EQ" => {
                self.rig.vfo_b_hz = self.rig.frequency_hz;
                self.rig.vfo_b_mode = self.rig.mode.clone();
                let frame = self.civ_frame(0x07, None, &[0xA0]);
                self.send_rig_civ(frame, cx);
            }
            "PWR_ON" => {
                self.rig.rig_power_on = true;
                let profile = &RIG_CATALOG[self.rig.profile_idx.min(RIG_CATALOG.len() - 1)];
                let is_yaesu = profile.is_yaesu;
                let addr = profile.civ_addr;
                let model = profile.model;
                if is_yaesu {
                    self.rig_push_hex_log("TX", "PS1; (×2 Yaesu wakeup)".into());
                    if !self.rig.demo_mode {
                        let rt = self.rt.clone();
                        let runtime = self.runtime.clone();
                        cx.spawn(async move |_, _| {
                            let _ = rt
                                .spawn(async move {
                                    let _ = runtime.send_serial_tunnel_bytes(b"PS1;".to_vec()).await;
                                    tokio::time::sleep(std::time::Duration::from_millis(1200)).await;
                                    let _ = runtime.send_serial_tunnel_bytes(b"PS1;".to_vec()).await;
                                })
                                .await;
                        })
                        .detach();
                    }
                } else {
                    let mut frame = vec![0xFEu8; 32];
                    frame.extend_from_slice(&self.civ_frame(0x18, None, &[0x01]));
                    self.rig_push_hex_log(
                        "TX",
                        format!("FE×32 + FE FE {addr:02X} E0 18 01 FD"),
                    );
                    if !self.rig.demo_mode {
                        let rt = self.rt.clone();
                        let runtime = self.runtime.clone();
                        cx.spawn(async move |_, _| {
                            let _ = rt
                                .spawn(async move { runtime.send_serial_tunnel_bytes(frame).await })
                                .await;
                        })
                        .detach();
                    }
                }
                let msg = if self.zh() {
                    format!("已发送 {model} 开机指令")
                } else {
                    format!("Sent power-on command to {model}")
                };
                self.set_toast(msg, false, cx);
            }
            "PWR_OFF" => {
                self.rig.rig_power_on = false;
                let profile = &RIG_CATALOG[self.rig.profile_idx.min(RIG_CATALOG.len() - 1)];
                let is_yaesu = profile.is_yaesu;
                let model = profile.model;
                if is_yaesu {
                    self.rig_push_hex_log("TX", "PS0; (Yaesu power off)".into());
                    if !self.rig.demo_mode {
                        let rt = self.rt.clone();
                        let runtime = self.runtime.clone();
                        cx.spawn(async move |_, _| {
                            let _ = rt
                                .spawn(async move { runtime.send_serial_tunnel_bytes(b"PS0;".to_vec()).await })
                                .await;
                        })
                        .detach();
                    }
                } else {
                    let frame = self.civ_frame(0x18, None, &[0x00]);
                    self.send_rig_civ(frame, cx);
                }
                let msg = if self.zh() {
                    format!("已发送 {model} 关机指令")
                } else {
                    format!("Sent power-off command to {model}")
                };
                self.set_toast(msg, false, cx);
            }
            _ => {}
        }
        cx.notify();
    }

    pub fn rig_select_profile(&mut self, idx: usize, cx: &mut Context<Self>) {
        let clamped = idx.min(RIG_CATALOG.len() - 1);
        self.rig.profile_idx = clamped;
        self.rig.frequency_hz = RIG_CATALOG[clamped].default_freq_hz;
        self.rig.dropdown_open = false;
        let p = &RIG_CATALOG[clamped];
        self.rig_push_hex_log(
            "SYS",
            format!("已切换机型: {} {} (0x{:02X})", p.brand, p.model, p.civ_addr),
        );
        cx.notify();
    }

    pub fn rig_handle_mouse_move(&mut self, pos: gpui_kit::Point<gpui_kit::Pixels>, cx: &mut Context<Self>) {
        match self.rig.drag {
            RigDragMode::None => {}
            RigDragMode::Pot { kind, start_y, base_pct } => {
                let dy = start_y - f32::from(pos.y);
                let next = (base_pct as f32 + dy * 0.7).round().clamp(0.0, 100.0) as u32;
                if next != self.rig_pot_value(kind) {
                    self.rig_set_pot(kind, next, cx);
                }
            }
            RigDragMode::VfoDial { center, prev_angle, mut accum_deg, prev_x } => {
                let cur_x = f32::from(pos.x);
                let dx = cur_x - prev_x;
                self.rig.dial_angle_deg += dx * 1.1;
                accum_deg += dx * 1.1;
                let steps = (accum_deg / 14.0).trunc() as i32;
                if steps != 0 {
                    accum_deg -= steps as f32 * 14.0;
                    self.rig.drag = RigDragMode::VfoDial {
                        center,
                        prev_angle,
                        accum_deg,
                        prev_x: cur_x,
                    };
                    self.rig_step_freq(steps, cx);
                } else {
                    self.rig.drag = RigDragMode::VfoDial {
                        center,
                        prev_angle,
                        accum_deg,
                        prev_x: cur_x,
                    };
                    cx.notify();
                }
            }
        }
    }

    pub fn rig_end_drag(&mut self) {
        self.rig.drag = RigDragMode::None;
    }

    pub fn server_auth_for(&self, host: &str) -> Option<&NrlServerAuth> {
        let key = norm_server_host(host);
        if key.is_empty() {
            return None;
        }
        self.nrl_server_auths.get(&key)
    }

    pub fn server_has_token(&self, host: &str) -> bool {
        let key = norm_server_host(host);
        if key.is_empty() {
            return false;
        }
        if key == norm_server_host(&self.config.server)
            && self.platform_logged_in
            && !self.platform_token.trim().is_empty()
        {
            return true;
        }
        self.nrl_server_auths
            .get(&key)
            .map(|a| !a.token.trim().is_empty())
            .unwrap_or(false)
    }

    pub fn server_has_saved_account(&self, host: &str) -> bool {
        let key = norm_server_host(host);
        if key.is_empty() {
            return false;
        }
        self.nrl_server_auths
            .get(&key)
            .map(|a| !a.username.trim().is_empty() && !a.password.is_empty())
            .unwrap_or(false)
    }

    pub fn open_login_modal(&mut self, cx: &mut Context<Self>) {
        self.show_login_modal = true;
        self.show_settings_modal = false;
        self.login_error.clear();
        self.login_modal_prefill_dirty = true;
        if let Some(auth) = self.server_auth_for(&self.config.server) {
            let has_pat = auth.token.trim().starts_with("hamid_pat_");
            let has_pw = !auth.username.trim().is_empty() || !auth.password.is_empty();
            if auth.auth_kind == "hamptt" {
                self.nrl_login_method = NrlLoginMethod::Hamptt;
            } else if has_pat && !has_pw {
                self.nrl_login_method = NrlLoginMethod::Token;
            } else if has_pw {
                self.nrl_login_method = NrlLoginMethod::Local;
            } else {
                self.nrl_login_method = NrlLoginMethod::Hamptt;
            }
        }
        cx.notify();
    }

    pub fn open_login_for_server(&mut self, server: PlatformServer, cx: &mut Context<Self>) {
        if norm_server_host(&self.config.server) != norm_server_host(&server.host) {
            self.select_nrl_server(server, cx);
        }
        self.open_login_modal(cx);
    }

    pub fn bootstrap_async(&mut self, cx: &mut Context<Self>) {
        let rt = self.rt.clone();
        let runtime = self.runtime.clone();
        let cfg = self.config.clone();
        let active_key = norm_server_host(&cfg.server);
        let saved_for_active = self.nrl_server_auths.get(&active_key).cloned();
        let (api_base, auth_token, saved_server, saved_group, saved_user, saved_pass, saved_kind) =
            if let Some(ref a) = saved_for_active {
                if !a.token.trim().is_empty() || (!a.username.is_empty() && !a.password.is_empty()) {
                    (
                        a.api_base.clone(),
                        a.token.clone(),
                        cfg.server.clone(),
                        if a.current_group_id != 0 {
                            a.current_group_id
                        } else {
                            cfg.current_group_id
                        },
                        a.username.clone(),
                        a.password.clone(),
                        a.auth_kind.clone(),
                    )
                } else {
                    (
                        cfg.api_base.clone(),
                        cfg.auth_token.clone(),
                        if !cfg.auth_server.is_empty() {
                            cfg.auth_server.clone()
                        } else {
                            cfg.server.clone()
                        },
                        cfg.current_group_id,
                        cfg.login_username.clone(),
                        String::new(),
                        String::new(),
                    )
                }
            } else {
                (
                    cfg.api_base.clone(),
                    cfg.auth_token.clone(),
                    if !cfg.auth_server.is_empty() {
                        cfg.auth_server.clone()
                    } else {
                        cfg.server.clone()
                    },
                    cfg.current_group_id,
                    cfg.login_username.clone(),
                    String::new(),
                    String::new(),
                )
            };

        cx.spawn(async move |this, cx| {
            // Load NRL server list
            let servers_res = rt.spawn(async { platform::fetch_platform_servers().await }).await;
            if let Ok(Ok(servers)) = servers_res {
                let restore_srv = servers
                    .iter()
                    .find(|s| s.host.eq_ignore_ascii_case(&saved_server))
                    .cloned()
                    .or_else(|| servers.first().cloned());
                let _ = this.update(cx, |s, cx| {
                    s.platform_servers = servers;
                    cx.notify();
                });

                // Restore platform session if saved token or saved password exists
                if let Some(srv) = restore_srv {
                    let target_host = srv.host.clone();
                    let has_tok = !auth_token.trim().is_empty();
                    let has_pw = !saved_user.trim().is_empty() && !saved_pass.is_empty();
                    if has_tok || has_pw {
                        let boot = rt
                            .spawn(async move {
                                let mut res: Result<platform::LoginBootstrap, String> =
                                    Err("no credentials".into());
                                if has_tok {
                                    if !api_base.is_empty() {
                                        res = platform::restore_session(
                                            api_base,
                                            auth_token.clone(),
                                            srv.clone(),
                                            saved_group,
                                        )
                                        .await;
                                    } else if auth_token.trim().starts_with("hamid_pat_") {
                                        res = platform::login_with_token(
                                            srv.clone(),
                                            auth_token.clone(),
                                        )
                                        .await;
                                    }
                                }
                                if res.is_err() && has_pw {
                                    if saved_kind == "hamptt" {
                                        res = platform::login_with_hamptt(
                                            srv,
                                            saved_user,
                                            saved_pass,
                                        )
                                        .await;
                                    } else {
                                        res = platform::login(srv, saved_user, saved_pass).await;
                                    }
                                }
                                res
                            })
                            .await;
                        if let Ok(Ok(b)) = boot {
                            let _ = this.update(cx, |s, cx| {
                                if norm_server_host(&s.config.server)
                                    != norm_server_host(&target_host)
                                {
                                    return;
                                }
                                s.platform_logged_in = true;
                                s.platform_api_base = b.api_base.clone();
                                s.platform_token = b.token.clone();
                                s.platform_user = Some(b.user.clone());
                                s.platform_groups = b.groups;
                                s.platform_current_group_id = b.current_group_id;
                                s.cache_nrl_devices(b.devices);
                                let key = norm_server_host(&b.server.host);
                                let entry = s.nrl_server_auths.entry(key).or_default();
                                entry.token = b.token;
                                entry.api_base = b.api_base;
                                entry.callsign = b.user.callsign;
                                entry.current_group_id = b.current_group_id;
                                save_nrl_server_auths(s.handle.config_dir(), &s.nrl_server_auths);
                                cx.notify();
                            });
                        }
                    }
                }
            }

            // Refresh FMO snapshot & start APRS if cert ready
            let fmo_snap = rt
                .spawn(async move {
                    if let Some(fmo) = runtime.fmo_state().await {
                        fmo.ensure_aprs_task();
                        fmo.start_identity_watchdog();
                        let snap = fmo.full_snapshot().await;
                        let favs = fmo.favorites_list().await;
                        let stats = fmo.stats_snapshot().await;
                        Some((snap, favs, stats))
                    } else {
                        None
                    }
                })
                .await;
            if let Ok(Some((snap, favs, stats))) = fmo_snap {
                let _ = this.update(cx, |s, cx| {
                    apply_fmo_snapshot_json(&mut s.fmo, &snap);
                    apply_fmo_stats_json(&mut s.fmo, &stats);
                    s.fmo.favorites = favs
                        .into_iter()
                        .filter_map(|v| serde_json::from_value(v).ok())
                        .collect();
                    cx.notify();
                });
            }
        })
        .detach();
    }

    // ------------------------------------------------------------------ Actions
    pub fn connect_nrl(&mut self, cx: &mut Context<Self>) {
        let rt = self.rt.clone();
        let runtime = self.runtime.clone();
        let cfg = self.config.clone();
        let own_cs = cfg.callsign.clone();
        let own_ssid = cfg.ssid;
        let gid = self.platform_current_group_id;
        self.ensure_nrl_device_loaded(&own_cs, own_ssid, cx);
        self.refresh_nrl_group_devices(gid, cx);
        cx.spawn(async move |this, cx| {
            let res = rt.spawn(async move { runtime.connect(cfg).await }).await;
            if let Ok(snap) = res {
                let _ = this.update(cx, |s, cx| {
                    s.nrl_snapshot = snap;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn disconnect_nrl(&mut self, cx: &mut Context<Self>) {
        let rt = self.rt.clone();
        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            let res = rt.spawn(async move { runtime.disconnect().await }).await;
            if let Ok(snap) = res {
                let _ = this.update(cx, |s, cx| {
                    s.nrl_snapshot = snap;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn toggle_nrl_monitor(&mut self, cx: &mut Context<Self>) {
        let rt = self.rt.clone();
        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            if let Ok(snap) = rt.spawn(async move { runtime.toggle_monitor().await }).await {
                let _ = this.update(cx, |s, cx| {
                    s.nrl_snapshot = snap;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn set_tx_proto(&mut self, proto: &'static str, enabled: bool, cx: &mut Context<Self>) {
        self.ptt_optimistic_tx = Some(enabled);
        self.local_ptt_active = enabled;
        if proto == "nrl" && self.active_mode == AppMode::Rig && self.rig.demo_mode {
            self.rig.tx_active = enabled;
            cx.notify();
            return;
        }
        cx.notify();
        let rt = self.rt.clone();
        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            if let Ok(snap) = rt
                .spawn(async move { runtime.set_transmit_proto(proto, enabled).await })
                .await
            {
                let _ = this.update(cx, |s, cx| {
                    s.nrl_snapshot = snap;
                    s.ptt_optimistic_tx = None;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn send_nrl_text(&mut self, text: String, cx: &mut Context<Self>) {
        let trimmed = text.trim().to_string();
        if trimmed.is_empty() {
            return;
        }
        let rt = self.rt.clone();
        let runtime = self.runtime.clone();
        let cfg = self.config.clone();
        cx.spawn(async move |this, cx| {
            if let Ok(snap) = rt
                .spawn(async move { runtime.send_text_message(&cfg, trimmed).await })
                .await
            {
                let _ = this.update(cx, |s, cx| {
                    s.nrl_snapshot = snap;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn is_mode_recording(&self, mode: AppMode) -> bool {
        match mode {
            AppMode::Nrl => self.config.record_nrl,
            AppMode::Monitor => self.config.record_wall,
            AppMode::Fmo => self.config.record_fmo,
            AppMode::Dmr => self.config.record_dmr,
            AppMode::Rig | AppMode::Serial => false,
        }
    }

    pub fn toggle_mode_recording(&mut self, mode: AppMode, cx: &mut Context<Self>) {
        let mut next = self.config.clone();
        let (label, enabled) = match mode {
            AppMode::Nrl => {
                next.record_nrl = !next.record_nrl;
                ("NRL", next.record_nrl)
            }
            AppMode::Monitor => {
                next.record_wall = !next.record_wall;
                (if self.zh() { "大屏" } else { "WALL" }, next.record_wall)
            }
            AppMode::Fmo => {
                next.record_fmo = !next.record_fmo;
                ("FMO", next.record_fmo)
            }
            AppMode::Dmr => {
                next.record_dmr = !next.record_dmr;
                ("DMR", next.record_dmr)
            }
            AppMode::Rig | AppMode::Serial => return,
        };
        if let Err(err) = nrl_core::config::save(&self.handle, &next) {
            self.set_toast(err, true, cx);
            return;
        }
        self.config = next.clone();
        let rt = self.rt.clone();
        let runtime = self.runtime.clone();
        rt.spawn(async move {
            runtime.set_config(next).await;
        });
        let msg = if self.zh() {
            format!(
                "{label} 通话录音已{}",
                if enabled { "开启" } else { "关闭" }
            )
        } else {
            format!(
                "{label} recording {}",
                if enabled { "enabled" } else { "disabled" }
            )
        };
        self.set_toast(msg, false, cx);
    }

    pub fn refresh_recordings(&mut self, cx: &mut Context<Self>) {
        let save_path = self.config.voice_save_path.clone();
        let rt = self.rt.clone();
        cx.spawn(async move |this, cx| {
            let items = rt
                .spawn_blocking(move || nrl_core::recordings::list_recordings(&save_path, 200))
                .await
                .unwrap_or_default();
            let _ = this.update(cx, |s, cx| {
                s.recordings = items;
                cx.notify();
            });
        })
        .detach();
    }

    pub fn stop_recording_playback(&mut self) {
        if let Some(cancel) = self.playing_recording_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.playing_recording_path = None;
    }

    pub fn play_or_stop_recording(&mut self, file_path: String, cx: &mut Context<Self>) {
        let was_same = self.playing_recording_path.as_deref() == Some(file_path.as_str());
        self.stop_recording_playback();
        if was_same {
            cx.notify();
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.playing_recording_cancel = Some(cancel.clone());
        self.playing_recording_path = Some(file_path.clone());
        cx.notify();

        let rt = self.rt.clone();
        let runtime = self.runtime.clone();
        let fp_cmp = file_path.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move {
                    let fp_read = file_path.clone();
                    let pcm = tokio::task::spawn_blocking(move || {
                        nrl_core::recordings::read_wav_pcm_8k(&fp_read)
                    })
                    .await
                    .map_err(|e| e.to_string())??;
                    if pcm.is_empty() {
                        return Err("录音文件为空".to_string());
                    }
                    runtime.ensure_audio_running().await;
                    runtime.set_monitor_audio_enabled(true);
                    let mut ticker = tokio::time::interval(std::time::Duration::from_millis(40));
                    for chunk in pcm.chunks(320) {
                        if cancel.load(Ordering::Relaxed) {
                            break;
                        }
                        ticker.tick().await;
                        runtime.enqueue_monitor_pcm(chunk);
                    }
                    Ok::<(), String>(())
                })
                .await;
            let _ = this.update(cx, |s, cx| {
                if s.playing_recording_path.as_deref() == Some(fp_cmp.as_str()) {
                    s.playing_recording_path = None;
                    s.playing_recording_cancel = None;
                }
                match res {
                    Ok(Err(e)) => s.set_toast(e, true, cx),
                    Err(e) => s.set_toast(e.to_string(), true, cx),
                    Ok(Ok(())) => cx.notify(),
                }
            });
        })
        .detach();
    }

    pub fn delete_recording(&mut self, id_or_path: String, cx: &mut Context<Self>) {
        let target_fp = self
            .recordings
            .iter()
            .find(|r| r.id == id_or_path || r.file_path == id_or_path)
            .map(|r| r.file_path.clone())
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                let p = std::path::Path::new(&id_or_path);
                if p.exists() {
                    Some(id_or_path.clone())
                } else {
                    None
                }
            });
        if let Some(ref fp) = target_fp {
            if self.playing_recording_path.as_deref() == Some(fp.as_str()) {
                self.stop_recording_playback();
            }
            if let Err(e) = nrl_core::recordings::delete_recording_file(fp) {
                self.set_toast(e, true, cx);
                return;
            }
        }
        self.recordings
            .retain(|r| r.id != id_or_path && r.file_path != id_or_path);
        if self.hovered_recording_id.as_deref() == Some(id_or_path.as_str())
            || target_fp
                .as_deref()
                .map(|fp| self.hovered_recording_id.as_deref() == Some(fp))
                .unwrap_or(false)
        {
            self.hovered_recording_id = None;
        }
        let msg = self
            .tr("已删除该条通话记录", "Call record deleted")
            .to_string();
        self.set_toast(msg, false, cx);
    }

    pub fn dmr_delete_call(
        &mut self,
        call_id: String,
        file_path: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if let Some(ref fp) = file_path {
            if self.playing_recording_path.as_deref() == Some(fp.as_str()) {
                self.stop_recording_playback();
            }
            let _ = nrl_core::recordings::delete_recording_file(fp);
            self.recordings.retain(|r| r.file_path != *fp);
            if self.hovered_recording_id.as_deref() == Some(fp.as_str()) {
                self.hovered_recording_id = None;
            }
        }
        self.dmr_snapshot.recent_calls.retain(|c| c.id != call_id);
        let hkey = format!("dmr-call:{call_id}");
        if self.hovered_recording_id.as_deref() == Some(hkey.as_str()) {
            self.hovered_recording_id = None;
        }
        let rt = self.rt.clone();
        let runtime = self.runtime.clone();
        cx.spawn(async move |_, _| {
            let _ = rt
                .spawn(async move {
                    if let Some(dmr) = runtime.dmr_state().await {
                        let _ = dmr.delete_recent_call(&call_id).await;
                    }
                })
                .await;
        })
        .detach();
        let msg = self
            .tr("已删除该条通话记录", "Call record deleted")
            .to_string();
        self.set_toast(msg, false, cx);
    }

    pub fn fmo_delete_qso(
        &mut self,
        index: usize,
        file_path: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if let Some(ref fp) = file_path {
            if self.playing_recording_path.as_deref() == Some(fp.as_str()) {
                self.stop_recording_playback();
            }
            let _ = nrl_core::recordings::delete_recording_file(fp);
            self.recordings.retain(|r| r.file_path != *fp);
            if self.hovered_recording_id.as_deref() == Some(fp.as_str()) {
                self.hovered_recording_id = None;
            }
        }
        if index < self.fmo.qso_log.len() {
            self.fmo.qso_log.remove(index);
        }
        let hkey = format!("fmo-qso:{index}");
        if self.hovered_recording_id.as_deref() == Some(hkey.as_str()) {
            self.hovered_recording_id = None;
        }
        let msg = self
            .tr("已删除该条通话记录", "Call record deleted")
            .to_string();
        self.set_toast(msg, false, cx);
    }

    pub fn delete_all_recordings(&mut self, mode_filter: Option<AppMode>, cx: &mut Context<Self>) {
        self.stop_recording_playback();
        let proto = mode_filter.map(|m| match m {
            AppMode::Monitor => "WALL",
            AppMode::Fmo => "FMO",
            AppMode::Dmr => "DMR",
            _ => "NRL",
        });
        let save_path = self.config.voice_save_path.clone();
        match nrl_core::recordings::delete_all_recordings(&save_path, proto) {
            Ok(deleted) => {
                let mut cleared_mem = 0usize;
                if let Some(p) = proto {
                    self.recordings.retain(|r| !r.protocol.eq_ignore_ascii_case(p));
                } else {
                    self.recordings.clear();
                }
                if mode_filter.is_none() || mode_filter == Some(AppMode::Dmr) {
                    cleared_mem += self.dmr_snapshot.recent_calls.len();
                    self.dmr_snapshot.recent_calls.clear();
                    let rt = self.rt.clone();
                    let runtime = self.runtime.clone();
                    cx.spawn(async move |_, _| {
                        let _ = rt
                            .spawn(async move {
                                if let Some(dmr) = runtime.dmr_state().await {
                                    let _ = dmr.clear_recent_calls().await;
                                }
                            })
                            .await;
                    })
                    .detach();
                }
                if mode_filter.is_none() || mode_filter == Some(AppMode::Fmo) {
                    cleared_mem += self.fmo.qso_log.len();
                    self.fmo.qso_log.clear();
                }
                if mode_filter.is_none() || mode_filter == Some(AppMode::Nrl) {
                    cleared_mem += self.chat_messages.len();
                    self.chat_messages.clear();
                }
                self.hovered_recording_id = None;
                let total = deleted.max(cleared_mem);
                let msg = if self.zh() {
                    if total == 0 {
                        "已清空通话记录".to_string()
                    } else if deleted == 0 {
                        format!("已清空 {cleared_mem} 条通话记录")
                    } else {
                        format!("已删除 {total} 条记录")
                    }
                } else if total == 0 {
                    "Call records cleared".to_string()
                } else if deleted == 0 {
                    format!("Cleared {cleared_mem} call records")
                } else {
                    format!("Deleted {total} records")
                };
                self.set_toast(msg, false, cx);
            }
            Err(e) => self.set_toast(e, true, cx),
        }
    }

    pub fn open_recordings_folder(&mut self, cx: &mut Context<Self>) {
        let dir = nrl_core::recordings::recordings_root_dir(&self.config.voice_save_path);
        let _ = std::fs::create_dir_all(&dir);
        #[cfg(target_os = "windows")]
        let res = std::process::Command::new("explorer").arg(&dir).spawn();
        #[cfg(target_os = "macos")]
        let res = std::process::Command::new("open").arg(&dir).spawn();
        #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
        let res = std::process::Command::new("xdg-open").arg(&dir).spawn();
        if let Err(e) = res {
            self.set_toast(format!("打开目录失败: {e}"), true, cx);
        }
    }

    pub fn save_runtime_config(&mut self, next: RuntimeConfig, cx: &mut Context<Self>) {
        if let Err(err) = nrl_core::config::save(&self.handle, &next) {
            self.set_toast(err, true, cx);
            return;
        }
        self.config = next.clone();
        let rt = self.rt.clone();
        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            if let Ok(snap) = rt
                .spawn(async move { runtime.save_config_snapshot(&next).await })
                .await
            {
                let _ = this.update(cx, |s, cx| {
                    s.nrl_snapshot = snap;
                    s.set_toast(s.tr("配置已保存", "Settings saved").to_string(), false, cx);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn select_nrl_server(&mut self, server: PlatformServer, cx: &mut Context<Self>) {
        let port = server.port.parse::<u16>().unwrap_or(60050);
        let target_host = server.host.clone();
        let host_key = norm_server_host(&target_host);
        let saved = self.nrl_server_auths.get(&host_key).cloned();

        let mut next = self.config.clone();
        next.server = server.host.clone();
        next.port = port;
        next.server_name = server.name.clone();

        // Reset transient platform UI state for the newly selected server
        self.platform_groups.clear();
        self.platform_user = None;
        self.platform_current_group_id = 0;
        self.clear_nrl_device_cache();
        self.nrl_group_type_filter = None;
        self.login_error.clear();

        let has_saved_token = saved
            .as_ref()
            .map(|a| !a.token.trim().is_empty())
            .unwrap_or(false);
        let has_saved_pw = saved
            .as_ref()
            .map(|a| !a.username.trim().is_empty() && !a.password.is_empty())
            .unwrap_or(false);

        if let Some(ref a) = saved {
            if has_saved_token {
                self.platform_logged_in = true;
                self.platform_token = a.token.clone();
                self.platform_api_base = a.api_base.clone();
                self.platform_current_group_id = a.current_group_id;
                next.auth_token = a.token.clone();
                next.api_base = a.api_base.clone();
                next.auth_server = server.host.clone();
                next.auth_server_name = server.name.clone();
                next.login_username = a.username.clone();
                if !a.callsign.trim().is_empty() {
                    next.callsign = a.callsign.clone();
                }
                next.current_group_id = a.current_group_id;
            } else {
                self.platform_logged_in = false;
                self.platform_token.clear();
                self.platform_api_base.clear();
                next.auth_token.clear();
                next.api_base.clear();
                next.auth_server.clear();
                next.auth_server_name.clear();
                next.login_username = a.username.clone();
                next.current_group_id = 0;
            }
        } else {
            self.platform_logged_in = false;
            self.platform_token.clear();
            self.platform_api_base.clear();
            next.auth_token.clear();
            next.api_base.clear();
            next.auth_server.clear();
            next.auth_server_name.clear();
            next.login_username.clear();
            next.current_group_id = 0;
        }

        if let Err(err) = nrl_core::config::save(&self.handle, &next) {
            self.set_toast(err, true, cx);
            return;
        }
        let connected_callsign = next.callsign.clone();
        self.config = next.clone();
        if self.show_login_modal {
            self.login_modal_prefill_dirty = true;
        }
        if self.monitor.connected || self.monitor.connecting || self.active_mode == AppMode::Monitor {
            self.connect_monitor(cx);
        }

        let rt = self.rt.clone();
        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            if let Ok(snap) = rt.spawn(async move { runtime.connect(next).await }).await {
                let _ = this.update(cx, |s, cx| {
                    s.nrl_snapshot = snap;
                    let own_cs = s.config.callsign.clone();
                    let own_ssid = s.config.ssid;
                    let gid = s.platform_current_group_id;
                    s.ensure_nrl_device_loaded(&own_cs, own_ssid, cx);
                    s.refresh_nrl_group_devices(gid, cx);
                    cx.notify();
                });
            }
        })
        .detach();

        // Async verify/restore saved token, falling back to saved username+password if expired
        if has_saved_token || has_saved_pw {
            let saved_auth = saved.unwrap_or_default();
            let rt = self.rt.clone();
            let runtime = self.runtime.clone();
            let target_host_cmp = target_host.clone();
            cx.spawn(async move |this, cx| {
                let res = rt
                    .spawn(async move {
                        let mut out: Result<platform::LoginBootstrap, String> =
                            Err("no credentials".into());
                        if !saved_auth.token.trim().is_empty() {
                            if !saved_auth.api_base.is_empty() {
                                out = platform::restore_session(
                                    saved_auth.api_base.clone(),
                                    saved_auth.token.clone(),
                                    server.clone(),
                                    saved_auth.current_group_id,
                                )
                                .await;
                            } else if saved_auth.token.trim().starts_with("hamid_pat_") {
                                out = platform::login_with_token(
                                    server.clone(),
                                    saved_auth.token.clone(),
                                )
                                .await;
                            }
                        }
                        if out.is_err()
                            && !saved_auth.username.trim().is_empty()
                            && !saved_auth.password.is_empty()
                        {
                            if saved_auth.auth_kind == "hamptt" {
                                out = platform::login_with_hamptt(
                                    server,
                                    saved_auth.username.clone(),
                                    saved_auth.password.clone(),
                                )
                                .await;
                            } else {
                                out = platform::login(
                                    server,
                                    saved_auth.username.clone(),
                                    saved_auth.password.clone(),
                                )
                                .await;
                            }
                        }
                        out
                    })
                    .await;
                let _ = this.update(cx, |s, cx| {
                    if norm_server_host(&s.config.server) != norm_server_host(&target_host_cmp) {
                        return;
                    }
                    match res {
                        Ok(Ok(b)) => {
                            let new_cs = b.user.callsign.clone();
                            s.platform_logged_in = true;
                            s.platform_api_base = b.api_base.clone();
                            s.platform_token = b.token.clone();
                            s.platform_user = Some(b.user.clone());
                            s.platform_groups = b.groups;
                            s.platform_current_group_id = b.current_group_id;
                            s.cache_nrl_devices(b.devices);

                            let key = norm_server_host(&b.server.host);
                            let entry = s.nrl_server_auths.entry(key).or_default();
                            entry.token = b.token.clone();
                            entry.api_base = b.api_base.clone();
                            entry.callsign = new_cs.clone();
                            entry.current_group_id = b.current_group_id;
                            save_nrl_server_auths(s.handle.config_dir(), &s.nrl_server_auths);

                            let mut next = s.config.clone();
                            next.api_base = b.api_base;
                            next.auth_token = b.token;
                            next.auth_server = b.server.host;
                            next.auth_server_name = b.server.name;
                            if !new_cs.trim().is_empty() {
                                next.callsign = new_cs.clone();
                            }
                            next.current_group_id = b.current_group_id;
                            let _ = nrl_core::config::save(&s.handle, &next);
                            s.config = next.clone();

                            if !new_cs.trim().is_empty()
                                && !new_cs.eq_ignore_ascii_case(&connected_callsign)
                            {
                                let rt2 = s.rt.clone();
                                let runtime2 = runtime.clone();
                                cx.spawn(async move |this2, cx2| {
                                    if let Ok(snap) =
                                        rt2.spawn(async move { runtime2.connect(next).await }).await
                                    {
                                        let _ = this2.update(cx2, |s2, cx2| {
                                            s2.nrl_snapshot = snap;
                                            cx2.notify();
                                        });
                                    }
                                })
                                .detach();
                            }
                            if s.monitor.connected
                                || s.monitor.connecting
                                || s.active_mode == AppMode::Monitor
                            {
                                s.connect_monitor(cx);
                            }
                        }
                        Ok(Err(_)) | Err(_) => {
                            let key = norm_server_host(&target_host_cmp);
                            if let Some(entry) = s.nrl_server_auths.get_mut(&key) {
                                entry.token.clear();
                                entry.api_base.clear();
                                if entry.username.trim().is_empty() && entry.password.is_empty() {
                                    s.nrl_server_auths.remove(&key);
                                }
                                save_nrl_server_auths(s.handle.config_dir(), &s.nrl_server_auths);
                            }
                            s.platform_logged_in = false;
                            s.platform_token.clear();
                            s.platform_api_base.clear();
                            s.platform_user = None;
                            s.platform_groups.clear();
                            s.platform_current_group_id = 0;
                            let mut next = s.config.clone();
                            next.api_base.clear();
                            next.auth_token.clear();
                            let _ = nrl_core::config::save(&s.handle, &next);
                            s.config = next;
                            if s.monitor.connected
                                || s.monitor.connecting
                                || s.active_mode == AppMode::Monitor
                            {
                                s.connect_monitor(cx);
                            }
                            s.set_toast(
                                s.tr(
                                    "该服务器 Token 已失效，请重新登录",
                                    "Server token expired, please sign in again",
                                )
                                .to_string(),
                                true,
                                cx,
                            );
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
        }
    }

    pub fn toggle_nrl_favorite(&mut self, server: PlatformServer, cx: &mut Context<Self>) {
        let key = format!("{}:{}", server.host, server.port);
        if let Some(idx) = self
            .nrl_favorites
            .iter()
            .position(|s| format!("{}:{}", s.host, s.port) == key)
        {
            self.nrl_favorites.remove(idx);
        } else {
            self.nrl_favorites.push(server);
        }
        save_nrl_favorites(self.handle.config_dir(), &self.nrl_favorites);
        cx.notify();
    }

    pub fn login_with_token(
        &mut self,
        server_host: String,
        token: String,
        cx: &mut Context<Self>,
    ) {
        self.login_error.clear();
        self.login_busy = true;
        cx.notify();
        let Some(srv) = self
            .platform_servers
            .iter()
            .find(|s| s.host.eq_ignore_ascii_case(&server_host))
            .cloned()
            .or_else(|| self.platform_servers.first().cloned())
        else {
            self.login_busy = false;
            self.login_error = self.tr("请先选择服务器", "Select a server first").into();
            cx.notify();
            return;
        };
        let rt = self.rt.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move { platform::login_with_token(srv, token).await })
                .await;
            let _ = this.update(cx, |s, cx| {
                s.login_busy = false;
                match res {
                    Ok(Ok(b)) => {
                        let prev_cs = s.config.callsign.clone();
                        let new_cs = b.user.callsign.clone();
                        s.platform_logged_in = true;
                        s.platform_api_base = b.api_base.clone();
                        s.platform_token = b.token.clone();
                        s.platform_user = Some(b.user.clone());
                        s.platform_groups = b.groups;
                        s.platform_current_group_id = b.current_group_id;
                        s.cache_nrl_devices(b.devices);

                        let key = norm_server_host(&b.server.host);
                        let entry = s.nrl_server_auths.entry(key).or_default();
                        entry.token = b.token.clone();
                        entry.api_base = b.api_base.clone();
                        entry.callsign = new_cs.clone();
                        entry.current_group_id = b.current_group_id;
                        save_nrl_server_auths(s.handle.config_dir(), &s.nrl_server_auths);

                        let mut next = s.config.clone();
                        next.server = b.server.host.clone();
                        next.server_name = b.server.name.clone();
                        next.port = b.server.port.parse::<u16>().unwrap_or(next.port);
                        next.api_base = b.api_base;
                        next.auth_token = b.token;
                        next.auth_server = b.server.host;
                        next.auth_server_name = b.server.name;
                        if !new_cs.trim().is_empty() {
                            next.callsign = new_cs.clone();
                        }
                        next.current_group_id = b.current_group_id;
                        let _ = nrl_core::config::save(&s.handle, &next);
                        s.config = next.clone();
                        s.show_login_modal = false;

                        if !new_cs.trim().is_empty() && !new_cs.eq_ignore_ascii_case(&prev_cs) {
                            let rt2 = s.rt.clone();
                            let runtime2 = s.runtime.clone();
                            cx.spawn(async move |this2, cx2| {
                                if let Ok(snap) =
                                    rt2.spawn(async move { runtime2.connect(next).await }).await
                                {
                                    let _ = this2.update(cx2, |s2, cx2| {
                                        s2.nrl_snapshot = snap;
                                        cx2.notify();
                                    });
                                }
                            })
                            .detach();
                        }
                        if s.monitor.connected
                            || s.monitor.connecting
                            || s.active_mode == AppMode::Monitor
                        {
                            s.connect_monitor(cx);
                        }
                        s.set_toast(
                            s.tr("登录成功，已记住当前服务器 Token", "Signed in, server token saved")
                                .to_string(),
                            false,
                            cx,
                        );
                    }
                    Ok(Err(e)) => s.login_error = e,
                    Err(e) => s.login_error = e.to_string(),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn login_with_hamptt(
        &mut self,
        server_host: String,
        username: String,
        password: String,
        cx: &mut Context<Self>,
    ) {
        self.login_error.clear();
        self.login_busy = true;
        cx.notify();
        let Some(srv) = self
            .platform_servers
            .iter()
            .find(|s| s.host.eq_ignore_ascii_case(&server_host))
            .cloned()
            .or_else(|| self.platform_servers.first().cloned())
        else {
            self.login_busy = false;
            self.login_error = self.tr("请先选择服务器", "Select a server first").into();
            cx.notify();
            return;
        };
        let saved_user = username.trim().to_string();
        let saved_pass = password.clone();
        let rt = self.rt.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move { platform::login_with_hamptt(srv, username, password).await })
                .await;
            let _ = this.update(cx, |s, cx| {
                s.login_busy = false;
                match res {
                    Ok(Ok(b)) => {
                        let prev_cs = s.config.callsign.clone();
                        let new_cs = b.user.callsign.clone();
                        s.platform_logged_in = true;
                        s.platform_api_base = b.api_base.clone();
                        s.platform_token = b.token.clone();
                        s.platform_user = Some(b.user.clone());
                        s.platform_groups = b.groups;
                        s.platform_current_group_id = b.current_group_id;
                        s.cache_nrl_devices(b.devices);

                        let key = norm_server_host(&b.server.host);
                        let entry = s.nrl_server_auths.entry(key).or_default();
                        entry.username = saved_user.clone();
                        entry.password = saved_pass;
                        entry.auth_kind = "hamptt".into();
                        entry.token = b.token.clone();
                        entry.api_base = b.api_base.clone();
                        entry.callsign = new_cs.clone();
                        entry.current_group_id = b.current_group_id;
                        save_nrl_server_auths(s.handle.config_dir(), &s.nrl_server_auths);

                        let mut next = s.config.clone();
                        next.server = b.server.host.clone();
                        next.server_name = b.server.name.clone();
                        next.port = b.server.port.parse::<u16>().unwrap_or(next.port);
                        next.api_base = b.api_base;
                        next.auth_token = b.token;
                        next.auth_server = b.server.host;
                        next.auth_server_name = b.server.name;
                        next.login_username = saved_user;
                        if !new_cs.trim().is_empty() {
                            next.callsign = new_cs.clone();
                        }
                        next.current_group_id = b.current_group_id;
                        let _ = nrl_core::config::save(&s.handle, &next);
                        s.config = next.clone();
                        s.show_login_modal = false;

                        if !new_cs.trim().is_empty() && !new_cs.eq_ignore_ascii_case(&prev_cs) {
                            let rt2 = s.rt.clone();
                            let runtime2 = s.runtime.clone();
                            cx.spawn(async move |this2, cx2| {
                                if let Ok(snap) =
                                    rt2.spawn(async move { runtime2.connect(next).await }).await
                                {
                                    let _ = this2.update(cx2, |s2, cx2| {
                                        s2.nrl_snapshot = snap;
                                        cx2.notify();
                                    });
                                }
                            })
                            .detach();
                        }
                        if s.monitor.connected
                            || s.monitor.connecting
                            || s.active_mode == AppMode::Monitor
                        {
                            s.connect_monitor(cx);
                        }
                        s.set_toast(
                            s.tr(
                                "hamptt 登录成功，已记住当前服务器凭证",
                                "Signed in with hamptt, credentials saved",
                            )
                            .to_string(),
                            false,
                            cx,
                        );
                    }
                    Ok(Err(e)) => s.login_error = e,
                    Err(e) => s.login_error = e.to_string(),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn login_with_password(
        &mut self,
        server_host: String,
        username: String,
        password: String,
        cx: &mut Context<Self>,
    ) {
        self.login_error.clear();
        self.login_busy = true;
        cx.notify();
        let Some(srv) = self
            .platform_servers
            .iter()
            .find(|s| s.host.eq_ignore_ascii_case(&server_host))
            .cloned()
            .or_else(|| self.platform_servers.first().cloned())
        else {
            self.login_busy = false;
            self.login_error = self.tr("请先选择服务器", "Select a server first").into();
            cx.notify();
            return;
        };
        let saved_user = username.trim().to_string();
        let saved_pass = password.clone();
        let rt = self.rt.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move { platform::login(srv, username, password).await })
                .await;
            let _ = this.update(cx, |s, cx| {
                s.login_busy = false;
                match res {
                    Ok(Ok(b)) => {
                        let prev_cs = s.config.callsign.clone();
                        let new_cs = b.user.callsign.clone();
                        s.platform_logged_in = true;
                        s.platform_api_base = b.api_base.clone();
                        s.platform_token = b.token.clone();
                        s.platform_user = Some(b.user.clone());
                        s.platform_groups = b.groups;
                        s.platform_current_group_id = b.current_group_id;
                        s.cache_nrl_devices(b.devices);

                        let key = norm_server_host(&b.server.host);
                        let entry = s.nrl_server_auths.entry(key).or_default();
                        entry.username = saved_user.clone();
                        entry.password = saved_pass;
                        entry.auth_kind = "local".into();
                        entry.token = b.token.clone();
                        entry.api_base = b.api_base.clone();
                        entry.callsign = new_cs.clone();
                        entry.current_group_id = b.current_group_id;
                        save_nrl_server_auths(s.handle.config_dir(), &s.nrl_server_auths);

                        let mut next = s.config.clone();
                        next.server = b.server.host.clone();
                        next.server_name = b.server.name.clone();
                        next.port = b.server.port.parse::<u16>().unwrap_or(next.port);
                        next.api_base = b.api_base;
                        next.auth_token = b.token;
                        next.auth_server = b.server.host;
                        next.auth_server_name = b.server.name;
                        next.login_username = saved_user;
                        if !new_cs.trim().is_empty() {
                            next.callsign = new_cs.clone();
                        }
                        next.current_group_id = b.current_group_id;
                        let _ = nrl_core::config::save(&s.handle, &next);
                        s.config = next.clone();
                        s.show_login_modal = false;

                        if !new_cs.trim().is_empty() && !new_cs.eq_ignore_ascii_case(&prev_cs) {
                            let rt2 = s.rt.clone();
                            let runtime2 = s.runtime.clone();
                            cx.spawn(async move |this2, cx2| {
                                if let Ok(snap) =
                                    rt2.spawn(async move { runtime2.connect(next).await }).await
                                {
                                    let _ = this2.update(cx2, |s2, cx2| {
                                        s2.nrl_snapshot = snap;
                                        cx2.notify();
                                    });
                                }
                            })
                            .detach();
                        }
                        if s.monitor.connected
                            || s.monitor.connecting
                            || s.active_mode == AppMode::Monitor
                        {
                            s.connect_monitor(cx);
                        }
                        s.set_toast(
                            s.tr(
                                "登录成功，已记住该服务器账号密码与 Token",
                                "Signed in, server credentials & token saved",
                            )
                            .to_string(),
                            false,
                            cx,
                        );
                    }
                    Ok(Err(e)) => s.login_error = e,
                    Err(e) => s.login_error = e.to_string(),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn logout_server(&mut self, host: String, cx: &mut Context<Self>) {
        let key = norm_server_host(&host);
        if let Some(entry) = self.nrl_server_auths.get_mut(&key) {
            entry.token.clear();
            entry.api_base.clear();
            if entry.username.trim().is_empty() && entry.password.is_empty() {
                self.nrl_server_auths.remove(&key);
            }
            save_nrl_server_auths(self.handle.config_dir(), &self.nrl_server_auths);
        }
        if norm_server_host(&self.config.server) == key {
            self.platform_logged_in = false;
            self.platform_api_base.clear();
            self.platform_token.clear();
            self.platform_user = None;
            self.platform_groups.clear();
            self.platform_current_group_id = 0;
            self.clear_nrl_device_cache();
            let mut next = self.config.clone();
            next.api_base.clear();
            next.auth_token.clear();
            let _ = nrl_core::config::save(&self.handle, &next);
            self.config = next;
            if self.monitor.connected
                || self.monitor.connecting
                || self.active_mode == AppMode::Monitor
            {
                self.connect_monitor(cx);
            }
        }
        self.set_toast(
            self.tr("已退出该服务器登录", "Signed out of server").to_string(),
            false,
            cx,
        );
    }

    pub fn logout_platform(&mut self, cx: &mut Context<Self>) {
        self.logout_server(self.config.server.clone(), cx);
    }

    // -------------------------------------------------------------- Monitor
    pub fn ensure_monitor_connected(&mut self, cx: &mut Context<Self>) {
        let host = self.config.server.trim().to_string();
        let target = if host.is_empty() {
            "nrlptt.com".to_string()
        } else {
            host
        };
        if (self.monitor.connected || self.monitor.connecting)
            && self.monitor.server_host == target
            && self.monitor.cmd_tx.is_some()
        {
            return;
        }
        self.connect_monitor(cx);
    }

    pub fn connect_monitor(&mut self, cx: &mut Context<Self>) {
        if let Some(cancel) = self.monitor.cancel_tx.take() {
            let _ = cancel.send(true);
        }
        self.monitor.cmd_tx = None;
        self.monitor.generation = self.monitor.generation.wrapping_add(1);
        let generation = self.monitor.generation;

        let raw_host = self.config.server.trim().to_string();
        let server_host = if raw_host.is_empty() {
            "nrlptt.com".to_string()
        } else {
            raw_host
        };
        let host_changed = !self.monitor.server_host.is_empty()
            && norm_server_host(&self.monitor.server_host) != norm_server_host(&server_host);
        if host_changed {
            self.monitor.rooms.clear();
            self.monitor.subscribed_keys.clear();
            self.monitor.last_active.clear();
            self.monitor.slots = vec![None; MONITOR_BASE_SLOTS];
        }
        let token = self.platform_token.clone();

        self.monitor.server_host = server_host.clone();
        self.monitor.connecting = true;
        self.monitor.connected = false;
        self.monitor.error.clear();

        let (cmd_tx, cmd_rx) = tokio::sync::mpsc::unbounded_channel();
        let (cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
        let (ev_tx, mut ev_rx) = tokio::sync::mpsc::unbounded_channel();

        // Keep existing subscriptions if reconnecting to the same server
        let existing_subs: Vec<String> = self.monitor.subscribed_keys.iter().cloned().collect();
        if !existing_subs.is_empty() {
            let msg = serde_json::json!({
                "action": "subscribe",
                "room_keys": existing_subs,
            })
            .to_string();
            let _ = cmd_tx.send(msg);
        }

        self.monitor.cmd_tx = Some(cmd_tx);
        self.monitor.cancel_tx = Some(cancel_tx);

        let runtime = self.runtime.clone();
        let audio_enabled = self.monitor.audio_enabled.clone();
        self.rt.spawn(monitor::run_monitor_loop(
            server_host,
            token,
            runtime,
            audio_enabled,
            cmd_rx,
            cancel_rx,
            ev_tx,
            generation,
        ));

        cx.spawn(async move |this, cx| {
            while let Some((gen_id, ev)) = ev_rx.recv().await {
                let ok = this.update(cx, |s, cx| {
                    if s.monitor.generation != gen_id {
                        return;
                    }
                    s.apply_monitor_event(ev);
                    cx.notify();
                });
                if ok.is_err() {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    pub fn disconnect_monitor(&mut self, cx: &mut Context<Self>) {
        if let Some(cancel) = self.monitor.cancel_tx.take() {
            let _ = cancel.send(true);
        }
        self.monitor.cmd_tx = None;
        self.monitor.generation = self.monitor.generation.wrapping_add(1);
        self.monitor.connected = false;
        self.monitor.connecting = false;
        self.monitor.error.clear();
        cx.notify();
    }

    pub fn toggle_monitor_subscribe(&mut self, room_key: String, cx: &mut Context<Self>) {
        if room_key.trim().is_empty() {
            return;
        }
        let was_sub = self.monitor.subscribed_keys.contains(&room_key);
        if was_sub {
            self.monitor.subscribed_keys.remove(&room_key);
            if let Some(tx) = &self.monitor.cmd_tx {
                let _ = tx.send(monitor::unsubscribe_json(&room_key));
            }
        } else {
            // Auto-enable monitor audio when clicking Listen (matches MonitorWindow.vue)
            if !self.monitor.audio_enabled.load(Ordering::Relaxed) {
                self.monitor.audio_enabled.store(true, Ordering::Relaxed);
                self.runtime.set_monitor_audio_enabled(true);
            }
            self.monitor.subscribed_keys.insert(room_key.clone());
            if let Some(tx) = &self.monitor.cmd_tx {
                let _ = tx.send(monitor::subscribe_json(&room_key));
            }
        }
        self.reconcile_monitor_slots();
        cx.notify();
    }

    pub fn monitor_subscribe_many(&mut self, room_keys: Vec<String>, cx: &mut Context<Self>) {
        let mut seen = HashSet::new();
        let to_add: Vec<String> = room_keys
            .iter()
            .map(|k| k.trim())
            .filter(|k| !k.is_empty())
            .filter(|k| !self.monitor.subscribed_keys.contains(*k))
            .filter(|k| seen.insert(*k))
            .map(|k| k.to_string())
            .collect();

        if to_add.is_empty() {
            if room_keys.iter().all(|k| k.trim().is_empty()) {
                let msg = self
                    .tr("当前列表暂无可收听房间", "No rooms available to subscribe")
                    .to_string();
                self.set_toast(msg, false, cx);
            }
            return;
        }

        if !self.monitor.audio_enabled.load(Ordering::Relaxed) {
            self.monitor.audio_enabled.store(true, Ordering::Relaxed);
            self.runtime.set_monitor_audio_enabled(true);
        }
        for key in &to_add {
            self.monitor.subscribed_keys.insert(key.clone());
        }
        if let Some(tx) = &self.monitor.cmd_tx {
            let _ = tx.send(monitor::subscribe_many_json(&to_add));
        }
        self.reconcile_monitor_slots();
        let count = to_add.len();
        let msg = if self.zh() {
            format!("已全选收听 {count} 个房间")
        } else {
            format!("Subscribed to {count} rooms")
        };
        self.set_toast(msg, false, cx);
    }

    pub fn monitor_unsubscribe_all(&mut self, cx: &mut Context<Self>) {
        let keys: Vec<String> = self.monitor.subscribed_keys.iter().cloned().collect();
        if keys.is_empty() {
            return;
        }
        let count = keys.len();
        self.monitor.subscribed_keys.clear();
        if let Some(tx) = &self.monitor.cmd_tx {
            let _ = tx.send(monitor::unsubscribe_many_json(&keys));
        }
        self.reconcile_monitor_slots();
        let msg = if self.zh() {
            format!("已取消全部 {count} 个房间收听")
        } else {
            format!("Unsubscribed all {count} rooms")
        };
        self.set_toast(msg, false, cx);
    }

    pub fn reconcile_monitor_slots(&mut self) {
        let now = std::time::Instant::now();
        if self.monitor.slots.len() < MONITOR_BASE_SLOTS {
            self.monitor.slots.resize(MONITOR_BASE_SLOTS, None);
        }

        let mut rooms_by_key: HashMap<String, &MonitorRoom> =
            HashMap::with_capacity(self.monitor.rooms.len());
        for room in &self.monitor.rooms {
            if room.room_key.trim().is_empty() {
                continue;
            }
            if room.active {
                self.monitor.last_active.insert(room.room_key.clone(), now);
            }
            rooms_by_key.insert(room.room_key.clone(), room);
        }

        // 1. Vacate expired slots — NEVER vacate subscribed or currently active rooms,
        //    and NEVER shift remaining cards.
        for slot in &mut self.monitor.slots {
            let keep = if let Some(key) = slot.as_ref() {
                if let Some(room) = rooms_by_key.get(key) {
                    let is_sub = self.monitor.subscribed_keys.contains(key);
                    let in_linger = self
                        .monitor
                        .last_active
                        .get(key)
                        .map(|t| now.duration_since(*t).as_secs() < MONITOR_LINGER_SECS)
                        .unwrap_or(false);
                    is_sub || room.active || in_linger
                } else {
                    false
                }
            } else {
                false
            };
            if !keep {
                *slot = None;
            }
        }

        // 2. Gather new candidates (subscribed / live / lingering) and fill empty slots.
        let mut candidates: Vec<(&MonitorRoom, bool, std::time::Duration)> = self
            .monitor
            .rooms
            .iter()
            .filter_map(|r| {
                if r.room_key.trim().is_empty() {
                    return None;
                }
                let is_sub = self.monitor.subscribed_keys.contains(&r.room_key);
                let age = self
                    .monitor
                    .last_active
                    .get(&r.room_key)
                    .map(|t| now.duration_since(*t))
                    .unwrap_or(std::time::Duration::from_secs(999_999));
                let in_linger = age.as_secs() < MONITOR_LINGER_SECS;
                if is_sub || r.active || in_linger {
                    Some((r, is_sub, age))
                } else {
                    None
                }
            })
            .collect();

        candidates.sort_by(|(a, a_sub, a_age), (b, b_sub, b_age)| {
            b_sub
                .cmp(a_sub)
                .then_with(|| b.active.cmp(&a.active))
                .then_with(|| a_age.cmp(b_age))
                .then_with(|| a.room_id.cmp(&b.room_id))
        });

        for (room, _, _) in candidates {
            if self
                .monitor
                .slots
                .iter()
                .any(|s| s.as_deref() == Some(room.room_key.as_str()))
            {
                continue;
            }
            if let Some(empty) = self.monitor.slots.iter_mut().find(|s| s.is_none()) {
                *empty = Some(room.room_key.clone());
            } else {
                self.monitor.slots.push(Some(room.room_key.clone()));
            }
        }

        // 3. Trim trailing empty slots beyond base count while keeping interior holes intact.
        while self.monitor.slots.len() > MONITOR_BASE_SLOTS
            && self
                .monitor
                .slots
                .last()
                .map(|s| s.is_none())
                .unwrap_or(false)
        {
            self.monitor.slots.pop();
        }
    }

    pub fn toggle_monitor_audio(&mut self, cx: &mut Context<Self>) {
        let next = !self.monitor.audio_enabled.load(Ordering::Relaxed);
        self.monitor.audio_enabled.store(next, Ordering::Relaxed);
        self.runtime.set_monitor_audio_enabled(next);
        if !next {
            self.monitor.audio_pulse_s = 0.0;
            self.monitor.rx_level = 0.0;
            self.monitor.spectrum.clear_target();
        }
        cx.notify();
    }

    // --------------------------------------------------------- Serial Tunnel
    pub fn refresh_serial_ports(&mut self, cx: &mut Context<Self>) {
        let ports = nrl_core::serial_tunnel::available_port_names();
        let pairs = nrl_core::serial_tunnel::detect_com0com_pairs();
        if self.serial.draft.port_name.trim().is_empty() {
            if let Some(first) = ports.first() {
                self.serial.draft.port_name = first.clone();
                self.serial.port_input_sync_dirty = true;
            }
        }
        self.serial.available_ports = ports;
        self.serial.com0com_pairs = pairs;
        self.refresh_audio_devices(cx);
        cx.notify();
    }

    pub fn set_serial_mode(&mut self, mode: &str, cx: &mut Context<Self>) {
        if matches!(mode, "physical" | "virtual" | "tcp") {
            self.serial.draft.mode = mode.to_string();
            if mode == "virtual" && cfg!(target_os = "windows") {
                if let Some(pair) = self.serial.com0com_pairs.first() {
                    self.serial.draft.port_name = pair.port_a.clone();
                    self.serial.port_input_sync_dirty = true;
                }
            }
            if mode == "virtual" && cfg!(unix) && self.serial.draft.virtual_symlink.trim().is_empty() {
                self.serial.draft.virtual_symlink = "/tmp/nrl-com0".into();
            }
            cx.notify();
        }
    }

    pub fn select_com0com_pair(&mut self, port_a: String, cx: &mut Context<Self>) {
        self.serial.draft.mode = "virtual".into();
        self.serial.draft.port_name = port_a;
        self.serial.port_input_sync_dirty = true;
        cx.notify();
    }

    pub fn toggle_rigctld(&mut self, cx: &mut Context<Self>) {
        let running = self.rigctld.running;
        let rt = self.rt.clone();
        let runtime = self.runtime.clone();
        if running {
            cx.spawn(async move |this, cx| {
                if let Ok(snap) = rt.spawn(async move { runtime.stop_rigctld().await }).await {
                    let _ = this.update(cx, |s, cx| {
                        s.rigctld = snap;
                        s.set_toast(
                            s.tr("rigctld 服务已停止", "rigctld server stopped").to_string(),
                            false,
                            cx,
                        );
                        cx.notify();
                    });
                }
            })
            .detach();
            return;
        }
        let bind = self.config.rigctld_bind.clone();
        let port = if self.config.rigctld_port == 0 {
            4532
        } else {
            self.config.rigctld_port
        };
        let profile = &RIG_CATALOG[self.rig.profile_idx.min(RIG_CATALOG.len() - 1)];
        let civ = profile.civ_addr;
        let is_yaesu = profile.is_yaesu;
        let link_ptt = self.config.rigctld_link_nrl_ptt;
        let init_freq = self.rig.frequency_hz;
        let init_mode = self.rig.mode.clone();

        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move {
                    runtime
                        .start_rigctld(bind, port, civ, is_yaesu, link_ptt, init_freq, init_mode)
                        .await
                })
                .await;
            let _ = this.update(cx, |s, cx| {
                match res {
                    Ok(Ok(snap)) => {
                        let msg = if s.zh() {
                            format!(
                                "rigctld 已启动：{}:{} (WSJT-X 选 Hamlib NET rigctl)",
                                snap.bind_addr, snap.port
                            )
                        } else {
                            format!(
                                "rigctld started at {}:{} (WSJT-X: Hamlib NET rigctl)",
                                snap.bind_addr, snap.port
                            )
                        };
                        s.rigctld = snap;
                        s.set_toast(msg, false, cx);
                    }
                    Ok(Err(e)) => {
                        s.rigctld.last_error = e.clone();
                        s.set_toast(e, true, cx);
                    }
                    Err(e) => {
                        s.set_toast(e.to_string(), true, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn set_rigctld_link_ptt(&mut self, link: bool, cx: &mut Context<Self>) {
        self.config.rigctld_link_nrl_ptt = link;
        let _ = nrl_core::config::save(&self.handle, &self.config);
        cx.notify();
    }

    pub fn toggle_remote_hard_ptt(&mut self, cx: &mut Context<Self>) {
        let next = !self.remote_ctrl.ptt_tx;
        let dtr = self.remote_ctrl.dtr;
        let rts = self.remote_ctrl.rts;
        let rt = self.rt.clone();
        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move { runtime.send_ctrl_lines(dtr, rts, next).await })
                .await;
            let _ = this.update(cx, |s, cx| {
                if let Ok(Err(e)) = res {
                    s.set_toast(e, true, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn refresh_remote_tcp_targets(&mut self, cx: &mut Context<Self>) {
        let rt = self.rt.clone();
        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move { runtime.query_remote_tcp_targets().await })
                .await;
            let _ = this.update(cx, |s, cx| {
                match res {
                    Ok(Ok(())) => {
                        let msg = if s.zh() {
                            "已发送 ESP32 子通道目录查询 (ch=254)"
                        } else {
                            "Queried ESP32 TCP target directory (ch=254)"
                        };
                        s.set_toast(msg.to_string(), false, cx);
                    }
                    Ok(Err(e)) => s.set_toast(e, true, cx),
                    Err(e) => s.set_toast(e.to_string(), true, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn set_rotator_subchannel(&mut self, ch: u8, cx: &mut Context<Self>) {
        self.config.rotator.sub_channel = ch.clamp(1, 249);
        self.rotator.sub_channel = self.config.rotator.sub_channel;
        let _ = nrl_core::config::save(&self.handle, &self.config);
        cx.notify();
    }

    pub fn set_rotator_transport(&mut self, transport: &str, cx: &mut Context<Self>) {
        self.config.rotator.transport = if transport == "tcp" {
            "tcp".into()
        } else {
            "nrl".into()
        };
        self.rotator.transport = self.config.rotator.transport.clone();
        let _ = nrl_core::config::save(&self.handle, &self.config);
        cx.notify();
    }

    pub fn toggle_rotctld(&mut self, cx: &mut Context<Self>) {
        let rt = self.rt.clone();
        let runtime = self.runtime.clone();
        if self.rotator.running {
            cx.spawn(async move |this, cx| {
                let res = rt.spawn(async move { runtime.stop_rotctld().await }).await;
                let _ = this.update(cx, |s, cx| {
                    if let Ok(snap) = res {
                        s.rotator = snap;
                    }
                    let msg = if s.zh() { "rotctld 已停止" } else { "rotctld stopped" };
                    s.set_toast(msg.to_string(), false, cx);
                    cx.notify();
                });
            })
            .detach();
            return;
        }
        let cfg = self.config.rotator.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move {
                    runtime
                        .start_rotctld(
                            cfg.bind_addr,
                            cfg.port,
                            cfg.transport,
                            cfg.sub_channel,
                            cfg.direct_host,
                            cfg.direct_port,
                            cfg.speed,
                        )
                        .await
                })
                .await;
            let _ = this.update(cx, |s, cx| {
                match res {
                    Ok(Ok(snap)) => {
                        let msg = if s.zh() {
                            format!("rotctld 已启动：{}:{} (GS-232B ch={})", snap.bind_addr, snap.port, snap.sub_channel)
                        } else {
                            format!("rotctld started at {}:{} (GS-232B ch={})", snap.bind_addr, snap.port, snap.sub_channel)
                        };
                        s.rotator = snap;
                        s.set_toast(msg, false, cx);
                    }
                    Ok(Err(e)) => {
                        s.rotator.last_error = e.clone();
                        s.set_toast(e, true, cx);
                    }
                    Err(e) => s.set_toast(e.to_string(), true, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn rotator_goto(&mut self, az: f32, el: Option<f32>, cx: &mut Context<Self>) {
        self.rotator.target_az = az.rem_euclid(360.0);
        if let Some(e) = el {
            self.rotator.target_el = e.clamp(0.0, 180.0);
        }
        let rt = self.rt.clone();
        let runtime = self.runtime.clone();
        let ch = self.config.rotator.sub_channel.clamp(1, 249);
        let cmd = match el {
            Some(e) => nrl_core::rotctld::gs232b_cmd_set_az_el(az, e),
            None => nrl_core::rotctld::gs232b_cmd_set_az(az),
        };
        let is_tcp = self.config.rotator.transport == "tcp";
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move {
                    if is_tcp {
                        runtime.rotator_goto(az, el).await;
                        Ok(())
                    } else {
                        runtime.send_subchannel_bytes(ch, cmd).await
                    }
                })
                .await;
            let _ = this.update(cx, |s, cx| {
                if let Ok(Err(e)) = res {
                    s.set_toast(e, true, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn rotator_stop_now(&mut self, cx: &mut Context<Self>) {
        let rt = self.rt.clone();
        let runtime = self.runtime.clone();
        let ch = self.config.rotator.sub_channel.clamp(1, 249);
        let is_tcp = self.config.rotator.transport == "tcp";
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move {
                    if is_tcp {
                        runtime.rotator_stop().await;
                        Ok(())
                    } else {
                        runtime
                            .send_subchannel_bytes(ch, nrl_core::rotctld::gs232b_cmd_stop())
                            .await
                    }
                })
                .await;
            let _ = this.update(cx, |s, cx| {
                if let Ok(Err(e)) = res {
                    s.set_toast(e, true, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn rotator_poll_now(&mut self, cx: &mut Context<Self>) {
        let rt = self.rt.clone();
        let runtime = self.runtime.clone();
        let ch = self.config.rotator.sub_channel.clamp(1, 249);
        let is_tcp = self.config.rotator.transport == "tcp";
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move {
                    if is_tcp {
                        runtime.rotator_poll().await;
                        Ok(())
                    } else {
                        runtime
                            .send_subchannel_bytes(ch, nrl_core::rotctld::gs232b_cmd_poll())
                            .await
                    }
                })
                .await;
            let _ = this.update(cx, |s, cx| {
                if let Ok(Err(e)) = res {
                    s.set_toast(e, true, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn rotator_set_speed(&mut self, speed: u8, cx: &mut Context<Self>) {
        let sp = speed.clamp(1, 4);
        self.config.rotator.speed = sp;
        self.rotator.speed = sp;
        let _ = nrl_core::config::save(&self.handle, &self.config);
        let rt = self.rt.clone();
        let runtime = self.runtime.clone();
        let ch = self.config.rotator.sub_channel.clamp(1, 249);
        let is_tcp = self.config.rotator.transport == "tcp";
        cx.spawn(async move |this, cx| {
            let _ = rt
                .spawn(async move {
                    if is_tcp {
                        runtime.rotator_set_speed(sp).await;
                    } else {
                        let _ = runtime
                            .send_subchannel_bytes(ch, nrl_core::rotctld::gs232b_cmd_speed(sp))
                            .await;
                    }
                })
                .await;
            let _ = this.update(cx, |_s, cx| cx.notify());
        })
        .detach();
    }

    pub fn set_switch_subchannel(&mut self, ch: u8, cx: &mut Context<Self>) {
        self.config.antenna_switch.sub_channel = ch.clamp(1, 249);
        let _ = nrl_core::config::save(&self.handle, &self.config);
        cx.notify();
    }

    pub fn send_switch_preset(&mut self, payload: String, hex: bool, cx: &mut Context<Self>) {
        let bytes = if hex {
            let clean: String = payload.chars().filter(|c| c.is_ascii_hexdigit()).collect();
            let mut out = Vec::new();
            let b = clean.as_bytes();
            let mut i = 0;
            while i + 1 < b.len() {
                if let Ok(v) = u8::from_str_radix(&clean[i..i + 2], 16) {
                    out.push(v);
                }
                i += 2;
            }
            out
        } else {
            payload.into_bytes()
        };
        if bytes.is_empty() {
            return;
        }
        let ch = self.config.antenna_switch.sub_channel.clamp(1, 249);
        let rt = self.rt.clone();
        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move { runtime.send_subchannel_bytes(ch, bytes).await })
                .await;
            let _ = this.update(cx, |s, cx| {
                if let Ok(Err(e)) = res {
                    s.set_toast(e, true, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn toggle_subch_proxy(&mut self, cx: &mut Context<Self>) {
        let rt = self.rt.clone();
        let runtime = self.runtime.clone();
        if self.subch_proxy.running {
            cx.spawn(async move |this, cx| {
                let res = rt
                    .spawn(async move { runtime.stop_subch_proxy().await })
                    .await;
                let _ = this.update(cx, |s, cx| {
                    if let Ok(snap) = res {
                        s.subch_proxy = snap;
                    }
                    let msg = if s.zh() { "本地 TCP 映射已停止" } else { "Local TCP proxy stopped" };
                    s.set_toast(msg.to_string(), false, cx);
                    cx.notify();
                });
            })
            .detach();
            return;
        }
        let cfg = self.config.tcp_map.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move {
                    runtime
                        .start_subch_proxy(cfg.bind_addr, cfg.local_port, cfg.sub_channel)
                        .await
                })
                .await;
            let _ = this.update(cx, |s, cx| {
                match res {
                    Ok(Ok(snap)) => {
                        let msg = if s.zh() {
                            format!("TCP 映射已启动：{}:{} ⇄ ch={}", snap.bind_addr, snap.local_port, snap.sub_channel)
                        } else {
                            format!("TCP proxy started: {}:{} ⇄ ch={}", snap.bind_addr, snap.local_port, snap.sub_channel)
                        };
                        s.subch_proxy = snap;
                        s.set_toast(msg, false, cx);
                    }
                    Ok(Err(e)) => {
                        s.subch_proxy.last_error = e.clone();
                        s.set_toast(e, true, cx);
                    }
                    Err(e) => s.set_toast(e.to_string(), true, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn cw_send_macro(&mut self, template: &str, cx: &mut Context<Self>) {
        let base_call = parse_nrl_callsign_ssid(&self.config.callsign).0;
        let call = if base_call.trim().is_empty() {
            self.config.callsign.trim().to_ascii_uppercase()
        } else {
            base_call.trim().to_ascii_uppercase()
        };
        let text = template.replace("{CALL}", &call);
        self.cw_send_text(text, cx);
    }

    pub fn cw_send_text(&mut self, text: String, cx: &mut Context<Self>) {
        let trimmed = text.trim().to_string();
        if trimmed.is_empty() {
            return;
        }
        let rt = self.rt.clone();
        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move { runtime.cw_send_text(trimmed, None).await })
                .await;
            let _ = this.update(cx, |s, cx| {
                if let Ok(Err(e)) = res {
                    s.cw.last_error = e.clone();
                    s.set_toast(e, true, cx);
                } else if let Err(e) = res {
                    s.set_toast(e.to_string(), true, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn cw_abort(&mut self, cx: &mut Context<Self>) {
        let rt = self.rt.clone();
        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            let res = rt.spawn(async move { runtime.cw_abort().await }).await;
            let _ = this.update(cx, |s, cx| {
                if let Ok(Err(e)) = res {
                    s.cw.last_error = e.clone();
                    s.set_toast(e, true, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn cw_direct_key(&mut self, key_down: bool, cx: &mut Context<Self>) {
        let rt = self.rt.clone();
        let runtime = self.runtime.clone();
        self.cw.sending = key_down;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move { runtime.cw_direct_key(key_down).await })
                .await;
            let _ = this.update(cx, |s, cx| {
                if let Ok(Err(e)) = res {
                    s.cw.last_error = e.clone();
                    s.set_toast(e, true, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn cw_set_wpm(&mut self, delta: i8, cx: &mut Context<Self>) {
        let next = (self.cw.wpm as i16 + delta as i16).clamp(5, 45) as u8;
        self.cw.wpm = next;
        let lead = self.cw.lead_ms;
        let hang = self.cw.hang_ms;
        let auto_ptt = self.cw.auto_ptt;
        let sidetone = self.cw.sidetone_enabled;
        let rt = self.rt.clone();
        let runtime = self.runtime.clone();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move {
                    runtime
                        .cw_set_config(next, lead, hang, auto_ptt, sidetone)
                        .await
                })
                .await;
            let _ = this.update(cx, |s, cx| {
                if let Ok(Err(e)) = res {
                    s.cw.last_error = e;
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn cw_toggle_auto_ptt(&mut self, cx: &mut Context<Self>) {
        let next = !self.cw.auto_ptt;
        self.cw.auto_ptt = next;
        let wpm = self.cw.wpm;
        let lead = self.cw.lead_ms;
        let hang = self.cw.hang_ms;
        let sidetone = self.cw.sidetone_enabled;
        let rt = self.rt.clone();
        let runtime = self.runtime.clone();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move { runtime.cw_set_config(wpm, lead, hang, next, sidetone).await })
                .await;
            let _ = this.update(cx, |s, cx| {
                if let Ok(Err(e)) = res {
                    s.cw.last_error = e;
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn cw_toggle_sidetone(&mut self, cx: &mut Context<Self>) {
        let next = !self.cw.sidetone_enabled;
        self.cw.sidetone_enabled = next;
        let wpm = self.cw.wpm;
        let lead = self.cw.lead_ms;
        let hang = self.cw.hang_ms;
        let auto_ptt = self.cw.auto_ptt;
        let rt = self.rt.clone();
        let runtime = self.runtime.clone();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move { runtime.cw_set_config(wpm, lead, hang, auto_ptt, next).await })
                .await;
            let _ = this.update(cx, |s, cx| {
                if let Ok(Err(e)) = res {
                    s.cw.last_error = e;
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn cw_toggle_rx_decode(&mut self, cx: &mut Context<Self>) {
        let next = !self.cw.rx_decode_enabled;
        self.cw.rx_decode_enabled = next;
        let rt = self.rt.clone();
        let runtime = self.runtime.clone();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let _ = rt
                .spawn(async move { runtime.cw_set_rx_decode(next).await })
                .await;
            let _ = this.update(cx, |_s, cx| cx.notify());
        })
        .detach();
    }

    pub fn cw_clear_rx_text(&mut self, cx: &mut Context<Self>) {
        self.cw.rx_text.clear();
        let rt = self.rt.clone();
        let runtime = self.runtime.clone();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let _ = rt
                .spawn(async move { runtime.cw_clear_rx_text().await })
                .await;
            let _ = this.update(cx, |_s, cx| cx.notify());
        })
        .detach();
    }

    pub fn toggle_winkeyer(&mut self, cx: &mut Context<Self>) {
        let rt = self.rt.clone();
        let runtime = self.runtime.clone();
        if self.cw.winkeyer_running {
            cx.spawn(async move |this, cx| {
                let res = rt.spawn(async move { runtime.stop_winkeyer().await }).await;
                let _ = this.update(cx, |s, cx| {
                    if let Ok(snap) = res {
                        s.cw = snap;
                    }
                    let msg = if s.zh() {
                        "WinKeyer 服务已停止"
                    } else {
                        "WinKeyer server stopped"
                    };
                    s.set_toast(msg.to_string(), false, cx);
                    cx.notify();
                });
            })
            .detach();
            return;
        }
        let bind = self.config.cw.winkeyer_bind.clone();
        let port = self.config.cw.winkeyer_port;
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move { runtime.start_winkeyer(bind, port).await })
                .await;
            let _ = this.update(cx, |s, cx| {
                match res {
                    Ok(Ok(snap)) => {
                        let msg = if s.zh() {
                            format!(
                                "WinKeyer 已启动：{}:{} (N1MM+ / Log4OM)",
                                snap.winkeyer_bind, snap.winkeyer_port
                            )
                        } else {
                            format!(
                                "WinKeyer started: {}:{}",
                                snap.winkeyer_bind, snap.winkeyer_port
                            )
                        };
                        s.cw = snap;
                        s.set_toast(msg, false, cx);
                    }
                    Ok(Err(e)) => {
                        s.cw.last_error = e.clone();
                        s.set_toast(e, true, cx);
                    }
                    Err(e) => s.set_toast(e.to_string(), true, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn apply_digital_mode_state(
        &mut self,
        enabled: bool,
        in_dev: String,
        out_dev: String,
        tx_gain: f32,
        rx_gain: f32,
        cx: &mut Context<Self>,
    ) {
        let tx_g = tx_gain.clamp(0.1, 3.0);
        let rx_g = rx_gain.clamp(0.1, 3.0);
        self.config.digital_mode = enabled;
        self.config.digital_input_device = in_dev.clone();
        self.config.digital_output_device = out_dev.clone();
        self.config.digital_tx_gain = tx_g;
        self.config.digital_rx_gain = rx_g;
        cx.notify();

        let rt = self.rt.clone();
        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move {
                    runtime
                        .apply_digital_mode(enabled, in_dev, out_dev, tx_g, rx_g)
                        .await
                })
                .await;
            let _ = this.update(cx, |s, cx| {
                match res {
                    Ok(Ok(snap)) => {
                        s.nrl_snapshot = snap;
                        let msg = if enabled {
                            s.tr(
                                "已开启数字模式直通 (禁用 AEC/降噪/AGC · Opus Audio 40k)",
                                "Digital bypass enabled (AEC/NR/AGC off · Opus Audio 40k)",
                            )
                        } else {
                            s.tr(
                                "已关闭数字模式直通，恢复常规语音设备",
                                "Digital bypass disabled — voice devices restored",
                            )
                        };
                        s.set_toast(msg.to_string(), false, cx);
                    }
                    Ok(Err(e)) => s.set_toast(e, true, cx),
                    Err(e) => s.set_toast(e.to_string(), true, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn create_linux_virtual_audio(&mut self, cx: &mut Context<Self>) {
        match nrl_core::audio::create_linux_virtual_audio_pair() {
            Ok(msg) => {
                self.refresh_audio_devices(cx);
                self.set_toast(msg, false, cx);
            }
            Err(err) => {
                self.set_toast(err, true, cx);
            }
        }
    }

    pub fn poll_serial_snapshot(&mut self, cx: &mut Context<Self>) {
        let rt = self.rt.clone();
        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            if let Ok(snap) = rt.spawn(async move { runtime.serial_tunnel_snapshot().await }).await {
                let _ = this.update(cx, |s, cx| {
                    s.serial_tunnel = snap;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn select_serial_port(&mut self, port: String, cx: &mut Context<Self>) {
        self.serial.draft.port_name = port;
        self.serial.port_input_sync_dirty = true;
        cx.notify();
    }

    pub fn save_serial_config(&mut self, port_override: Option<String>, cx: &mut Context<Self>) {
        if let Some(p) = port_override {
            let trimmed = p.trim();
            if !trimmed.is_empty() {
                if self.serial.draft.mode == "virtual" && cfg!(unix) {
                    self.serial.draft.virtual_symlink = trimmed.to_string();
                } else {
                    self.serial.draft.port_name = trimmed.to_string();
                }
            }
        }
        let mut next = self.config.clone();
        next.serial_tunnel = self.serial.draft.clone();
        if let Err(err) = nrl_core::config::save(&self.handle, &next) {
            self.set_toast(err, true, cx);
            return;
        }
        self.config = next.clone();
        let rt = self.rt.clone();
        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            let _ = rt
                .spawn(async move { runtime.save_config_snapshot(&next).await })
                .await;
            let _ = this.update(cx, |s, cx| {
                s.set_toast(
                    s.tr("串口配置已保存", "Serial settings saved").to_string(),
                    false,
                    cx,
                );
                cx.notify();
            });
        })
        .detach();
    }

    pub fn start_serial_tunnel(&mut self, port_override: String, cx: &mut Context<Self>) {
        let trimmed = port_override.trim();
        if !trimmed.is_empty() {
            if self.serial.draft.mode == "virtual" && cfg!(unix) {
                self.serial.draft.virtual_symlink = trimmed.to_string();
            } else if self.serial.draft.mode != "tcp" {
                self.serial.draft.port_name = trimmed.to_string();
            }
        }
        if self.serial.draft.mode == "physical" && self.serial.draft.port_name.trim().is_empty() {
            self.set_toast(
                self.tr("请先选择或输入串口名称", "Select or enter a serial port").to_string(),
                true,
                cx,
            );
            return;
        }
        if self.serial.draft.mode == "virtual"
            && cfg!(target_os = "windows")
            && self.serial.draft.port_name.trim().is_empty()
        {
            self.set_toast(
                self.tr(
                    "请先选择 com0com 端口或输入虚拟 COM 名称",
                    "Select a com0com port or enter a virtual COM name",
                )
                .to_string(),
                true,
                cx,
            );
            return;
        }
        let cfg = self.serial.draft.clone();
        let mut next = self.config.clone();
        next.serial_tunnel = cfg.clone();
        if let Err(err) = nrl_core::config::save(&self.handle, &next) {
            self.set_toast(err, true, cx);
            return;
        }
        self.config = next;
        self.serial.busy = true;
        self.serial.last_rx_bytes = 0;
        self.serial.last_tx_bytes = 0;
        self.serial.rx_bps = 0;
        self.serial.tx_bps = 0;
        cx.notify();

        let rt = self.rt.clone();
        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move { runtime.start_serial_tunnel(cfg).await })
                .await;
            let _ = this.update(cx, |s, cx| {
                s.serial.busy = false;
                match res {
                    Ok(Ok(snap)) => {
                        s.serial_tunnel = snap;
                        s.set_toast(
                            s.tr("串口透传已启动", "Serial tunnel started").to_string(),
                            false,
                            cx,
                        );
                    }
                    Ok(Err(e)) => {
                        s.serial_tunnel.last_error = e.clone();
                        s.set_toast(e, true, cx);
                    }
                    Err(e) => {
                        s.set_toast(e.to_string(), true, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn stop_serial_tunnel(&mut self, cx: &mut Context<Self>) {
        self.serial.busy = true;
        cx.notify();
        let rt = self.rt.clone();
        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move { runtime.stop_serial_tunnel().await })
                .await;
            let _ = this.update(cx, |s, cx| {
                s.serial.busy = false;
                s.serial.rx_bps = 0;
                s.serial.tx_bps = 0;
                if let Ok(snap) = res {
                    s.serial_tunnel = snap;
                }
                s.set_toast(
                    s.tr("串口透传已停止", "Serial tunnel stopped").to_string(),
                    false,
                    cx,
                );
                cx.notify();
            });
        })
        .detach();
    }

    pub fn send_serial_manual(&mut self, raw: String, cx: &mut Context<Self>) {
        let bytes = if self.serial.send_hex {
            match parse_hex_bytes(&raw) {
                Ok(b) => b,
                Err(e) => {
                    self.set_toast(e, true, cx);
                    return;
                }
            }
        } else {
            let mut b = raw.into_bytes();
            if self.serial.append_crlf {
                b.extend_from_slice(b"\r\n");
            }
            b
        };
        if bytes.is_empty() {
            return;
        }
        let to_local = self.serial.send_to_local;
        if to_local && !self.serial_tunnel.running {
            self.set_toast(
                self.tr("请先启动本地串口透传", "Start serial tunnel first").to_string(),
                true,
                cx,
            );
            return;
        }
        let rt = self.rt.clone();
        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move {
                    if to_local {
                        runtime.write_serial_tunnel_data(&bytes).await;
                        Ok(())
                    } else {
                        runtime.send_serial_tunnel_bytes(bytes).await
                    }
                })
                .await;
            if let Ok(Err(e)) = res {
                let _ = this.update(cx, |s, cx| s.set_toast(e, true, cx));
            }
        })
        .detach();
    }

    pub fn apply_monitor_event(&mut self, ev: MonitorEvent) {
        match ev {
            MonitorEvent::Connecting => {
                self.monitor.connecting = true;
            }
            MonitorEvent::Connected => {
                self.monitor.connected = true;
                self.monitor.connecting = false;
                self.monitor.error.clear();
            }
            MonitorEvent::Disconnected { error } => {
                self.monitor.connected = false;
                self.monitor.connecting = false;
                self.monitor.rx_level = 0.0;
                self.monitor.audio_pulse_s = 0.0;
                self.monitor.spectrum.clear_target();
                if let Some(e) = error {
                    self.monitor.error = e;
                }
            }
            MonitorEvent::Snapshot {
                rooms,
                subscriptions,
                total_subs,
                connected_clients,
                online_devices,
            } => {
                self.monitor.rooms = rooms;
                if !subscriptions.is_empty() || self.monitor.subscribed_keys.is_empty() {
                    self.monitor.subscribed_keys = subscriptions.into_iter().collect();
                }
                self.monitor.total_subs = total_subs;
                self.monitor.connected_clients = connected_clients;
                self.monitor.online_devices = online_devices;
                self.reconcile_monitor_slots();
            }
            MonitorEvent::Rooms(rooms) => {
                self.monitor.rooms = rooms;
                self.reconcile_monitor_slots();
            }
            MonitorEvent::RoomStatePatch { room_key, raw } => {
                if let Some(existing) = self
                    .monitor
                    .rooms
                    .iter_mut()
                    .find(|r| r.room_key == room_key)
                {
                    if let Some(obj) = raw.as_object() {
                        existing.apply_patch(obj);
                    }
                } else if let Ok(mut room) = serde_json::from_value::<MonitorRoom>(raw) {
                    if room.room_key.trim().is_empty() {
                        room.room_key = room_key;
                    }
                    self.monitor.rooms.push(room);
                }
                self.reconcile_monitor_slots();
            }
            MonitorEvent::Subscriptions(subs) => {
                self.monitor.subscribed_keys = subs.into_iter().collect();
                self.reconcile_monitor_slots();
            }
            MonitorEvent::Stats {
                total_subs,
                connected_clients,
                online_devices,
            } => {
                self.monitor.total_subs = total_subs;
                self.monitor.connected_clients = connected_clients;
                self.monitor.online_devices = online_devices;
            }
            MonitorEvent::Error(msg) => {
                self.monitor.error = msg;
            }
            MonitorEvent::AudioFrame { level, spectrum } => {
                self.monitor.audio_pulse_s = 0.22;
                self.monitor.rx_level = level;
                self.monitor.rx_peak = self.monitor.rx_peak.max(level);
                self.monitor.spectrum.set_target(&spectrum, level);
            }
        }
    }

    pub fn switch_nrl_group(&mut self, group_id: i32, cx: &mut Context<Self>) {
        if !self.platform_logged_in {
            return;
        }
        let api_base = self.platform_api_base.clone();
        let token = self.platform_token.clone();
        let callsign = self.config.callsign.clone();
        let ssid = self.config.ssid;
        let rt = self.rt.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move {
                    platform::switch_group(api_base, token, callsign, ssid, group_id).await
                })
                .await;
            if let Ok(Ok(g)) = res {
                let _ = this.update(cx, |s, cx| {
                    s.platform_groups = g.groups;
                    s.platform_current_group_id = g.current_group_id;
                    s.cache_nrl_devices(g.devices);
                    let mut next = s.config.clone();
                    next.current_group_id = g.current_group_id;
                    let _ = nrl_core::config::save(&s.handle, &next);
                    s.config = next;
                    let key = norm_server_host(&s.config.server);
                    if let Some(entry) = s.nrl_server_auths.get_mut(&key) {
                        entry.current_group_id = g.current_group_id;
                        save_nrl_server_auths(s.handle.config_dir(), &s.nrl_server_auths);
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn cache_nrl_devices(&mut self, devices: Vec<PlatformDevice>) {
        for dev in &devices {
            let key = dev.cache_key();
            if !key.starts_with('-') {
                self.nrl_device_failed.remove(&key);
                self.nrl_device_cache.insert(key, dev.clone());
            }
        }
        self.platform_devices = devices;
    }

    pub fn clear_nrl_device_cache(&mut self) {
        self.platform_devices.clear();
        self.nrl_device_cache.clear();
        self.nrl_device_pending.clear();
        self.nrl_device_failed.clear();
    }

    pub fn lookup_nrl_device(&self, callsign: &str, ssid: u8) -> Option<&PlatformDevice> {
        let cs = callsign.trim().to_ascii_uppercase();
        if cs.is_empty() {
            return None;
        }
        let key = format!("{cs}-{ssid}");
        self.nrl_device_cache.get(&key)
    }

    pub fn format_nrl_record_meta(
        &self,
        dev: Option<&PlatformDevice>,
        is_self: bool,
    ) -> (String, String) {
        let badge = dev
            .and_then(|d| d.clean_model())
            .or_else(|| dev.and_then(|d| d.clean_name()))
            .map(str::to_string)
            .unwrap_or_else(|| {
                if is_self {
                    "NRL Pulse".to_string()
                } else {
                    String::new()
                }
            });

        let mut parts: Vec<String> = Vec::new();
        if let Some(qth) = dev.and_then(|d| d.clean_qth()) {
            parts.push(format!("QTH: {qth}"));
        }
        if let Some(name) = dev.and_then(|d| d.clean_name()) {
            if badge.is_empty() || !name.eq_ignore_ascii_case(&badge) {
                parts.push(name.to_string());
            }
        }
        if let Some(dmrid) = dev.and_then(|d| d.clean_dmrid()) {
            parts.push(format!("DMR {dmrid}"));
        }
        let srv_name = self.config.server_name.trim();
        if !srv_name.is_empty() {
            parts.push(srv_name.to_string());
        } else if parts.is_empty() && !self.config.server.trim().is_empty() {
            parts.push(format!("{}:{}", self.config.server.trim(), self.config.port));
        }

        (badge, parts.join(" · "))
    }

    pub fn refresh_nrl_group_devices(&mut self, group_id: i32, cx: &mut Context<Self>) {
        let server_or_base = if !self.platform_api_base.trim().is_empty() {
            self.platform_api_base.trim().to_string()
        } else {
            self.config.server.trim().to_string()
        };
        if server_or_base.is_empty() {
            return;
        }
        let target_host = norm_server_host(&self.config.server);
        let opt_token = {
            let t = self.platform_token.trim();
            if t.is_empty() {
                None
            } else {
                Some(t.to_string())
            }
        };
        let rt = self.rt.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move {
                    platform::fetch_group_devices_public(server_or_base, opt_token, group_id).await
                })
                .await;
            if let Ok(Ok(devices)) = res {
                let _ = this.update(cx, |s, cx| {
                    if norm_server_host(&s.config.server) != target_host {
                        return;
                    }
                    s.cache_nrl_devices(devices);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn ensure_nrl_device_loaded(
        &mut self,
        callsign: &str,
        ssid: u8,
        cx: &mut Context<Self>,
    ) {
        let cs_upper = callsign.trim().to_ascii_uppercase();
        if cs_upper.is_empty() || cs_upper == "N0CALL" {
            return;
        }
        let server_or_base = if !self.platform_api_base.trim().is_empty() {
            self.platform_api_base.trim().to_string()
        } else {
            self.config.server.trim().to_string()
        };
        if server_or_base.is_empty() {
            return;
        }
        let key = format!("{cs_upper}-{ssid}");
        if self.nrl_device_cache.contains_key(&key) || self.nrl_device_pending.contains(&key) {
            return;
        }
        if let Some(failed_at) = self.nrl_device_failed.get(&key) {
            if failed_at.elapsed() < std::time::Duration::from_secs(60) {
                return;
            }
        }
        self.nrl_device_pending.insert(key.clone());
        let target_host = norm_server_host(&self.config.server);
        let opt_token = {
            let t = self.platform_token.trim();
            if t.is_empty() {
                None
            } else {
                Some(t.to_string())
            }
        };
        let rt = self.rt.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move {
                    platform::fetch_device_info(server_or_base, opt_token, cs_upper, ssid).await
                })
                .await;
            let _ = this.update(cx, |s, cx| {
                if norm_server_host(&s.config.server) != target_host {
                    return;
                }
                s.nrl_device_pending.remove(&key);
                match res {
                    Ok(Ok(Some(dev))) => {
                        let dev_key = dev.cache_key();
                        s.nrl_device_failed.remove(&key);
                        s.nrl_device_failed.remove(&dev_key);
                        s.nrl_device_cache.insert(key.clone(), dev.clone());
                        if dev_key != key {
                            s.nrl_device_cache.insert(dev_key, dev.clone());
                        }
                        let mut updated = 0usize;
                        let mut to_save = Vec::new();
                        for rec in s.recordings.iter_mut() {
                            if updated >= 15 {
                                break;
                            }
                            if !rec.protocol.eq_ignore_ascii_case("NRL") {
                                continue;
                            }
                            if !rec.callsign.trim().eq_ignore_ascii_case(&key) {
                                continue;
                            }
                            let is_self = rec.side == "self";
                            let (bdg, det) = {
                                let badge = dev
                                    .clean_model()
                                    .or_else(|| dev.clean_name())
                                    .map(str::to_string)
                                    .unwrap_or_else(|| {
                                        if is_self {
                                            "NRL Pulse".to_string()
                                        } else {
                                            String::new()
                                        }
                                    });
                                let mut parts: Vec<String> = Vec::new();
                                if let Some(qth) = dev.clean_qth() {
                                    parts.push(format!("QTH: {qth}"));
                                }
                                if let Some(name) = dev.clean_name() {
                                    if badge.is_empty() || !name.eq_ignore_ascii_case(&badge) {
                                        parts.push(name.to_string());
                                    }
                                }
                                if let Some(dmrid) = dev.clean_dmrid() {
                                    parts.push(format!("DMR {dmrid}"));
                                }
                                let srv_name = s.config.server_name.trim();
                                if !srv_name.is_empty() {
                                    parts.push(srv_name.to_string());
                                } else if parts.is_empty() && !s.config.server.trim().is_empty() {
                                    parts.push(format!("{}:{}", s.config.server.trim(), s.config.port));
                                }
                                (badge, parts.join(" · "))
                            };
                            if rec.badge != bdg || rec.detail != det {
                                rec.badge = bdg;
                                rec.detail = det;
                                if !rec.file_path.trim().is_empty() {
                                    to_save.push(rec.clone());
                                }
                                updated += 1;
                            }
                        }
                        if !to_save.is_empty() {
                            let save_path = s.config.voice_save_path.clone();
                            s.rt.spawn_blocking(move || {
                                for item in to_save {
                                    nrl_core::recordings::save_recording_meta(&save_path, &item);
                                }
                            });
                        }
                        let is_own = dev.callsign.eq_ignore_ascii_case(&s.config.callsign)
                            && dev.ssid == s.config.ssid;
                        if is_own && !s.platform_logged_in && dev.group_id != s.platform_current_group_id {
                            s.platform_current_group_id = dev.group_id;
                            s.refresh_nrl_group_devices(dev.group_id, cx);
                        }
                        cx.notify();
                    }
                    _ => {
                        s.nrl_device_failed.insert(key, std::time::Instant::now());
                    }
                }
            });
        })
        .detach();
    }

    // ------------------------------------------------------------------ FMO
    pub fn connect_fmo_mqtt(&mut self, cx: &mut Context<Self>) {
        let rt = self.rt.clone();
        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move {
                    let _ = runtime.ensure_audio_running().await;
                    if let Some(fmo) = runtime.fmo_state().await {
                        fmo.connect_mqtt(false).await
                    } else {
                        Err("FMO 未初始化".into())
                    }
                })
                .await;
            if let Ok(Err(e)) = res {
                let _ = this.update(cx, |s, cx| s.set_toast(e, true, cx));
            }
        })
        .detach();
    }

    pub fn disconnect_fmo_mqtt(&mut self, cx: &mut Context<Self>) {
        let rt = self.rt.clone();
        let runtime = self.runtime.clone();
        cx.spawn(async move |_, _| {
            let _ = rt
                .spawn(async move {
                    if let Some(fmo) = runtime.fmo_state().await {
                        fmo.disconnect_mqtt().await;
                    }
                })
                .await;
        })
        .detach();
    }

    pub fn connect_fmo_aprs(&mut self, cx: &mut Context<Self>) {
        let rt = self.rt.clone();
        let runtime = self.runtime.clone();
        cx.spawn(async move |_, _| {
            let _ = rt
                .spawn(async move {
                    if let Some(fmo) = runtime.fmo_state().await {
                        fmo.auto_connect_aprs().await;
                    }
                })
                .await;
        })
        .detach();
    }

    pub fn disconnect_fmo_aprs(&mut self, cx: &mut Context<Self>) {
        let rt = self.rt.clone();
        let runtime = self.runtime.clone();
        cx.spawn(async move |_, _| {
            let _ = rt
                .spawn(async move {
                    if let Some(fmo) = runtime.fmo_state().await {
                        fmo.aprs_client.disconnect().await;
                    }
                })
                .await;
        })
        .detach();
    }

    pub fn toggle_fmo_mute(&mut self, cx: &mut Context<Self>) {
        self.fmo.rx_muted = !self.fmo.rx_muted;
        let muted = self.fmo.rx_muted;
        let rt = self.rt.clone();
        let runtime = self.runtime.clone();
        cx.spawn(async move |_, _| {
            let _ = rt
                .spawn(async move {
                    if let Some(fmo) = runtime.fmo_state().await {
                        *fmo.rx_play_enabled.lock().unwrap() = !muted;
                    }
                })
                .await;
        })
        .detach();
        cx.notify();
    }

    pub fn select_fmo_server(&mut self, srv: FmoServerItem, cx: &mut Context<Self>) {
        self.fmo.selected_key = srv.key.clone();
        self.fmo.server_host = srv.host.clone();
        self.fmo.server_port = srv.port;
        if !srv.name.trim().is_empty() {
            self.fmo.server_name = srv.name.clone();
        } else if !srv.callsign.trim().is_empty() {
            self.fmo.server_name = srv.callsign.clone();
        }
        cx.notify();
        let val = serde_json::json!({
            "key": srv.key,
            "name": srv.name,
            "callsign": srv.callsign,
            "host": srv.host,
            "port": srv.port,
            "online": srv.online,
            "total": srv.total,
            "cover_km": srv.cover_km,
        });
        let rt = self.rt.clone();
        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move {
                    let _ = runtime.ensure_audio_running().await;
                    if let Some(fmo) = runtime.fmo_state().await {
                        fmo.select_server(val).await;
                        fmo.connect_mqtt(false).await
                    } else {
                        Err("FMO 未初始化".into())
                    }
                })
                .await;
            if let Ok(Err(e)) = res {
                let _ = this.update(cx, |s, cx| s.set_toast(e, true, cx));
            }
        })
        .detach();
    }

    pub fn delete_fmo_server(&mut self, srv: FmoServerItem, cx: &mut Context<Self>) {
        let probe_key = srv.probe_key();
        let raw_key = if srv.key.is_empty() {
            probe_key.clone()
        } else {
            srv.key.clone()
        };
        self.fmo
            .servers
            .retain(|s| s.probe_key() != probe_key && (s.key.is_empty() || s.key != raw_key));
        self.fmo
            .favorites
            .retain(|s| s.probe_key() != probe_key && (s.key.is_empty() || s.key != raw_key));
        self.fmo.probes.remove(&probe_key);
        self.fmo.probes.remove(&raw_key);
        if self.hovered_fmo_server.as_deref() == Some(probe_key.as_str()) {
            self.hovered_fmo_server = None;
        }
        if self.fmo.selected_key == probe_key || self.fmo.selected_key == raw_key {
            self.fmo.selected_key.clear();
            self.fmo.server_name.clear();
            self.fmo.server_host.clear();
        }
        cx.notify();

        let rt = self.rt.clone();
        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            let favs = rt
                .spawn(async move {
                    if let Some(fmo) = runtime.fmo_state().await {
                        fmo.delete_server(&probe_key).await;
                        if raw_key != probe_key {
                            fmo.delete_server(&raw_key).await;
                        }
                        Some(fmo.favorites_list().await)
                    } else {
                        None
                    }
                })
                .await
                .ok()
                .flatten();
            let _ = this.update(cx, |s, cx| {
                if let Some(list) = favs {
                    s.fmo.favorites = list
                        .into_iter()
                        .filter_map(|v| serde_json::from_value(v).ok())
                        .collect();
                }
                s.set_toast(
                    s.tr("已删除 FMO 服务器", "FMO server deleted").to_string(),
                    false,
                    cx,
                );
            });
        })
        .detach();
    }

    pub fn probe_fmo_server(&mut self, key: String, cx: &mut Context<Self>) {
        let rt = self.rt.clone();
        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move {
                    if let Some(fmo) = runtime.fmo_state().await {
                        fmo.probe.probe_manual(&key).await
                    } else {
                        Err("FMO 未初始化".into())
                    }
                })
                .await;
            if let Ok(Err(e)) = res {
                let _ = this.update(cx, |s, cx| s.set_toast(e, true, cx));
            }
        })
        .detach();
    }

    pub fn probe_fmo_retry_failed(&mut self, cx: &mut Context<Self>) {
        let rt = self.rt.clone();
        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            let count = rt
                .spawn(async move {
                    if let Some(fmo) = runtime.fmo_state().await {
                        fmo.probe.probe_failed().await
                    } else {
                        0
                    }
                })
                .await
                .unwrap_or(0);
            let _ = this.update(cx, |s, cx| {
                let msg = if s.zh() {
                    format!("正在复验 {count} 台服务器")
                } else {
                    format!("Re-probing {count} servers")
                };
                s.set_toast(msg, false, cx);
            });
        })
        .detach();
    }

    pub fn toggle_fmo_favorite(&mut self, srv: FmoServerItem, cx: &mut Context<Self>) {
        let key = srv.probe_key();
        let already = self.fmo.is_favorited(&srv);
        let remove_key = if already {
            self.fmo
                .favorites
                .iter()
                .find(|fav| fav.probe_key() == key || (!srv.key.is_empty() && fav.key == srv.key))
                .map(|fav| {
                    if fav.key.is_empty() {
                        fav.probe_key()
                    } else {
                        fav.key.clone()
                    }
                })
                .unwrap_or_else(|| key.clone())
        } else {
            String::new()
        };
        let body = serde_json::json!({
            "key": if srv.key.is_empty() { key } else { srv.key },
            "name": srv.name,
            "callsign": srv.callsign,
            "host": srv.host,
            "port": if srv.port == 0 { 1883 } else { srv.port },
            "online": srv.online,
            "total": srv.total,
            "cover_km": srv.cover_km,
        });
        let rt = self.rt.clone();
        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            let favs = rt
                .spawn(async move {
                    if let Some(fmo) = runtime.fmo_state().await {
                        if already {
                            fmo.favorites_remove(&remove_key).await;
                        } else {
                            fmo.favorites_add(body).await;
                        }
                        Some(fmo.favorites_list().await)
                    } else {
                        None
                    }
                })
                .await;
            if let Ok(Some(list)) = favs {
                let _ = this.update(cx, |s, cx| {
                    s.fmo.favorites = list
                        .into_iter()
                        .filter_map(|v| serde_json::from_value(v).ok())
                        .collect();
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn import_fmo_cert(&mut self, slot: &'static str, cx: &mut Context<Self>) {
        let rt = self.rt.clone();
        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            let path = rfd::FileDialog::new()
                .add_filter("JSON", &["json"])
                .pick_file();
            let Some(path) = path else { return };
            let text = match std::fs::read_to_string(&path) {
                Ok(t) => t,
                Err(e) => {
                    let _ = this.update(cx, |s, cx| s.set_toast(e.to_string(), true, cx));
                    return;
                }
            };
            let res = rt
                .spawn(async move {
                    if let Some(fmo) = runtime.fmo_state().await {
                        let val: serde_json::Value =
                            serde_json::from_str(&text).map_err(|e| e.to_string())?;
                        fmo.cert_store.import_json(slot, val, "manual").await;
                        Ok::<_, String>(fmo.full_snapshot().await)
                    } else {
                        Err("FMO 未初始化".into())
                    }
                })
                .await;
            let _ = this.update(cx, |s, cx| {
                match res {
                    Ok(Ok(snap)) => {
                        apply_fmo_snapshot_json(&mut s.fmo, &snap);
                        s.set_toast(format!("{slot} 导入成功"), false, cx);
                    }
                    Ok(Err(e)) => s.set_toast(e, true, cx),
                    Err(e) => s.set_toast(e.to_string(), true, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn open_external_url(&mut self, url: &str, cx: &mut Context<Self>) {
        let url_str = url.trim();
        if url_str.is_empty() {
            return;
        }
        #[cfg(target_os = "windows")]
        let res = {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            std::process::Command::new("cmd")
                .args(["/C", "start", "", url_str])
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()
        };
        #[cfg(target_os = "macos")]
        let res = std::process::Command::new("open").arg(url_str).spawn();
        #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
        let res = std::process::Command::new("xdg-open").arg(url_str).spawn();
        if let Err(e) = res {
            let msg = if self.zh() {
                format!("无法打开链接：{e}")
            } else {
                format!("Failed to open URL: {e}")
            };
            self.set_toast(msg, true, cx);
        }
    }

    pub fn open_user_manual(&mut self, cx: &mut Context<Self>) {
        const EMBEDDED_USER_MANUAL_HTML: &str = include_str!("../../../docs/manual.html");
        let dir = self.handle.config_dir().join("docs");
        let target_dir = if std::fs::create_dir_all(&dir).is_ok() {
            dir
        } else {
            let fallback = std::env::temp_dir().join("nrl-pulse-docs");
            let _ = std::fs::create_dir_all(&fallback);
            fallback
        };
        let filename = format!("nrl-pulse-manual-v{}.html", env!("CARGO_PKG_VERSION"));
        let dest = target_dir.join(filename);
        if let Err(e) = std::fs::write(&dest, EMBEDDED_USER_MANUAL_HTML) {
            let msg = if self.zh() {
                format!("写入使用手册失败：{e}")
            } else {
                format!("Failed to write user manual: {e}")
            };
            self.set_toast(msg, true, cx);
            return;
        }
        let path_str = dest.to_string_lossy().to_string();
        #[cfg(target_os = "windows")]
        let res = {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            std::process::Command::new("cmd")
                .args(["/C", "start", "", &path_str])
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()
        };
        #[cfg(target_os = "macos")]
        let res = std::process::Command::new("open").arg(&path_str).spawn();
        #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
        let res = std::process::Command::new("xdg-open").arg(&path_str).spawn();
        match res {
            Ok(_) => {
                let msg = if self.zh() {
                    "已在浏览器中打开使用手册 (HTML)"
                } else {
                    "Opened user manual (HTML) in browser"
                };
                self.set_toast(msg.to_string(), false, cx);
            }
            Err(e) => {
                let msg = if self.zh() {
                    format!("无法打开使用手册：{e}")
                } else {
                    format!("Failed to open user manual: {e}")
                };
                self.set_toast(msg, true, cx);
            }
        }
    }

    pub fn check_for_updates(&mut self, silent: bool, cx: &mut Context<Self>) {
        if !nrl_core::updater::is_auto_update_enabled() {
            if !silent {
                let msg = if self.zh() {
                    "当前版本由应用商店自动管理更新"
                } else {
                    "Updates are managed by the app store"
                };
                self.set_toast(msg.to_string(), false, cx);
            }
            return;
        }
        if matches!(
            self.update_status,
            UpdateStatus::Checking | UpdateStatus::Downloading { .. } | UpdateStatus::Applying
        ) {
            return;
        }
        self.update_status = UpdateStatus::Checking;
        cx.notify();

        let rt = self.rt.clone();
        let cur = env!("CARGO_PKG_VERSION");
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move { nrl_core::updater::check_for_update(cur).await })
                .await
                .unwrap_or_else(|e| Err(format!("Update check task failed: {e}")));
            let _ = this.update(cx, |s, cx| {
                match res {
                    Ok(Some(info)) => {
                        let ver = info.latest_version.clone();
                        s.update_status = UpdateStatus::Available(info);
                        let msg = if s.zh() {
                            format!("发现新版本 v{ver}，可点击右下角或关于弹窗一键更新")
                        } else {
                            format!("Update v{ver} available — open About to install")
                        };
                        s.set_toast(msg, false, cx);
                    }
                    Ok(None) => {
                        s.update_status = UpdateStatus::UpToDate;
                        if !silent {
                            let msg = if s.zh() {
                                format!("当前已是最新版本 v{cur}")
                            } else {
                                format!("You are up to date (v{cur})")
                            };
                            s.set_toast(msg, false, cx);
                        }
                    }
                    Err(e) => {
                        if silent {
                            s.update_status = UpdateStatus::Idle;
                        } else {
                            s.update_status = UpdateStatus::Error(e.clone());
                            let msg = if s.zh() {
                                format!("检查更新失败：{e}")
                            } else {
                                format!("Update check failed: {e}")
                            };
                            s.set_toast(msg, true, cx);
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn install_available_update(&mut self, cx: &mut Context<Self>) {
        if !nrl_core::updater::is_auto_update_enabled() {
            return;
        }
        let info = match &self.update_status {
            UpdateStatus::Available(info) => info.clone(),
            _ => return,
        };
        let dl_bytes = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
        let total_bytes = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
        let dl_flag = dl_bytes.clone();
        let tot_flag = total_bytes.clone();

        self.update_status = UpdateStatus::Downloading {
            info: info.clone(),
            downloaded: 0,
            total: None,
        };
        cx.notify();

        let rt = self.rt.clone();
        let info_task = info.clone();
        let handle = rt.spawn(async move {
            nrl_core::updater::download_and_verify(&info_task, move |done, tot| {
                dl_flag.store(done, std::sync::atomic::Ordering::Relaxed);
                if let Some(t) = tot {
                    tot_flag.store(t, std::sync::atomic::Ordering::Relaxed);
                }
            })
            .await
        });

        cx.spawn(async move |this, cx| {
            let dl_res = loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(120))
                    .await;
                let done = dl_bytes.load(std::sync::atomic::Ordering::Relaxed);
                let tot_raw = total_bytes.load(std::sync::atomic::Ordering::Relaxed);
                let tot = if tot_raw > 0 { Some(tot_raw) } else { None };
                if handle.is_finished() {
                    break handle
                        .await
                        .unwrap_or_else(|e| Err(format!("Download task failed: {e}")));
                }
                let _ = this.update(cx, |s, cx| {
                    s.update_status = UpdateStatus::Downloading {
                        info: info.clone(),
                        downloaded: done,
                        total: tot,
                    };
                    cx.notify();
                });
            };

            match dl_res {
                Ok(path) => {
                    let _ = this.update(cx, |s, cx| {
                        s.update_status = UpdateStatus::Applying;
                        cx.notify();
                    });
                    match nrl_core::updater::apply_downloaded_update(&path) {
                        Ok(nrl_core::updater::UpdateApplyResult::RestartingNow) => {
                            let _ = this.update(cx, |s, cx| {
                                let msg = if s.zh() {
                                    "校验通过，正在安装更新并重启…"
                                } else {
                                    "Verified — installing update and restarting…"
                                };
                                s.set_toast(msg.to_string(), false, cx);
                                cx.notify();
                            });
                            cx.background_executor()
                                .timer(std::time::Duration::from_millis(250))
                                .await;
                            let _ = cx.update(|cx| cx.quit());
                        }
                        Ok(nrl_core::updater::UpdateApplyResult::OpenedInstaller(final_path)) => {
                            let pstr = final_path.to_string_lossy().to_string();
                            let _ = this.update(cx, |s, cx| {
                                s.update_status = UpdateStatus::ReadyToOpen(pstr.clone());
                                let msg = if s.zh() {
                                    format!("更新包已打开：{pstr}")
                                } else {
                                    format!("Update package opened: {pstr}")
                                };
                                s.set_toast(msg, false, cx);
                                cx.notify();
                            });
                        }
                        Err(err) => {
                            let _ = this.update(cx, |s, cx| {
                                s.update_status = UpdateStatus::Error(err.clone());
                                let msg = if s.zh() {
                                    format!("安装更新失败：{err}")
                                } else {
                                    format!("Failed to apply update: {err}")
                                };
                                s.set_toast(msg, true, cx);
                                cx.notify();
                            });
                        }
                    }
                }
                Err(err) => {
                    let _ = this.update(cx, |s, cx| {
                        s.update_status = UpdateStatus::Error(err.clone());
                        let msg = if s.zh() {
                            format!("下载更新失败：{err}")
                        } else {
                            format!("Download failed: {err}")
                        };
                        s.set_toast(msg, true, cx);
                        cx.notify();
                    });
                }
            }
        })
        .detach();
    }

    pub fn fmo_hamptt_login_and_install(
        &mut self,
        username: String,
        password: String,
        cx: &mut Context<Self>,
    ) {
        if self.fmo.hamptt_busy {
            return;
        }
        if username.trim().is_empty() || password.is_empty() {
            let msg = if self.zh() {
                "请输入 hamptt 账号（呼号/手机号）和密码".to_string()
            } else {
                "Please enter hamptt account and password".to_string()
            };
            self.fmo.hamptt_status = Some((msg.clone(), true));
            self.set_toast(msg, true, cx);
            return;
        }
        self.fmo.hamptt_busy = true;
        self.fmo.hamptt_status = None;
        cx.notify();

        let rt = self.rt.clone();
        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move {
                    let Some(fmo) = runtime.fmo_state().await else {
                        return Err("FMO 未初始化".to_string());
                    };
                    let msg =
                        nrl_core::fmo::activate::login_and_install(&fmo, &username, &password)
                            .await?;
                    fmo.ensure_aprs_task();
                    fmo.start_identity_watchdog();
                    Ok((msg, fmo.full_snapshot().await))
                })
                .await;
            let _ = this.update(cx, |s, cx| {
                s.fmo.hamptt_busy = false;
                match res {
                    Ok(Ok((msg, snap))) => {
                        apply_fmo_snapshot_json(&mut s.fmo, &snap);
                        s.fmo.hamptt_status = Some((msg.clone(), false));
                        s.set_toast(msg, false, cx);
                    }
                    Ok(Err(e)) => {
                        s.fmo.hamptt_status = Some((e.clone(), true));
                        s.set_toast(e, true, cx);
                    }
                    Err(e) => {
                        let msg = e.to_string();
                        s.fmo.hamptt_status = Some((msg.clone(), true));
                        s.set_toast(msg, true, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    // ------------------------------------------------------------------ DMR
    pub fn connect_dmr(&mut self, cx: &mut Context<Self>) {
        self.dmr_error.clear();
        let rt = self.rt.clone();
        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move {
                    let _ = runtime.ensure_audio_running().await;
                    if let Some(dmr) = runtime.dmr_state().await {
                        dmr.connect().await
                    } else {
                        Err("DMR 未初始化".into())
                    }
                })
                .await;
            let _ = this.update(cx, |s, cx| {
                match res {
                    Ok(Ok(snap)) => s.dmr_snapshot = snap,
                    Ok(Err(e)) => s.dmr_error = e,
                    Err(e) => s.dmr_error = e.to_string(),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn disconnect_dmr(&mut self, cx: &mut Context<Self>) {
        let rt = self.rt.clone();
        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move {
                    if let Some(dmr) = runtime.dmr_state().await {
                        Some(dmr.disconnect().await)
                    } else {
                        None
                    }
                })
                .await;
            if let Ok(Some(snap)) = res {
                let _ = this.update(cx, |s, cx| {
                    s.dmr_snapshot = snap;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn dmr_select_slot(&mut self, slot: u8, cx: &mut Context<Self>) {
        let rt = self.rt.clone();
        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            if let Ok(Some(snap)) = rt
                .spawn(async move {
                    if let Some(dmr) = runtime.dmr_state().await {
                        Some(dmr.select_slot(slot).await)
                    } else {
                        None
                    }
                })
                .await
            {
                let _ = this.update(cx, |s, cx| {
                    s.dmr_snapshot = snap;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn dmr_set_tg(&mut self, slot: u8, tg_id: u32, name: String, save_fav: bool, cx: &mut Context<Self>) {
        let rt = self.rt.clone();
        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move {
                    if let Some(dmr) = runtime.dmr_state().await {
                        dmr.set_talkgroup(slot, tg_id, name, save_fav).await
                    } else {
                        Err("DMR 未初始化".into())
                    }
                })
                .await;
            let _ = this.update(cx, |s, cx| {
                match res {
                    Ok(Ok(snap)) => s.dmr_snapshot = snap,
                    Ok(Err(e)) => s.dmr_error = e,
                    Err(e) => s.dmr_error = e.to_string(),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn dmr_toggle_dual_slot(&mut self, cx: &mut Context<Self>) {
        let next = !self.dmr_snapshot.config.dual_slot_monitor;
        let rt = self.rt.clone();
        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            if let Ok(Some(snap)) = rt
                .spawn(async move {
                    if let Some(dmr) = runtime.dmr_state().await {
                        Some(dmr.set_dual_slot_monitor(next).await)
                    } else {
                        None
                    }
                })
                .await
            {
                let _ = this.update(cx, |s, cx| {
                    s.dmr_snapshot = snap;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn dmr_toggle_rx_play(&mut self, cx: &mut Context<Self>) {
        let next = !self.dmr_snapshot.config.rx_play;
        let rt = self.rt.clone();
        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            if let Ok(Some(snap)) = rt
                .spawn(async move {
                    if let Some(dmr) = runtime.dmr_state().await {
                        Some(dmr.set_rx_play(next).await)
                    } else {
                        None
                    }
                })
                .await
            {
                let _ = this.update(cx, |s, cx| {
                    s.dmr_snapshot = snap;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn dmr_save_config(&mut self, cfg: nrl_core::dmr::DmrConfig, cx: &mut Context<Self>) {
        let rt = self.rt.clone();
        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move {
                    if let Some(dmr) = runtime.dmr_state().await {
                        dmr.save_config(cfg).await
                    } else {
                        Err("DMR 未初始化".into())
                    }
                })
                .await;
            let _ = this.update(cx, |s, cx| {
                match res {
                    Ok(Ok(snap)) => {
                        s.dmr_snapshot = snap;
                        s.dmr_error.clear();
                        s.set_toast(s.tr("DMR 配置已保存", "DMR config saved").to_string(), false, cx);
                    }
                    Ok(Err(e)) => s.dmr_error = e,
                    Err(e) => s.dmr_error = e.to_string(),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn dmr_update_radioid(&mut self, cx: &mut Context<Self>) {
        let rt = self.rt.clone();
        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move {
                    if let Some(dmr) = runtime.dmr_state().await {
                        dmr.update_radio_id().await
                    } else {
                        Err("DMR 未初始化".into())
                    }
                })
                .await;
            let _ = this.update(cx, |s, cx| {
                match res {
                    Ok(Ok(snap)) => {
                        s.dmr_snapshot = snap;
                        s.set_toast("RadioID 已更新".to_string(), false, cx);
                    }
                    Ok(Err(e)) => s.dmr_error = e,
                    Err(e) => s.dmr_error = e.to_string(),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn dmr_save_favorite(
        &mut self,
        old_id: Option<u32>,
        new_id: u32,
        name: String,
        cx: &mut Context<Self>,
    ) {
        if new_id == 0 {
            self.set_toast(
                self.tr("请输入有效的 TG 号码", "Enter a valid TG ID")
                    .to_string(),
                true,
                cx,
            );
            return;
        }
        let trimmed = name.trim().to_string();
        let mut favs = self.dmr_snapshot.config.favorite_talkgroups.clone();
        if let Some(orig_id) = old_id {
            if new_id != orig_id {
                favs.retain(|t| t.id != new_id);
            }
            if let Some(item) = favs.iter_mut().find(|t| t.id == orig_id) {
                item.id = new_id;
                item.name = trimmed;
            } else {
                favs.push(DmrTalkgroup {
                    id: new_id,
                    name: trimmed,
                });
            }
        } else if let Some(item) = favs.iter_mut().find(|t| t.id == new_id) {
            item.name = trimmed;
        } else {
            favs.push(DmrTalkgroup {
                id: new_id,
                name: trimmed,
            });
        }
        self.dmr_editing_tg_id = None;
        let rt = self.rt.clone();
        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move {
                    if let Some(dmr) = runtime.dmr_state().await {
                        dmr.set_favorites(favs).await
                    } else {
                        Err("DMR 未初始化".into())
                    }
                })
                .await;
            let _ = this.update(cx, |s, cx| {
                match res {
                    Ok(Ok(snap)) => {
                        s.dmr_snapshot = snap;
                        s.set_toast(
                            s.tr("常用组已保存", "Favorite TG saved").to_string(),
                            false,
                            cx,
                        );
                    }
                    Ok(Err(e)) => s.set_toast(e, true, cx),
                    Err(e) => s.set_toast(e.to_string(), true, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn dmr_delete_favorite(&mut self, tg_id: u32, cx: &mut Context<Self>) {
        if self.dmr_editing_tg_id == Some(tg_id) {
            self.dmr_editing_tg_id = None;
        }
        if self.hovered_dmr_tg_id == Some(tg_id) {
            self.hovered_dmr_tg_id = None;
        }
        let favs: Vec<DmrTalkgroup> = self
            .dmr_snapshot
            .config
            .favorite_talkgroups
            .iter()
            .filter(|t| t.id != tg_id)
            .cloned()
            .collect();
        let rt = self.rt.clone();
        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(snap)) = rt
                .spawn(async move {
                    if let Some(dmr) = runtime.dmr_state().await {
                        dmr.set_favorites(favs).await
                    } else {
                        Err("DMR 未初始化".into())
                    }
                })
                .await
            {
                let _ = this.update(cx, |s, cx| {
                    s.dmr_snapshot = snap;
                    cx.notify();
                });
            }
        })
        .detach();
    }
}

fn load_nrl_favorites(dir: &Path) -> Vec<PlatformServer> {
    std::fs::read_to_string(dir.join("nrl_favorites.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_nrl_favorites(dir: &Path, favs: &[PlatformServer]) {
    let _ = std::fs::create_dir_all(dir);
    if let Ok(raw) = serde_json::to_string_pretty(favs) {
        let _ = std::fs::write(dir.join("nrl_favorites.json"), raw);
    }
}

fn load_nrl_server_auths(dir: &Path) -> HashMap<String, NrlServerAuth> {
    std::fs::read_to_string(dir.join("nrl_server_auth.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_nrl_server_auths(dir: &Path, auths: &HashMap<String, NrlServerAuth>) {
    let _ = std::fs::create_dir_all(dir);
    if let Ok(raw) = serde_json::to_string_pretty(auths) {
        let _ = std::fs::write(dir.join("nrl_server_auth.json"), raw);
    }
}

fn load_ui_prefs(dir: &Path) -> UiPrefs {
    std::fs::read_to_string(dir.join("ui_prefs.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_ui_prefs(dir: &Path, prefs: &UiPrefs) {
    let _ = std::fs::create_dir_all(dir);
    if let Ok(raw) = serde_json::to_string_pretty(prefs) {
        let _ = std::fs::write(dir.join("ui_prefs.json"), raw);
    }
}

fn apply_fmo_snapshot_json(f: &mut FmoViewState, v: &serde_json::Value) {
    if let Some(cs) = v.pointer("/identity/callsign").and_then(|x| x.as_str()) {
        f.callsign = cs.to_string();
    }
    if let Some(uid) = v.pointer("/identity/uid").and_then(|x| x.as_u64()) {
        f.uid = uid as u32;
    }
    if let Some(pc) = v.get("passcode").and_then(|x| x.as_str()) {
        f.passcode = pc.to_string();
    } else if let Some(pc) = v.get("passcode").and_then(|x| x.as_u64()) {
        f.passcode = pc.to_string();
    }
    if let Some(h) = v.get("aprsHost").and_then(|x| x.as_str()) {
        f.aprs_host = h.to_string();
    }
    if let Some(s) = v.get("aprsState").and_then(|x| x.as_str()) {
        f.aprs_state = s.to_string();
    }
    if let Some(s) = v.get("aprsTxState").and_then(|x| x.as_str()) {
        f.aprs_tx_state = s.to_string();
    }
    if let Some(s) = v.get("mqttState").and_then(|x| x.as_str()) {
        f.mqtt_state = s.to_string();
    }
    if let Some(arr) = v.get("certs").and_then(|x| x.as_array()) {
        f.cert_names = arr
            .iter()
            .filter_map(|c| c.get("name").and_then(|n| n.as_str()).map(|s| s.to_string()))
            .collect();
    }
    if let Some(arr) = v.get("servers").and_then(|x| x.as_array()) {
        f.servers = arr
            .iter()
            .filter_map(|x| serde_json::from_value(x.clone()).ok())
            .collect();
    }
    if let Some(probes) = v.get("probes") {
        f.probes.clear();
        apply_fmo_probes_map(f, probes);
    }
    if let Some(arr) = v.get("clients").and_then(|x| x.as_array()) {
        f.clients = arr
            .iter()
            .filter_map(|x| serde_json::from_value(x.clone()).ok())
            .collect();
    }
    if let Some(sel) = v.get("selectedServer") {
        if let Some(k) = sel.get("key").and_then(|x| x.as_str()) {
            f.selected_key = k.to_string();
        }
        if let Some(n) = sel.get("name").and_then(|x| x.as_str()) {
            f.server_name = n.to_string();
        }
        if let Some(h) = sel.get("host").and_then(|x| x.as_str()) {
            f.server_host = h.to_string();
        }
        if let Some(p) = sel.get("port").and_then(|x| x.as_u64()) {
            f.server_port = p as u16;
        }
    }
}

fn apply_fmo_stats_json(f: &mut FmoViewState, v: &serde_json::Value) {
    if let Some(x) = v.get("latencyMs").and_then(|x| x.as_u64()) {
        f.latency_ms = x as u32;
    }
    if let Some(x) = v.get("jitterMs").and_then(|x| x.as_u64()) {
        f.jitter_ms = x as u32;
    }
    if let Some(x) = v.get("packetLoss").and_then(|x| x.as_f64()) {
        f.packet_loss = x as f32;
    }
    if let Some(x) = v.get("queuedFrames").and_then(|x| x.as_u64()) {
        f.queued_frames = x as u32;
    }
    if let Some(x) = v.get("rxLevel").and_then(|x| x.as_f64()) {
        f.rx_level = x as f32;
    }
    if let Some(x) = v.get("txLevel").and_then(|x| x.as_f64()) {
        f.tx_level = x as f32;
    }
    if let Some(x) = v.get("rxFrames").and_then(|x| x.as_u64()) {
        f.rx_frames = x;
    }
    if let Some(x) = v.get("txFrames").and_then(|x| x.as_u64()) {
        f.tx_frames = x;
    }
    if let Some(x) = v.get("serverInfo").and_then(|x| x.as_u64()) {
        f.server_info_cnt = x;
    }
    if let Some(x) = v.get("rxText").and_then(|x| x.as_u64()) {
        f.rx_text_cnt = x;
    }
    if let Some(s) = v.get("mqttState").and_then(|x| x.as_str()).filter(|s| !s.is_empty()) {
        f.mqtt_state = s.to_string();
    }
    if let Some(s) = v.get("aprsState").and_then(|x| x.as_str()).filter(|s| !s.is_empty()) {
        f.aprs_state = s.to_string();
    }
    if let Some(s) = v.get("aprsTxState").and_then(|x| x.as_str()).filter(|s| !s.is_empty()) {
        f.aprs_tx_state = s.to_string();
    }
    if let Some(n) = v.get("serverName").and_then(|x| x.as_str()).filter(|s| !s.trim().is_empty()) {
        f.server_name = n.trim().to_string();
    }
    if let Some(h) = v.get("serverHost").and_then(|x| x.as_str()).filter(|s| !s.trim().is_empty()) {
        f.server_host = h.trim().to_string();
    }
    if let Some(p) = v.get("serverPort").and_then(|x| x.as_u64()).filter(|p| *p > 0) {
        f.server_port = p as u16;
    }
    if let Some(x) = v.get("activeSpeaker").and_then(|x| x.as_str()) {
        f.active_speaker = x.to_string();
    }
    if let Some(c) = v.get("rxCodec").and_then(|x| x.as_str()).filter(|s| !s.trim().is_empty()) {
        f.rx_codec = c.trim().to_uppercase();
    }
    if let Some(x) = v.get("speakerAprsFor").and_then(|x| x.as_str()) {
        f.speaker_aprs_for = x.to_string();
    }
    if let Some(arr) = v.get("speakerAprsDevices") {
        if let Ok(devs) = serde_json::from_value::<Vec<FmoAprsDevice>>(arr.clone()) {
            f.speaker_aprs_devices = devs;
        }
    }
    if let Some(arr) = v.get("rxSpectrum").and_then(|x| x.as_array()) {
        f.rx_spectrum = arr.iter().filter_map(|n| n.as_f64().map(|v| v as f32)).collect();
    }
    let has_geo = v.get("speakerGrid").is_some()
        || v.get("speakerDistanceKm").is_some()
        || v.get("speakerCompass").is_some();
    if has_geo {
        let grid = v.get("speakerGrid").and_then(|x| x.as_str()).unwrap_or("");
        let dist = v.get("speakerDistanceKm").and_then(|x| x.as_f64());
        let comp = v.get("speakerCompass").and_then(|x| x.as_str()).unwrap_or("");
        let mut parts = Vec::new();
        if !grid.is_empty() {
            parts.push(grid.to_string());
        }
        if let Some(d) = dist {
            parts.push(format!("{d:.0} km"));
        }
        if !comp.is_empty() {
            parts.push(comp.to_string());
        }
        f.speaker_geo_line = parts.join(" · ");
    }
}

fn apply_fmo_probes_map(f: &mut FmoViewState, probes_val: &serde_json::Value) {
    if let Some(obj) = probes_val.as_object() {
        for (k, rec) in obj {
            let status = rec
                .get("status")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            let error = rec
                .get("error")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            f.probes.insert(k.clone(), FmoProbeInfo { status, error });
        }
    }
}

fn apply_fmo_event(f: &mut FmoViewState, v: &serde_json::Value) {
    let ty = v.get("type").and_then(|x| x.as_str()).unwrap_or("");
    match ty {
        "stats" | "speaker_aprs" => apply_fmo_stats_json(f, v),
        "mqtt_state" => {
            if let Some(s) = v.get("state").and_then(|x| x.as_str()) {
                f.mqtt_state = s.to_string();
            }
            if let Some(d) = v.get("detail").and_then(|x| x.as_str()) {
                f.mqtt_detail = d.to_string();
            }
        }
        "aprs_state" => {
            if let Some(s) = v.get("state").and_then(|x| x.as_str()) {
                f.aprs_state = s.to_string();
            }
        }
        "aprs_tx_state" => {
            if let Some(s) = v.get("state").and_then(|x| x.as_str()) {
                f.aprs_tx_state = s.to_string();
            }
        }
        "servers" => {
            if let Some(arr) = v.get("servers").and_then(|x| x.as_array()) {
                f.servers = arr
                    .iter()
                    .filter_map(|x| serde_json::from_value(x.clone()).ok())
                    .collect();
                if f.server_name.trim().is_empty()
                    || f.server_name.trim().eq_ignore_ascii_case(f.server_host.trim())
                {
                    let resolved = f.resolved_server_name();
                    if !resolved.is_empty() {
                        f.server_name = resolved;
                    }
                }
            }
        }
        "clients" => {
            if let Some(arr) = v.get("clients").and_then(|x| x.as_array()) {
                f.clients = arr
                    .iter()
                    .filter_map(|x| serde_json::from_value(x.clone()).ok())
                    .collect();
            }
        }
        "probe_results" => {
            if let Some(probes) = v.get("probes") {
                f.probes.clear();
                apply_fmo_probes_map(f, probes);
            }
        }
        "probe_update" | "probe" => {
            if let Some(k) = v.get("key").and_then(|x| x.as_str()) {
                let status = v
                    .get("status")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string();
                let error = v
                    .get("error")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string();
                f.probes.insert(k.to_string(), FmoProbeInfo { status, error });
            }
        }
        "qso_state" => {
            if let Some(p) = v.get("phase").and_then(|x| x.as_str()) {
                f.qso_phase = p.to_string();
            }
            if let Some(p) = v.get("peer").and_then(|x| x.as_str()) {
                f.qso_peer = p.to_string();
            }
        }
        "snapshot" => apply_fmo_snapshot_json(f, v),
        _ => {}
    }
}

pub fn short_id(prefix: &'static str, i: usize) -> SharedString {
    format!("{prefix}-{i}").into()
}

fn parse_hex_bytes(input: &str) -> Result<Vec<u8>, String> {
    let cleaned: String = input
        .chars()
        .filter(|c| !c.is_whitespace() && *c != ',' && *c != '-')
        .collect();
    if cleaned.is_empty() {
        return Ok(Vec::new());
    }
    if cleaned.len() % 2 != 0 {
        return Err("HEX 字符长度必须为偶数".into());
    }
    let mut out = Vec::with_capacity(cleaned.len() / 2);
    for i in (0..cleaned.len()).step_by(2) {
        let byte = u8::from_str_radix(&cleaned[i..i + 2], 16)
            .map_err(|_| format!("无效的 HEX 字节: {}", &cleaned[i..i + 2]))?;
        out.push(byte);
    }
    Ok(out)
}

fn encode_civ_freq_bcd(freq_hz: u64) -> [u8; 5] {
    let mut rem = freq_hz;
    let mut out = [0u8; 5];
    for byte in &mut out {
        let lo = (rem % 10) as u8;
        rem /= 10;
        let hi = (rem % 10) as u8;
        rem /= 10;
        *byte = (hi << 4) | lo;
    }
    out
}
