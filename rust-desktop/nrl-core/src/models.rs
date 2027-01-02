use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SerialTunnelSnapshot {
    pub running: bool,
    pub supported: bool,
    pub mode: String,
    pub port_name: String,
    pub status: String,
    pub rx_bytes: u64,
    pub tx_bytes: u64,
    pub last_error: String,
    #[serde(default)]
    pub endpoint_hint: String,
    #[serde(default)]
    pub client_count: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Com0ComPair {
    pub pair_id: String,
    pub port_a: String,
    pub port_b: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RigctldSnapshot {
    pub running: bool,
    pub bind_addr: String,
    pub port: u16,
    pub client_count: u32,
    pub civ_addr: u8,
    pub frequency_hz: u64,
    pub mode: String,
    pub ptt: bool,
    pub last_command: String,
    pub last_error: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteCtrlLines {
    pub valid: bool,
    pub dtr: bool,
    pub rts: bool,
    pub ptt_tx: bool,
    pub cts: bool,
    pub dsr: bool,
    pub dcd: bool,
    pub ri: bool,
    pub ptt_rx: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteTcpTarget {
    pub ch: u8,
    pub enabled: bool,
    pub kind: u8, // 0=raw, 1=rotator(GS-232B), 2=switch
    pub keepalive: bool,
    pub connected: bool,
    pub tx_bytes: u64,
    pub rx_bytes: u64,
    pub name: String,
    pub host: String,
    pub port: u16,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RotatorSnapshot {
    pub running: bool,
    pub bind_addr: String,
    pub port: u16,
    pub transport: String, // "nrl" | "tcp"
    pub sub_channel: u8,
    pub client_count: u32,
    pub az_deg: f32,
    pub el_deg: f32,
    pub target_az: f32,
    pub target_el: f32,
    pub moving: bool,
    pub speed: u8,
    pub last_reply: String,
    pub last_error: String,
}

impl Default for RotatorSnapshot {
    fn default() -> Self {
        Self {
            running: false,
            bind_addr: "127.0.0.1".into(),
            port: 4533,
            transport: "nrl".into(),
            sub_channel: 1,
            client_count: 0,
            az_deg: 0.0,
            el_deg: 0.0,
            target_az: 0.0,
            target_el: 0.0,
            moving: false,
            speed: 2,
            last_reply: String::new(),
            last_error: String::new(),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubChProxySnapshot {
    pub running: bool,
    pub bind_addr: String,
    pub local_port: u16,
    pub sub_channel: u8,
    pub client_count: u32,
    pub rx_bytes: u64,
    pub tx_bytes: u64,
    pub last_error: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CwKeyerSnapshot {
    pub sending: bool,
    pub wpm: u8,
    pub lead_ms: u16,
    pub hang_ms: u16,
    pub auto_ptt: bool,
    pub sidetone_enabled: bool,
    pub sidetone_hz: u16,
    pub rx_decode_enabled: bool,
    pub rx_wpm: u8,
    pub rx_text: String,
    pub winkeyer_running: bool,
    pub winkeyer_bind: String,
    pub winkeyer_port: u16,
    pub winkeyer_clients: u32,
    pub last_text: String,
    pub last_error: String,
}

impl Default for CwKeyerSnapshot {
    fn default() -> Self {
        Self {
            sending: false,
            wpm: 20,
            lead_ms: 20,
            hang_ms: 300,
            auto_ptt: true,
            sidetone_enabled: true,
            sidetone_hz: 700,
            rx_decode_enabled: false,
            rx_wpm: 20,
            rx_text: String::new(),
            winkeyer_running: false,
            winkeyer_bind: "127.0.0.1".into(),
            winkeyer_port: 4534,
            winkeyer_clients: 0,
            last_text: String::new(),
            last_error: String::new(),
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceSettings {
    pub input_device: String,
    pub output_device: String,
    pub sample_rate: u32,
    pub input_device_rate: u32,
    pub output_device_rate: u32,
    pub input_resampling: bool,
    pub output_resampling: bool,
    pub jitter_buffer_ms: u32,
    pub agc_enabled: bool,
    pub noise_suppression: bool,
    pub aec_enabled: bool,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionSnapshot {
    pub room_name: String,
    pub callsign: String,
    pub ssid: u8,
    pub active_speaker: String,
    pub active_speaker_ssid: u8,
    pub connection: String,
    /// NRL 链路是否已连接（与 FMO 独立）
    pub nrl_connected: bool,
    /// 最近一次收到 NRL UDP 报文的时间（epoch ms，0=从未收到），供链路活跃/闪烁判定
    pub nrl_last_rx_ms: u64,
    pub packet_loss: f32,
    pub latency_ms: u32,
    pub jitter_ms: u32,
    pub uplink_kbps: f32,
    pub downlink_kbps: f32,
    pub rx_level: f32,
    pub tx_level: f32,
    pub rx_spectrum: Vec<f32>,
    pub tx_spectrum: Vec<f32>,
    pub is_transmitting: bool,
    /// 语音互转（桥接）模式：0=关闭, 1=FMO→NRL, 2=NRL→FMO, 3=双向。
    pub bridge_mode: u8,
    /// 桥接发射状态（按协议独立）：true 表示对应方向 800ms 内有转发帧，
    /// 用于点亮对应协议的 PTT 按钮（桥接不走 is_transmitting，避免与手动 PTT 冲突）。
    pub bridge_tx_nrl: bool,
    pub bridge_tx_fmo: bool,
    /// 当前发射使用的协议（"nrl" | "fmo"），用于双 PTT 独立显示。
    pub tx_protocol: String,
    pub is_monitoring: bool,
    pub queued_frames: u32,
    pub last_text_message: String,
    pub devices: DeviceSettings,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PresenceItem {
    pub id: String,
    pub callsign: String,
    pub ssid: u8,
    pub role: String,
    pub state: String,
    pub signal: i32,
    pub last_seen: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineEvent {
    pub id: String,
    pub time: String,
    pub title: String,
    pub detail: String,
    pub tone: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessageEvent {
    pub id: String,
    pub side: String,
    pub text: String,
    pub meta: String,
    pub time: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub type_: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waveform: Option<Vec<f32>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration: Option<f64>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeBootstrap {
    pub snapshot: SessionSnapshot,
    pub presence: Vec<PresenceItem>,
    pub timeline: Vec<TimelineEvent>,
    pub serial_tunnel: SerialTunnelSnapshot,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RealtimeAudioState {
    pub active_speaker: String,
    pub active_speaker_ssid: u8,
    pub rx_level: f32,
    pub tx_level: f32,
    pub rx_spectrum: Vec<f32>,
    pub tx_spectrum: Vec<f32>,
    pub queued_frames: u32,
    pub uplink_kbps: f32,
    pub downlink_kbps: f32,
    pub is_transmitting: bool,
    pub tx_protocol: String,
    /// 当前接收语音编码（"G711" | "OPUS"），供呼号区右下角显示
    pub rx_codec: String,
    /// 接收语音帧序号（每帧递增），前端据此判断"有语音进来"
    pub rx_seq: u64,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AtState {
    pub volume: u8,
    pub duck_mic: bool,
    pub duck_music: bool,
    pub duck_scale: u8,
    pub last_command: String,
}
