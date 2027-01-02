use crate::events::CoreHandle as AppHandle;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

fn default_true() -> bool {
    true
}

fn default_loopback_bind() -> String {
    "127.0.0.1".into()
}

fn default_tcp_port() -> u16 {
    6012
}

fn default_rigctld_port() -> u16 {
    4532
}

fn default_rigctld_civ() -> u8 {
    0x94
}

fn default_gain() -> f32 {
    1.0
}

fn default_virtual_symlink() -> String {
    #[cfg(unix)]
    {
        "/tmp/nrl-com0".into()
    }
    #[cfg(not(unix))]
    {
        String::new()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SerialTunnelConfig {
    /// "physical" | "virtual" | "tcp"
    pub mode: String,
    pub auto_start: bool,
    pub port_name: String,
    pub baud_rate: u32,
    pub data_bits: u8,
    pub parity: String,
    pub stop_bits: String,
    pub flow_control: String,
    #[serde(default = "default_loopback_bind")]
    pub tcp_bind: String,
    #[serde(default = "default_tcp_port")]
    pub tcp_port: u16,
    #[serde(default)]
    pub rfc2217: bool,
    #[serde(default)]
    pub rts_dtr_ptt: bool,
    #[serde(default = "default_virtual_symlink")]
    pub virtual_symlink: String,
}

impl Default for SerialTunnelConfig {
    fn default() -> Self {
        Self {
            mode: "physical".into(),
            auto_start: false,
            port_name: String::new(),
            baud_rate: 115_200,
            data_bits: 8,
            parity: "none".into(),
            stop_bits: "one".into(),
            flow_control: "none".into(),
            tcp_bind: default_loopback_bind(),
            tcp_port: default_tcp_port(),
            rfc2217: false,
            rts_dtr_ptt: false,
            virtual_symlink: default_virtual_symlink(),
        }
    }
}

fn default_rotctld_port() -> u16 {
    4533
}

fn default_subch_1() -> u8 {
    1
}

fn default_subch_2() -> u8 {
    2
}

fn default_rotator_speed() -> u8 {
    2
}

fn default_rotator_transport() -> String {
    "nrl".into()
}

fn default_proxy_port() -> u16 {
    4002
}

fn default_cw_wpm() -> u8 {
    20
}

fn default_cw_lead_ms() -> u16 {
    20
}

fn default_cw_hang_ms() -> u16 {
    300
}

fn default_cw_tone_hz() -> u16 {
    700
}

fn default_winkeyer_port() -> u16 {
    4534
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CwConfig {
    pub wpm: u8,
    pub lead_ms: u16,
    pub hang_ms: u16,
    pub auto_ptt: bool,
    pub sidetone_enabled: bool,
    pub sidetone_hz: u16,
    pub rx_decode_enabled: bool,
    pub winkeyer_bind: String,
    pub winkeyer_port: u16,
}

impl Default for CwConfig {
    fn default() -> Self {
        Self {
            wpm: default_cw_wpm(),
            lead_ms: default_cw_lead_ms(),
            hang_ms: default_cw_hang_ms(),
            auto_ptt: true,
            sidetone_enabled: true,
            sidetone_hz: default_cw_tone_hz(),
            rx_decode_enabled: false,
            winkeyer_bind: default_loopback_bind(),
            winkeyer_port: default_winkeyer_port(),
        }
    }
}

fn default_switch_presets() -> Vec<SwitchPreset> {
    vec![
        SwitchPreset {
            label: "ANT 1".into(),
            payload: "ANT1\r".into(),
            hex: false,
        },
        SwitchPreset {
            label: "ANT 2".into(),
            payload: "ANT2\r".into(),
            hex: false,
        },
        SwitchPreset {
            label: "ANT 3".into(),
            payload: "ANT3\r".into(),
            hex: false,
        },
        SwitchPreset {
            label: "ANT 4".into(),
            payload: "ANT4\r".into(),
            hex: false,
        },
    ]
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct RotatorConfig {
    pub bind_addr: String,
    pub port: u16,
    pub transport: String, // "nrl" | "tcp"
    pub sub_channel: u8,
    pub direct_host: String,
    pub direct_port: u16,
    pub my_grid: String,
    pub speed: u8,
}

impl Default for RotatorConfig {
    fn default() -> Self {
        Self {
            bind_addr: default_loopback_bind(),
            port: default_rotctld_port(),
            transport: default_rotator_transport(),
            sub_channel: default_subch_1(),
            direct_host: String::new(),
            direct_port: 4001,
            my_grid: String::new(),
            speed: default_rotator_speed(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SwitchPreset {
    pub label: String,
    pub payload: String,
    pub hex: bool,
}

impl Default for SwitchPreset {
    fn default() -> Self {
        Self {
            label: "ANT 1".into(),
            payload: "ANT1\r".into(),
            hex: false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SwitchConfig {
    pub sub_channel: u8,
    pub presets: Vec<SwitchPreset>,
}

impl Default for SwitchConfig {
    fn default() -> Self {
        Self {
            sub_channel: default_subch_2(),
            presets: default_switch_presets(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TcpMapConfig {
    pub bind_addr: String,
    pub local_port: u16,
    pub sub_channel: u8,
}

impl Default for TcpMapConfig {
    fn default() -> Self {
        Self {
            bind_addr: default_loopback_bind(),
            local_port: default_proxy_port(),
            sub_channel: default_subch_2(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct RuntimeConfig {
    /// "nrl" | "fmo"：当前协议
    pub protocol: String,
    /// "alaw" | "opus"：NRL 语音编码（type 8 = opus）
    pub voice_codec: String,
    /// "adpcm" | "opus"：FMO 语音编码
    pub fmo_voice_mode: String,
    /// FMO 独立呼号（为空时从证书读取）
    pub fmo_callsign: String,
    pub server: String,
    pub port: u16,
    pub server_name: String,
    pub auth_server: String,
    pub auth_server_name: String,
    pub api_base: String,
    pub auth_token: String,
    pub login_username: String,
    pub callsign: String,
    pub ssid: u8,
    pub room_name: String,
    pub current_group_id: i32,
    pub volume: f32,
    pub ptt_key: String,
    pub voice_save_path: String,
    #[serde(default)]
    pub input_device: String,
    #[serde(default)]
    pub output_device: String,
    #[serde(default = "default_true")]
    pub record_nrl: bool,
    #[serde(default = "default_true")]
    pub record_wall: bool,
    #[serde(default = "default_true")]
    pub record_fmo: bool,
    #[serde(default = "default_true")]
    pub record_dmr: bool,
    #[serde(default)]
    pub digital_mode: bool,
    #[serde(default)]
    pub digital_input_device: String,
    #[serde(default)]
    pub digital_output_device: String,
    #[serde(default = "default_gain")]
    pub digital_tx_gain: f32,
    #[serde(default = "default_gain")]
    pub digital_rx_gain: f32,
    #[serde(default = "default_loopback_bind")]
    pub rigctld_bind: String,
    #[serde(default = "default_rigctld_port")]
    pub rigctld_port: u16,
    #[serde(default = "default_rigctld_civ")]
    pub rigctld_civ_addr: u8,
    #[serde(default = "default_true")]
    pub rigctld_link_nrl_ptt: bool,
    pub serial_tunnel: SerialTunnelConfig,
    #[serde(default)]
    pub rotator: RotatorConfig,
    #[serde(default)]
    pub antenna_switch: SwitchConfig,
    #[serde(default)]
    pub tcp_map: TcpMapConfig,
    #[serde(default)]
    pub cw: CwConfig,
}

impl RuntimeConfig {
    pub fn is_recording_enabled(&self, protocol: &str) -> bool {
        match protocol.trim().to_ascii_lowercase().as_str() {
            "nrl" => self.record_nrl,
            "wall" | "monitor" => self.record_wall,
            "fmo" => self.record_fmo,
            "dmr" => self.record_dmr,
            _ => true,
        }
    }
}

impl Default for RuntimeConfig {
    fn default() -> Self {
        Self {
            protocol: "nrl".into(),
            voice_codec: "alaw".into(),
            fmo_voice_mode: "opus".into(),
            fmo_callsign: String::new(),
            server: "127.0.0.1".into(),
            port: 10024,
            server_name: "Local".into(),
            auth_server: String::new(),
            auth_server_name: String::new(),
            api_base: String::new(),
            auth_token: String::new(),
            login_username: String::new(),
            callsign: "B1NRL".into(),
            ssid: 110,
            room_name: "NRL East Hub".into(),
            current_group_id: 0,
            volume: 1.0,
            ptt_key: "Space".into(),
            voice_save_path: String::new(),
            input_device: String::new(),
            output_device: String::new(),
            record_nrl: true,
            record_wall: true,
            record_fmo: true,
            record_dmr: true,
            digital_mode: false,
            digital_input_device: String::new(),
            digital_output_device: String::new(),
            digital_tx_gain: 1.0,
            digital_rx_gain: 1.0,
            rigctld_bind: default_loopback_bind(),
            rigctld_port: default_rigctld_port(),
            rigctld_civ_addr: default_rigctld_civ(),
            rigctld_link_nrl_ptt: true,
            serial_tunnel: SerialTunnelConfig::default(),
            rotator: RotatorConfig::default(),
            antenna_switch: SwitchConfig::default(),
            tcp_map: TcpMapConfig::default(),
            cw: CwConfig::default(),
        }
    }
}

pub fn load_or_default(app: &AppHandle) -> RuntimeConfig {
    let path = config_path(app);
    let mut config = std::fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str::<RuntimeConfig>(&raw).ok())
        .unwrap_or_default();
    config.ssid = 110;
    if config.ptt_key.trim().is_empty() {
        config.ptt_key = "Space".into();
    }
    normalize_config(&mut config);
    config
}

pub fn save(app: &AppHandle, config: &RuntimeConfig) -> Result<(), String> {
    let path = config_path(app);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
    }
    let mut normalized = config.clone();
    normalized.callsign = normalize_callsign(&config.callsign)?;
    normalized.ssid = 110;
    if normalized.ptt_key.trim().is_empty() {
        normalized.ptt_key = "Space".into();
    }
    normalize_config(&mut normalized);
    let raw = serde_json::to_string_pretty(&normalized).map_err(|err| err.to_string())?;
    std::fs::write(path, raw).map_err(|err| err.to_string())
}

fn normalize_config(config: &mut RuntimeConfig) {
    if config.protocol != "fmo" {
        config.protocol = "nrl".into();
    }
    if config.voice_codec != "opus" {
        config.voice_codec = "alaw".into();
    }
    if config.fmo_voice_mode != "adpcm" {
        config.fmo_voice_mode = "opus".into();
    }
    config.digital_tx_gain = config.digital_tx_gain.clamp(0.1, 3.0);
    config.digital_rx_gain = config.digital_rx_gain.clamp(0.1, 3.0);
    if config.rigctld_bind.trim().is_empty() {
        config.rigctld_bind = default_loopback_bind();
    }
    if config.rigctld_port == 0 {
        config.rigctld_port = default_rigctld_port();
    }
    if config.rotator.bind_addr.trim().is_empty() {
        config.rotator.bind_addr = default_loopback_bind();
    }
    if config.rotator.port == 0 {
        config.rotator.port = default_rotctld_port();
    }
    if config.rotator.transport != "tcp" {
        config.rotator.transport = "nrl".into();
    }
    config.rotator.sub_channel = config.rotator.sub_channel.clamp(1, 249);
    config.rotator.speed = config.rotator.speed.clamp(1, 4);
    config.antenna_switch.sub_channel = config.antenna_switch.sub_channel.clamp(1, 249);
    if config.antenna_switch.presets.is_empty() {
        config.antenna_switch.presets = default_switch_presets();
    }
    if config.tcp_map.bind_addr.trim().is_empty() {
        config.tcp_map.bind_addr = default_loopback_bind();
    }
    if config.tcp_map.local_port == 0 {
        config.tcp_map.local_port = default_proxy_port();
    }
    config.tcp_map.sub_channel = config.tcp_map.sub_channel.clamp(1, 249);
    config.cw.wpm = config.cw.wpm.clamp(5, 45);
    config.cw.lead_ms = config.cw.lead_ms.min(500);
    config.cw.hang_ms = config.cw.hang_ms.min(3000);
    config.cw.sidetone_hz = config.cw.sidetone_hz.clamp(350, 1200);
    if config.cw.winkeyer_bind.trim().is_empty() {
        config.cw.winkeyer_bind = default_loopback_bind();
    }
    if config.cw.winkeyer_port == 0 {
        config.cw.winkeyer_port = default_winkeyer_port();
    }
    normalize_serial_tunnel(&mut config.serial_tunnel);
}

fn normalize_serial_tunnel(config: &mut SerialTunnelConfig) {
    if !matches!(config.mode.as_str(), "physical" | "virtual" | "tcp") {
        config.mode = "physical".into();
    }
    config.auto_start = false;
    config.port_name = config.port_name.trim().to_string();
    if config.tcp_bind.trim().is_empty() {
        config.tcp_bind = default_loopback_bind();
    }
    if config.tcp_port == 0 {
        config.tcp_port = default_tcp_port();
    }
    config.virtual_symlink = config.virtual_symlink.trim().to_string();
    #[cfg(unix)]
    if config.virtual_symlink.is_empty() {
        config.virtual_symlink = default_virtual_symlink();
    }
    #[cfg(target_os = "windows")]
    {
        config.port_name = config.port_name.to_uppercase();
    }
    #[cfg(target_os = "windows")]
    if !config.port_name.is_empty()
        && !config.port_name.starts_with("COM")
        && config.port_name.chars().all(|ch| ch.is_ascii_digit())
    {
        config.port_name = format!("COM{}", config.port_name);
    }
    if config.baud_rate == 0 {
        config.baud_rate = SerialTunnelConfig::default().baud_rate;
    }
    if !matches!(config.data_bits, 5 | 6 | 7 | 8) {
        config.data_bits = 8;
    }
    if !matches!(config.parity.as_str(), "none" | "odd" | "even") {
        config.parity = "none".into();
    }
    if !matches!(config.stop_bits.as_str(), "one" | "two") {
        config.stop_bits = "one".into();
    }
    if !matches!(
        config.flow_control.as_str(),
        "none" | "software" | "hardware"
    ) {
        config.flow_control = "none".into();
    }
}

/// 呼号校验与归一化：基础呼号 4-6 位、仅字母数字（小写自动转大写）、
/// 至少一位数字；可带 `-数字` SSID 后缀（0-15）。空值表示未设置，直接放行。
pub fn normalize_callsign(input: &str) -> Result<String, String> {
    let cs = input.trim().to_uppercase();
    if cs.is_empty() {
        return Ok(cs);
    }
    let (base, ssid) = match cs.split_once('-') {
        Some((b, s)) => (b, Some(s)),
        None => (cs.as_str(), None),
    };
    if !(4..=6).contains(&base.len())
        || !base.bytes().all(|b| b.is_ascii_alphanumeric())
        || !base.bytes().any(|b| b.is_ascii_digit())
    {
        return Err(format!(
            "呼号 {input} 不合法：基础呼号需为 4-6 位字母或数字，且至少包含一位数字（如 BG9JYT）"
        ));
    }
    if let Some(s) = ssid {
        let valid = !s.is_empty()
            && s.bytes().all(|b| b.is_ascii_digit())
            && s.parse::<u8>().map(|v| v <= 15).unwrap_or(false);
        if !valid {
            return Err(format!(
                "呼号 {input} 的 SSID 后缀不合法：应为 -0 到 -15 的数字"
            ));
        }
    }
    Ok(cs)
}

fn config_path(app: &AppHandle) -> PathBuf {
    app.config_dir().join("runtime.json")
}

#[cfg(test)]
mod tests {
    use super::normalize_callsign;

    #[test]
    fn callsign_valid() {
        assert_eq!(normalize_callsign("BG9JYT").unwrap(), "BG9JYT");
        assert_eq!(normalize_callsign("bg9jyt").unwrap(), "BG9JYT");
        assert_eq!(normalize_callsign("W1AW").unwrap(), "W1AW");
        assert_eq!(normalize_callsign("BI1LUI").unwrap(), "BI1LUI");
        assert_eq!(normalize_callsign(" BD4XGT-7 ").unwrap(), "BD4XGT-7");
        assert_eq!(normalize_callsign("").unwrap(), "");
        assert_eq!(normalize_callsign("  ").unwrap(), "");
    }

    #[test]
    fn callsign_invalid() {
        assert!(normalize_callsign("BII1LUI").is_err());
        assert!(normalize_callsign("B1N").is_err());
        assert!(normalize_callsign("ABCDEF").is_err());
        assert!(normalize_callsign("BG9JYT-16").is_err());
        assert!(normalize_callsign("BG9JYT-X").is_err());
        assert!(normalize_callsign("BG9JYT-").is_err());
        assert!(normalize_callsign("BG9J*").is_err());
    }
}
