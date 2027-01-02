use rustfft::num_complex::Complex32;
use rustfft::{Fft, FftPlanner};
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use crate::events::CoreHandle as AppHandle;
use tokio::sync::{Mutex, RwLock};

use crate::audio::{AudioEngine, RxChannel};
use crate::config::{RuntimeConfig, SerialTunnelConfig};
use crate::cw::{synthesize_cw_sidetone_8k, CwRxDecoder, WinKeyerCallbacks, WinKeyerServer};
use crate::dmr::DmrState;
use crate::fmo::state::FmoState;
use crate::models::{
    AtState, ChatMessageEvent, CwKeyerSnapshot, DeviceSettings, PresenceItem, RealtimeAudioState,
    RemoteCtrlLines, RemoteTcpTarget, RigctldSnapshot, RotatorSnapshot, RuntimeBootstrap,
    SerialTunnelSnapshot, SessionSnapshot, SubChProxySnapshot, TimelineEvent,
};
use crate::nrl::{
    NRL_CTRL_CMD_DIR_REQ, NRL_CTRL_CMD_DIR_RESP, NRL_CTRL_CTS, NRL_CTRL_DCD, NRL_CTRL_DSR,
    NRL_CTRL_DTR, NRL_CTRL_PTT, NRL_CTRL_RI, NRL_CTRL_RTS, NRL_CTRL_VALID, NRL_CW_CMD_ABORT,
    NRL_CW_CMD_CONFIG, NRL_CW_CMD_DIRECT, NRL_CW_CMD_STATUS_REQ, NRL_CW_CMD_STATUS_RESP,
    NRL_CW_CMD_TEXT, NRL_SUBCH_CTRL, NRL_SUBCH_CW, NRL_SUBCH_SCI,
};
use crate::opus::{NrlOpusDecoder, NrlOpusEncoder};
use crate::rigctld::{RigctldCallbacks, RigctldServer};
use crate::rotctld::{RotctldCallbacks, RotctldServer, SubChannelTcpProxy};
use crate::serial_tunnel::SerialTunnel;
use crate::udp::UdpSession;

fn chrono_local_now() -> String {
    chrono::Local::now().format("%H:%M:%S").to_string()
}

fn voice_file_path(
    protocol: &str,
    side: &str,
    callsign: &str,
    ssid: u8,
    duration_ms: u128,
    save_path: &str,
) -> Result<PathBuf, String> {
    let base_dir = crate::recordings::recordings_root_dir(save_path);

    let date_dir = chrono::Local::now().format("%Y-%m-%d").to_string();
    let full_dir = base_dir.join(&date_dir);
    std::fs::create_dir_all(&full_dir).map_err(|e| format!("Failed to create directory: {}", e))?;

    let proto_tag = protocol.trim().to_ascii_uppercase();
    let proto_tag = match proto_tag.as_str() {
        "NRL" | "WALL" | "FMO" | "DMR" => proto_tag,
        "MONITOR" => "WALL".to_string(),
        _ => "NRL".to_string(),
    };
    let side_tag = if side.eq_ignore_ascii_case("self") || side.eq_ignore_ascii_case("TX") {
        "TX"
    } else {
        "RX"
    };
    let safe_call = crate::recordings::sanitize_filename_part(callsign);
    let timestamp = chrono::Local::now().format("%H%M%S");
    let duration_sec = (duration_ms as f64 / 1000.0).max(0.1);
    let duration_str = format!("{:.1}", duration_sec);
    let filename = format!(
        "{}_{}_{}-{}_{}_{}s.wav",
        proto_tag, side_tag, safe_call, ssid, timestamp, duration_str
    );
    Ok(full_dir.join(&filename))
}

fn save_voice_to_wav(file_path: &Path, audio_data: &[i16]) -> Result<(), String> {
    if audio_data.is_empty() {
        return Err("No audio data to save".into());
    }

    let sample_rate: u32 = 8000;
    let num_channels: u16 = 1;
    let bits_per_sample: u16 = 16;
    let byte_rate = sample_rate * u32::from(num_channels) * u32::from(bits_per_sample / 8);
    let block_align = num_channels * (bits_per_sample / 8);
    let data_size = audio_data.len() * 2;

    let mut file = File::create(file_path).map_err(|e| format!("Failed to create file: {}", e))?;

    file.write_all(b"RIFF")
        .map_err(|e| format!("Failed to write RIFF: {}", e))?;

    let chunk_size: u32 = 36 + data_size as u32;
    file.write_all(&chunk_size.to_le_bytes())
        .map_err(|e| format!("Failed to write chunk size: {}", e))?;

    file.write_all(b"WAVE")
        .map_err(|e| format!("Failed to write WAVE: {}", e))?;

    file.write_all(b"fmt ")
        .map_err(|e| format!("Failed to write fmt: {}", e))?;

    let subchunk1_size: u32 = 16;
    file.write_all(&subchunk1_size.to_le_bytes())
        .map_err(|e| format!("Failed to write subchunk1 size: {}", e))?;

    let audio_format: u16 = 1;
    file.write_all(&audio_format.to_le_bytes())
        .map_err(|e| format!("Failed to write audio format: {}", e))?;

    file.write_all(&num_channels.to_le_bytes())
        .map_err(|e| format!("Failed to write num channels: {}", e))?;

    file.write_all(&sample_rate.to_le_bytes())
        .map_err(|e| format!("Failed to write sample rate: {}", e))?;

    file.write_all(&byte_rate.to_le_bytes())
        .map_err(|e| format!("Failed to write byte rate: {}", e))?;

    file.write_all(&block_align.to_le_bytes())
        .map_err(|e| format!("Failed to write block align: {}", e))?;

    file.write_all(&bits_per_sample.to_le_bytes())
        .map_err(|e| format!("Failed to write bits per sample: {}", e))?;

    file.write_all(b"data")
        .map_err(|e| format!("Failed to write data: {}", e))?;

    file.write_all(&(data_size as u32).to_le_bytes())
        .map_err(|e| format!("Failed to write data size: {}", e))?;

    for &sample in audio_data {
        file.write_all(&sample.to_le_bytes())
            .map_err(|e| format!("Failed to write sample: {}", e))?;
    }

    Ok(())
}

fn build_waveform_preview(audio_data: &[i16], samples: usize) -> Vec<f32> {
    if audio_data.is_empty() || samples == 0 {
        return Vec::new();
    }

    let step = (audio_data.len() / samples).max(1);
    let mut waveform = Vec::with_capacity(samples);
    for i in 0..samples {
        let idx = i * step;
        let mut sum = 0.0f32;
        let mut count = 0usize;
        for j in 0..step {
            let Some(sample) = audio_data.get(idx + j) else {
                break;
            };
            sum += (*sample as f32 / i16::MAX as f32).abs();
            count += 1;
        }
        waveform.push(if count > 0 { sum / count as f32 } else { 0.0 });
    }
    waveform
}

#[derive(Clone)]
pub struct RuntimeState {
    inner: Arc<RwLock<RuntimeData>>,
    /// Serialize PTT start/stop transitions. The FMO start path temporarily
    /// releases `inner` while creating its encoder session, so a quick
    /// pointer-up could otherwise overtake pointer-down and leave the two
    /// states out of sync.
    tx_transition: Arc<Mutex<()>>,
    udp: UdpSession,
    serial_tunnel: SerialTunnel,
    rigctld: RigctldServer,
    rotctld: RotctldServer,
    subch_proxy: SubChannelTcpProxy,
    winkeyer: WinKeyerServer,
    cw_rx_decoder: Arc<std::sync::Mutex<CwRxDecoder>>,
    cw_rx_decode_enabled: Arc<AtomicBool>,
    cw_state: Arc<RwLock<CwKeyerSnapshot>>,
    remote_ctrl: Arc<RwLock<RemoteCtrlLines>>,
    remote_tcp_targets: Arc<RwLock<Vec<RemoteTcpTarget>>>,
    remote_ptt_keepalive_running: Arc<AtomicBool>,
    last_switch_reply: Arc<RwLock<String>>,
    audio: AudioEngine,
    app: Arc<RwLock<Option<AppHandle>>>,
    /// FMO 运行时状态（NRL 与 FMO 协议共存）
    fmo: Arc<RwLock<Option<Arc<FmoState>>>>,
    /// DMR 运行时状态（NRL / FMO / DMR 三协议共存）
    dmr: Arc<RwLock<Option<Arc<DmrState>>>>,
    /// NRL type=8 Opus 发射编码器
    nrl_opus_tx: Arc<std::sync::Mutex<Option<NrlOpusEncoder>>>,
    /// NRL type=8 Opus 接收解码器
    nrl_opus_rx: Arc<std::sync::Mutex<Option<NrlOpusDecoder>>>,
    capture_task_running: Arc<AtomicBool>,
    voice_watchdog_running: Arc<AtomicBool>,
    heartbeat_watchdog_running: Arc<AtomicBool>,
    /// 上次向前端 emit snapshot 的时间（ms），用于限速，避免每包都 emit 导致事件积压
    last_snapshot_emit_ms: Arc<AtomicU64>,
    /// 上次向前端 emit audio-state 的时间（ms），用于高频音频状态单独限速
    last_audio_emit_ms: Arc<AtomicU64>,
    /// 当前接收语音编码（"G711" | "OPUS"）
    rx_codec: Arc<std::sync::Mutex<String>>,
    /// 接收语音帧序号（每帧递增）
    rx_voice_seq: Arc<AtomicU64>,
    /// 最近一次收到 NRL UDP 报文的时间（epoch ms，0=从未收到）
    nrl_last_rx_ms: Arc<AtomicU64>,
    /// 语音互转 NRL→FMO 方向：最近一次转发帧的时间（空闲看门狗据此关闭桥接发射会话）
    fmo_bridge_last_frame: Arc<std::sync::Mutex<Option<Instant>>>,
    /// FMO 桥接发射空闲看门狗是否已在运行
    fmo_bridge_watch_running: Arc<AtomicBool>,
    /// 语音互转 FMO→NRL 方向：最近一次转发帧的时间（据此识别新转发突发并记时间线）
    fmo2nrl_bridge_last_frame: Arc<std::sync::Mutex<Option<Instant>>>,
    /// FMO→NRL 桥接空闲看门狗是否已在运行（转发停止时推送 snapshot 熄灭 PTT 按钮）
    fmo2nrl_bridge_watch_running: Arc<AtomicBool>,
    /// 桥接丢弃/发送失败日志限速（每 2s 最多一条，避免按帧刷屏）
    bridge_warn_last_log: Arc<std::sync::Mutex<Option<Instant>>>,
}

struct RuntimeData {
    config: RuntimeConfig,
    snapshot: SessionSnapshot,
    presence: Vec<PresenceItem>,
    timeline: Vec<TimelineEvent>,
    at_state: AtState,
    /// 当前发射协议（"nrl" | "fmo"），独立于 config.protocol，供双协议各自 PTT
    tx_protocol: String,
    /// NRL 链路是否已连接（独立于 FMO，供 NRL box 状态显示）
    nrl_connected: bool,
    /// 本轮 NRL UDP 连接开始时间。首次心跳还未返回时也据此判定超时。
    nrl_connect_started_at: Option<Instant>,
    /// 接收录音会话按协议分槽：NRL/FMO/DMR 同时来语音时互不顶会话，
    /// 避免交替产生大量 0 秒语音消息
    voice_session_nrl: Option<VoiceSession>,
    voice_session_wall: Option<VoiceSession>,
    voice_session_fmo: Option<VoiceSession>,
    voice_session_dmr: Option<VoiceSession>,
    outgoing_voice_data: Vec<i16>,
    outgoing_voice_start: Option<Instant>,
    last_heartbeat_at: Option<Instant>,
    heartbeat_timeout_reported: bool,
    last_heartbeat_sent_at: Option<Instant>,
    latency_ewma_ms: Option<f32>,
    last_voice_arrival_at: Option<Instant>,
    jitter_ewma_ms: Option<f32>,
    tick: u64,
}

#[derive(Clone)]
struct VoiceSession {
    callsign: String,
    ssid: u8,
    /// 来源协议（"nrl" | "fmo"），用于录音消息标题前缀
    protocol: &'static str,
    started_at: Instant,
    last_seen_at: Instant,
    audio_data: Vec<i16>,
}

const SPECTRUM_BANDS: usize = 28;
const MAX_VOICE_SESSION_SAMPLES: usize = 60 * 8000;
const SPECTRUM_FFT_SIZE: usize = 256;
const SPECTRUM_SAMPLE_RATE: f32 = 8_000.0;
const SPECTRUM_MIN_FREQ: f32 = 80.0;
const SPECTRUM_MAX_FREQ: f32 = 3_400.0;

pub(crate) struct FrameAnalysis {
    pub level: f32,
    pub spectrum: [f32; SPECTRUM_BANDS],
}

fn spectrum_fft() -> &'static Arc<dyn Fft<f32>> {
    static FFT: OnceLock<Arc<dyn Fft<f32>>> = OnceLock::new();
    FFT.get_or_init(|| {
        let mut planner = FftPlanner::<f32>::new();
        planner.plan_fft_forward(SPECTRUM_FFT_SIZE)
    })
}

impl RuntimeState {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(RwLock::new(RuntimeData::seed())),
            tx_transition: Arc::new(Mutex::new(())),
            udp: UdpSession::new(),
            serial_tunnel: SerialTunnel::new(),
            rigctld: RigctldServer::new(),
            rotctld: RotctldServer::new(),
            subch_proxy: SubChannelTcpProxy::new(),
            winkeyer: WinKeyerServer::new(),
            cw_rx_decoder: Arc::new(std::sync::Mutex::new(CwRxDecoder::default())),
            cw_rx_decode_enabled: Arc::new(AtomicBool::new(false)),
            cw_state: Arc::new(RwLock::new(CwKeyerSnapshot::default())),
            remote_ctrl: Arc::new(RwLock::new(RemoteCtrlLines::default())),
            remote_tcp_targets: Arc::new(RwLock::new(Vec::new())),
            remote_ptt_keepalive_running: Arc::new(AtomicBool::new(false)),
            last_switch_reply: Arc::new(RwLock::new(String::new())),
            audio: AudioEngine::new(),
            app: Arc::new(RwLock::new(None)),
            fmo: Arc::new(RwLock::new(None)),
            dmr: Arc::new(RwLock::new(None)),
            nrl_opus_tx: Arc::new(std::sync::Mutex::new(None)),
            nrl_opus_rx: Arc::new(std::sync::Mutex::new(None)),
            capture_task_running: Arc::new(AtomicBool::new(false)),
            voice_watchdog_running: Arc::new(AtomicBool::new(false)),
            heartbeat_watchdog_running: Arc::new(AtomicBool::new(false)),
            last_snapshot_emit_ms: Arc::new(AtomicU64::new(0)),
            last_audio_emit_ms: Arc::new(AtomicU64::new(0)),
            rx_codec: Arc::new(std::sync::Mutex::new(String::new())),
            rx_voice_seq: Arc::new(AtomicU64::new(0)),
            nrl_last_rx_ms: Arc::new(AtomicU64::new(0)),
            fmo_bridge_last_frame: Arc::new(std::sync::Mutex::new(None)),
            fmo_bridge_watch_running: Arc::new(AtomicBool::new(false)),
            fmo2nrl_bridge_last_frame: Arc::new(std::sync::Mutex::new(None)),
            fmo2nrl_bridge_watch_running: Arc::new(AtomicBool::new(false)),
            bridge_warn_last_log: Arc::new(std::sync::Mutex::new(None)),
        }
    }

    /// 记录收到任意 NRL UDP 报文（语音/心跳等），供链路活跃判定（10s 无报文则闪烁）
    pub fn note_nrl_rx(&self) {
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64;
        self.nrl_last_rx_ms.store(now_ms, Ordering::Relaxed);
    }

    /// 记录一帧接收语音的编码类型（NRL：G711/OPUS），并递增帧序号
    pub fn note_rx_voice_frame_codec(&self, codec: &str) {
        if let Ok(mut c) = self.rx_codec.lock() {
            *c = codec.to_string();
        }
        self.rx_voice_seq.fetch_add(1, Ordering::Relaxed);
    }

    pub async fn set_app_handle(&self, app: AppHandle) {
        let mut guard = self.app.write().await;
        *guard = Some(app);
    }

    /// 挂载 FMO 运行时状态：设置 app、安装 raw 解码、桥接事件到 runtime。
    pub async fn attach_fmo(&self, fmo: Arc<FmoState>) {
        let app = self.app.read().await.clone();
        if let Some(app) = app {
            fmo.set_app(app).await;
        }
        // 事件桥接：FMO log/mqtt/aprs 事件 → runtime timeline/snapshot
        let runtime = self.clone();
        let bridge: Arc<dyn Fn(serde_json::Value) + Send + Sync> = Arc::new(move |ev| {
            let ty = ev
                .get("type")
                .and_then(|t| t.as_str())
                .unwrap_or("")
                .to_string();
            let runtime = runtime.clone();
            tokio::spawn(async move {
                match ty.as_str() {
                    "log" => {
                        let level = ev.get("level").and_then(|l| l.as_str()).unwrap_or("info");
                        let msg = ev
                            .get("msg")
                            .and_then(|m| m.as_str())
                            .unwrap_or("")
                            .to_string();
                        let tone = match level {
                            "error" => "warn",
                            "warn" => "warn",
                            _ => "info",
                        };
                        runtime.push_runtime_event("FMO 事件", &msg, tone).await;
                    }
                    "mqtt_state" => {
                        let state = ev
                            .get("state")
                            .and_then(|s| s.as_str())
                            .unwrap_or("")
                            .to_string();
                        let detail = ev
                            .get("detail")
                            .and_then(|d| d.as_str())
                            .unwrap_or("")
                            .to_string();
                        runtime.apply_fmo_mqtt_state(&state, &detail).await;
                    }
                    "aprs_state" => {
                        let detail = ev
                            .get("detail")
                            .and_then(|d| d.as_str())
                            .unwrap_or("")
                            .to_string();
                        runtime
                            .push_runtime_event("FMO APRS", &detail, "info")
                            .await;
                    }
                    _ => {}
                }
            });
        });
        *fmo.bridge.lock().unwrap() = Some(bridge);

        // FMO 解码 PCM → 本地回放 + FMO 独立指标 + 独立频谱推送
        //
        // 解码回调是同步上下文。本地回放同步入队即可；但录音（note_fmo_voice_frame）
        // 与桥接（bridge_fmo_pcm_to_nrl）都是异步操作——若每个 40ms 块各 spawn 一个
        // 任务，多线程 runtime 并行调度会让 PCM 块乱序，转发与录音回放都是破音。
        // 因此走有序通道：回调只负责同步投递，单一消费任务严格按到达顺序处理。
        let (fmo_pcm_tx, mut fmo_pcm_rx) =
            tokio::sync::mpsc::unbounded_channel::<(Vec<i16>, String)>();
        {
            let runtime = self.clone();
            let fmo_stats = fmo.stats.clone();
            let fmo_ref = fmo.clone();
            let fmo_last_arrival = std::sync::Arc::new(std::sync::Mutex::new(None::<Instant>));
            tokio::spawn(async move {
                let mut cached_aprs_call = String::new();
                let mut cached_aprs_at = Instant::now() - Duration::from_secs(10);
                let mut cached_speaker_info = serde_json::json!({});
                while let Some((samples, callsign)) = fmo_pcm_rx.recv().await {
                    let analysis = analyze_pcm_frame(&samples);
                    let sample_count = samples.len();
                    if !callsign.trim().is_empty()
                        && (callsign != cached_aprs_call
                            || cached_aprs_at.elapsed() >= Duration::from_secs(3))
                    {
                        cached_speaker_info = fmo_ref.resolve_speaker_info(Some(&callsign)).await;
                        cached_aprs_call = callsign.clone();
                        cached_aprs_at = Instant::now();
                    }
                    // FMO 独立显示电平/频谱 + 抖动/队列/码率（不覆盖 NRL）
                    {
                        let now = Instant::now();
                        let expected_ms = (sample_count as f32 / 8.0).max(1.0);
                        let mut jitter = *fmo_stats.jitter_ms.lock().unwrap();
                        if let Some(prev) = *fmo_last_arrival.lock().unwrap() {
                            let delta_ms =
                                now.saturating_duration_since(prev).as_secs_f32() * 1000.0;
                            let dev = (delta_ms - expected_ms).abs();
                            let next = jitter as f32 + (dev - jitter as f32) / 16.0;
                            jitter = next.round().max(0.0) as u32;
                        }
                        *fmo_last_arrival.lock().unwrap() = Some(now);
                        *fmo_stats.jitter_ms.lock().unwrap() = jitter;
                        *fmo_stats.queued_frames.lock().unwrap() =
                            (sample_count / 160).max(1) as u32;
                        *fmo_stats.downlink_kbps.lock().unwrap() =
                            ((sample_count / 2 * 8) as f32) / 1000.0;
                        *fmo_stats.rx_level.lock().unwrap() = analysis.level;
                        *fmo_stats.rx_spectrum.lock().unwrap() = analysis.spectrum.to_vec();
                    }
                    runtime
                        .note_fmo_voice_frame(
                            callsign.clone(),
                            sample_count,
                            analysis.level,
                            &analysis.spectrum,
                            &samples,
                        )
                        .await;
                    // 语音互转：FMO 接收 → NRL 发射（内部按 bridge_mode 判定）
                    runtime.bridge_fmo_pcm_to_nrl(&samples, &callsign).await;
                    // 高频独立事件：驱动 FMO 顶栏 VU / 频谱实时刷新（与 NRL 分开）
                    if let Some(app) = runtime.app.read().await.clone() {
                        let mut payload = serde_json::json!({
                            "activeSpeaker": callsign,
                            "rxLevel": *fmo_stats.rx_level.lock().unwrap(),
                            "rxSpectrum": fmo_stats.rx_spectrum.lock().unwrap().clone(),
                            "txLevel": *fmo_stats.tx_level.lock().unwrap(),
                            "txSpectrum": fmo_stats.tx_spectrum.lock().unwrap().clone(),
                            "jitterMs": *fmo_stats.jitter_ms.lock().unwrap(),
                            "queuedFrames": *fmo_stats.queued_frames.lock().unwrap(),
                            "downlinkKbps": *fmo_stats.downlink_kbps.lock().unwrap(),
                            "rxCodec": fmo_stats.rx_codec.lock().unwrap().clone(),
                            "rxFrames": fmo_stats.rx_frames.load(std::sync::atomic::Ordering::Relaxed),
                        });
                        if let Some(obj) = cached_speaker_info.as_object() {
                            for (k, v) in obj {
                                payload[k] = v.clone();
                            }
                        }
                        let _ = app.emit("fmo://audio-state", payload);
                    }
                }
            });
        }
        let runtime = self.clone();
        let speaker = fmo.current_speaker.clone();
        *fmo.rx_audio.on_pcm.lock().unwrap() = Some(Box::new(move |pcm: &[i16]| {
            let samples = pcm.to_vec();
            let callsign = speaker.lock().unwrap().clone();
            // 同步入队：保证 40ms 音频块严格按到达顺序进播放缓冲。
            runtime.enqueue_received_pcm(&samples, RxChannel::Fmo);
            // 录音/桥接等异步处理走有序通道，由单一消费任务按序执行
            let _ = fmo_pcm_tx.send((samples, callsign));
        }));

        fmo.install_raw_handler();
        fmo.install_aprs_device_hook();
        fmo.install_qso_jump_hook();
        fmo.install_qso_wish_hooks();
        fmo.install_server_refresh_hook();
        fmo.ensure_aprs_task();
        fmo.start_identity_watchdog();
        fmo.auto_connect_aprs().await;
        fmo.select_default_server().await;

        let mut guard = self.fmo.write().await;
        *guard = Some(fmo);
    }

    pub async fn fmo_state(&self) -> Option<Arc<FmoState>> {
        self.fmo.read().await.clone()
    }

    pub async fn dmr_state(&self) -> Option<Arc<DmrState>> {
        self.dmr.read().await.clone()
    }

    pub async fn attach_dmr(&self, dmr: Arc<DmrState>) {
        if let Some(app) = self.app.read().await.clone() {
            dmr.set_app(app).await;
        }
        let (dmr_pcm_tx, mut dmr_pcm_rx) =
            tokio::sync::mpsc::unbounded_channel::<(u8, u32, u32, String, Vec<i16>)>();
        {
            let runtime = self.clone();
            tokio::spawn(async move {
                while let Some((slot, _src_id, tg_id, speaker, samples)) = dmr_pcm_rx.recv().await {
                    let analysis = analyze_pcm_frame(&samples);
                    let sample_count = samples.len();
                    runtime
                        .note_dmr_voice_frame(
                            format!("{speaker}·TS{slot}·TG{tg_id}"),
                            sample_count,
                            analysis.level,
                            &analysis.spectrum,
                            &samples,
                        )
                        .await;
                    if let Some(app) = runtime.app.read().await.clone() {
                        let _ = app.emit(
                            "dmr://audio-state",
                            serde_json::json!({
                                "slot": slot,
                                "rxLevel": analysis.level,
                                "rxSpectrum": analysis.spectrum.to_vec(),
                                "txLevel": 0.0,
                                "txSpectrum": vec![0.0_f32; SPECTRUM_BANDS],
                            }),
                        );
                    }
                }
            });
        }
        let runtime = self.clone();
        *dmr.on_rx_pcm.lock().unwrap() = Some(Box::new(
            move |slot, src_id, tg_id, speaker, samples, play_audio| {
                if play_audio {
                    runtime.enqueue_received_pcm(&samples, RxChannel::Dmr);
                }
                let _ = dmr_pcm_tx.send((slot, src_id, tg_id, speaker, samples));
            },
        ));
        let mut guard = self.dmr.write().await;
        *guard = Some(dmr);
    }

    pub async fn apply_fmo_mqtt_state(&self, state: &str, detail: &str) {
        {
            let mut guard = self.inner.write().await;
            // FMO 连接状态独立于 NRL（snapshot.connection 只代表 NRL），
            // FMO 用前端 fmo.state.mqttState 显示，这里不覆盖 NRL connection。
            guard.snapshot.last_text_message = format!("FMO MQTT: {detail}");
            if state == "connected" {
                guard.push_event("FMO MQTT 已连接", detail, "accent");
            } else if state == "error" {
                guard.push_event("FMO MQTT 错误", detail, "warn");
            } else if state == "connecting" {
                guard.push_event("FMO MQTT 连接中", detail, "info");
            } else {
                guard.push_event("FMO MQTT 已断开", detail, "info");
            }
        }
        if let Some(app) = self.app.read().await.clone() {
            let _ = app.emit("runtime://snapshot", self.snapshot().await);
        }
    }

    pub async fn bootstrap(&self) -> RuntimeBootstrap {
        let (snapshot, presence, timeline) = {
            let guard = self.inner.read().await;
            (
                self.snapshot_locked(&guard),
                guard.presence.clone(),
                guard.timeline.clone(),
            )
        };
        RuntimeBootstrap {
            snapshot,
            presence,
            timeline,
            serial_tunnel: self.serial_tunnel.snapshot().await,
        }
    }

    pub async fn snapshot(&self) -> SessionSnapshot {
        let mut snap = self.inner.read().await.snapshot.clone();
        // 链路活跃时间存在原子里（避免每报文抢写锁），emit 时注入
        snap.nrl_last_rx_ms = self.nrl_last_rx_ms.load(Ordering::Relaxed);
        self.inject_bridge_tx(&mut snap);
        snap
    }

    /// 克隆 guard.snapshot 并注入链路活跃时间。
    /// 该字段只存在原子里，直接 clone 会丢成 0，前端合并后 NRL 链路状态闪"离线"，
    /// PTT 按钮在按下瞬间出现禁止态。所有写锁内的返回路径统一走这里。
    fn snapshot_locked(&self, guard: &RuntimeData) -> SessionSnapshot {
        let mut snap = guard.snapshot.clone();
        snap.nrl_last_rx_ms = self.nrl_last_rx_ms.load(Ordering::Relaxed);
        self.inject_bridge_tx(&mut snap);
        snap
    }

    /// 注入桥接发射状态：桥接绕过 is_transmitting（避免与手动 PTT 冲突），
    /// 按对应方向 800ms 内是否有转发帧计算，用于点亮对应协议的 PTT 按钮。
    fn inject_bridge_tx(&self, snap: &mut SessionSnapshot) {
        let nrl_active = self
            .fmo2nrl_bridge_last_frame
            .lock()
            .unwrap()
            .map(|t| t.elapsed() < Duration::from_millis(800))
            .unwrap_or(false);
        let fmo_active = self
            .fmo_bridge_last_frame
            .lock()
            .unwrap()
            .map(|t| t.elapsed() < Duration::from_millis(800))
            .unwrap_or(false);
        snap.bridge_tx_nrl = snap.bridge_mode & 1 != 0 && nrl_active;
        snap.bridge_tx_fmo = snap.bridge_mode & 2 != 0 && fmo_active;
    }

    pub async fn apply_config(&self, config: RuntimeConfig) {
        // 同步 FMO 独立呼号配置
        let fmo_callsign = config.fmo_callsign.clone();
        if let Some(fmo) = self.fmo_state().await {
            *fmo.configured_callsign.lock().unwrap() = fmo_callsign;
        }
        let mut guard = self.inner.write().await;
        guard.config = config.clone();
        guard.snapshot.callsign = config.callsign;
        guard.snapshot.ssid = config.ssid;
        guard.snapshot.room_name = config.room_name;
    }

    pub async fn realtime_audio_state(&self) -> RealtimeAudioState {
        let guard = self.inner.read().await;
        RealtimeAudioState {
            active_speaker: guard.snapshot.active_speaker.clone(),
            active_speaker_ssid: guard.snapshot.active_speaker_ssid,
            rx_level: guard.snapshot.rx_level,
            tx_level: guard.snapshot.tx_level,
            rx_spectrum: guard.snapshot.rx_spectrum.clone(),
            tx_spectrum: guard.snapshot.tx_spectrum.clone(),
            queued_frames: guard.snapshot.queued_frames,
            uplink_kbps: guard.snapshot.uplink_kbps,
            downlink_kbps: guard.snapshot.downlink_kbps,
            is_transmitting: guard.snapshot.is_transmitting,
            tx_protocol: guard.tx_protocol.clone(),
            rx_codec: self.rx_codec.lock().map(|c| c.clone()).unwrap_or_default(),
            rx_seq: self.rx_voice_seq.load(Ordering::Relaxed),
        }
    }

    /// 限速 snapshot emit：低频整包同步，避免高频语音状态拖慢前端整页渲染
    pub async fn throttled_emit_snapshot(&self, app: &AppHandle) {
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64;
        let last = self.last_snapshot_emit_ms.load(Ordering::Relaxed);
        if now_ms.saturating_sub(last) < 250 {
            return;
        }
        self.last_snapshot_emit_ms.store(now_ms, Ordering::Relaxed);
        let _ = app.emit("runtime://snapshot", self.snapshot().await);
    }

    /// 高频音频状态走轻量事件，减少主界面在收音期间的整包重渲染。
    /// 限速 16ms：NRL 语音 20ms 一帧，40ms 限速会丢掉一半帧的频谱数据，波形肉眼可见地卡。
    pub async fn throttled_emit_audio_state(&self, app: &AppHandle) {
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64;
        let last = self.last_audio_emit_ms.load(Ordering::Relaxed);
        if now_ms.saturating_sub(last) < 16 {
            return;
        }
        self.last_audio_emit_ms.store(now_ms, Ordering::Relaxed);
        let _ = app.emit("runtime://audio-state", self.realtime_audio_state().await);
    }

    pub async fn connect(&self, config: RuntimeConfig) -> SessionSnapshot {
        let maybe_app = self.app.read().await.clone();
        let is_fmo = config.protocol == "fmo";
        {
            let mut guard = self.inner.write().await;
            guard.config = config.clone();
            guard.snapshot.connection = "connecting".into();
            guard.snapshot.callsign = config.callsign.clone();
            guard.snapshot.ssid = config.ssid;
            guard.snapshot.room_name = config.room_name.clone();
            guard.snapshot.active_speaker.clear();
            guard.snapshot.active_speaker_ssid = 0;
            guard.snapshot.packet_loss = 0.0;
            guard.snapshot.latency_ms = 0;
            guard.snapshot.jitter_ms = 0;
            guard.snapshot.uplink_kbps = 0.0;
            guard.snapshot.downlink_kbps = 0.0;
            guard.snapshot.rx_level = 0.0;
            guard.snapshot.tx_level = 0.0;
            guard.snapshot.rx_spectrum.fill(0.0);
            guard.snapshot.tx_spectrum.fill(0.0);
            guard.snapshot.queued_frames = 0;
            guard.snapshot.last_text_message = if is_fmo {
                "正在等待 FMO MQTT 连接".into()
            } else {
                "正在等待服务器心跳确认".into()
            };
            guard.last_heartbeat_at = None;
            guard.heartbeat_timeout_reported = false;
            guard.last_heartbeat_sent_at = None;
            guard.nrl_connect_started_at = if is_fmo { None } else { Some(Instant::now()) };
            guard.latency_ewma_ms = None;
            guard.last_voice_arrival_at = None;
            guard.jitter_ewma_ms = None;
            guard.presence.clear();
            guard.push_presence(&config.callsign, config.ssid, "本机", "online");
            guard.tx_protocol = if is_fmo { "fmo".into() } else { "nrl".into() };
            guard.snapshot.tx_protocol = guard.tx_protocol.clone();
            if is_fmo {
                guard.push_event("开始连接", "已发起 FMO MQTT 会话，等待服务器确认", "accent");
            } else {
                guard.push_event(
                    "开始连接",
                    "已发起 NRL UDP 会话，等待服务器心跳确认",
                    "accent",
                );
            }
        }
        if let Some(app) = maybe_app {
            if is_fmo {
                if let Some(fmo) = self.fmo_state().await {
                    if let Err(err) = fmo.connect_mqtt(false).await {
                        let mut guard = self.inner.write().await;
                        guard.snapshot.connection = "disconnected".into();
                        guard.snapshot.last_text_message = format!("FMO 连接失败: {err}");
                        guard.push_event("FMO 连接失败", &err, "warn");
                        return self.snapshot_locked(&guard);
                    }
                } else {
                    let mut guard = self.inner.write().await;
                    guard.snapshot.connection = "disconnected".into();
                    guard.snapshot.last_text_message = "FMO 状态未初始化".into();
                    guard.push_event("FMO 初始化失败", "请重新启动应用", "warn");
                    return self.snapshot_locked(&guard);
                }
            } else if let Err(err) = self.udp.connect(app, self.clone(), config.clone()).await {
                let mut guard = self.inner.write().await;
                guard.snapshot.connection = "disconnected".into();
                guard.snapshot.last_text_message = format!("连接失败: {err}");
                guard.push_event("连接失败", &err, "warn");
                return self.snapshot_locked(&guard);
            }
        }
        self.ensure_audio_started().await;
        self.spawn_capture_forwarder();
        self.spawn_voice_session_watchdog();
        if !is_fmo {
            self.spawn_heartbeat_watchdog();
        }
        self.snapshot().await
    }

    /// 确保音频引擎与采集已启动（FMO 独立连接时调用，不依赖 config.protocol）。
    pub async fn ensure_audio_running(&self) -> SessionSnapshot {
        self.ensure_audio_started().await;
        self.spawn_capture_forwarder();
        self.spawn_voice_session_watchdog();
        self.snapshot().await
    }

    pub async fn set_audio_devices(
        &self,
        input_device: String,
        output_device: String,
    ) -> Result<SessionSnapshot, String> {
        let in_trimmed = input_device.trim().to_string();
        let out_trimmed = output_device.trim().to_string();

        let (next_cfg, is_monitoring) = {
            let mut guard = self.inner.write().await;
            guard.config.input_device = in_trimmed.clone();
            guard.config.output_device = out_trimmed.clone();
            (guard.config.clone(), guard.snapshot.is_monitoring)
        };

        if let Some(app) = self.app.read().await.clone() {
            crate::config::save(&app, &next_cfg)?;
        }

        let pref_in = if in_trimmed.is_empty() {
            None
        } else {
            Some(in_trimmed.clone())
        };
        let pref_out = if out_trimmed.is_empty() {
            None
        } else {
            Some(out_trimmed.clone())
        };
        self.audio.set_preferred_devices(pref_in, pref_out);
        self.audio.stop();

        for _ in 0..25 {
            if !self.capture_task_running.load(Ordering::Relaxed) {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }

        let audio = self.audio.clone();
        let start_res = tokio::task::spawn_blocking(move || audio.start())
            .await
            .map_err(|e| format!("音频线程异常：{e}"))?;

        match start_res {
            Ok((devices, logs)) => {
                self.audio.set_monitoring(is_monitoring);
                self.spawn_capture_forwarder();
                let snap = {
                    let mut guard = self.inner.write().await;
                    guard.snapshot.devices = devices.clone();
                    guard.push_event(
                        "音频设备已切换",
                        &format!("输入: {} / 输出: {}", devices.input_device, devices.output_device),
                        "accent",
                    );
                    self.snapshot_locked(&guard)
                };
                for line in &logs {
                    self.push_runtime_event("音频设备", line, "info").await;
                }
                if let Some(app) = self.app.read().await.clone() {
                    let _ = app.emit("runtime://snapshot", snap.clone());
                    let _ = app.emit("runtime://config", next_cfg);
                }
                Ok(snap)
            }
            Err(e) => {
                self.push_runtime_event("音频切换失败", &e, "warn").await;
                Err(e)
            }
        }
    }

    pub async fn disconnect(&self) -> SessionSnapshot {
        let is_fmo = self.inner.read().await.config.protocol == "fmo";
        if is_fmo {
            if let Some(fmo) = self.fmo_state().await {
                fmo.stop_tx().await;
                fmo.disconnect_mqtt().await;
            }
        } else {
            self.udp.disconnect().await;
        }
        // 双协议共存：断开时不停止音频引擎与采集，保证另一协议仍可 PTT/收声
        self.heartbeat_watchdog_running
            .store(false, Ordering::Relaxed);
        if let Ok(mut tx) = self.nrl_opus_tx.lock() {
            if let Some(e) = tx.as_mut() {
                e.reset();
            }
        }
        if let Ok(mut rx) = self.nrl_opus_rx.lock() {
            *rx = None;
        }
        let mut guard = self.inner.write().await;
        guard.snapshot.connection = "disconnected".into();
        guard.nrl_connected = false;
        guard.snapshot.is_transmitting = false;
        guard.snapshot.rx_level = 0.0;
        guard.snapshot.tx_level = 0.0;
        guard.snapshot.rx_spectrum.fill(0.0);
        guard.snapshot.tx_spectrum.fill(0.0);
        guard.snapshot.queued_frames = 0;
        guard.snapshot.last_text_message = "会话已断开".into();
        guard.snapshot.active_speaker.clear();
        guard.snapshot.active_speaker_ssid = 0;
        guard.voice_session_nrl = None;
        guard.voice_session_fmo = None;
        guard.last_heartbeat_at = None;
        guard.heartbeat_timeout_reported = false;
        guard.last_heartbeat_sent_at = None;
        guard.nrl_connect_started_at = None;
        guard.latency_ewma_ms = None;
        guard.last_voice_arrival_at = None;
        guard.jitter_ewma_ms = None;
        guard.presence.clear();
        guard.push_event("链路断开", "用户主动断开当前房间连接", "warn");
        self.snapshot_locked(&guard)
    }

    pub async fn toggle_transmit(&self) -> SessionSnapshot {
        let enabled = !self.inner.read().await.snapshot.is_transmitting;
        self.set_transmit(enabled).await
    }

    pub async fn set_transmit(&self, enabled: bool) -> SessionSnapshot {
        let proto = self.inner.read().await.tx_protocol.clone();
        self.set_transmit_proto(&proto, enabled).await
    }

    /// 按指定协议发射（NRL/FMO/DMR 各自独立 PTT）。
    pub async fn set_transmit_proto(&self, protocol: &str, enabled: bool) -> SessionSnapshot {
        let _transition = self.tx_transition.lock().await;
        let mut guard = self.inner.write().await;
        let protocol = match protocol {
            "fmo" => "fmo",
            "dmr" => "dmr",
            _ => "nrl",
        };
        if guard.snapshot.is_transmitting {
            // 已有一路发射时，不允许另一路 PTT 抢占协议；也忽略来自
            // 另一协议/窗口的迟到松开事件，避免误停当前发射。
            if enabled || guard.tx_protocol != protocol {
                return self.snapshot_locked(&guard);
            }
        } else if !enabled {
            return self.snapshot_locked(&guard);
        }
        if enabled {
            guard.tx_protocol = protocol.into();
            guard.snapshot.tx_protocol = protocol.into();
        }
        guard.snapshot.is_transmitting = enabled;
        let is_fmo = protocol == "fmo";
        let is_dmr = protocol == "dmr";
        self.audio.set_transmitting(enabled);

        let detail = if enabled {
            guard.outgoing_voice_data.clear();
            guard.outgoing_voice_start = Some(Instant::now());
            if is_dmr {
                drop(guard);
                self.ensure_audio_running().await;
                if let Some(dmr) = self.dmr_state().await {
                    if let Err(err) = dmr.start_tx().await {
                        let mut guard = self.inner.write().await;
                        guard.snapshot.is_transmitting = false;
                        self.audio.set_transmitting(false);
                        guard.push_event("DMR 发射失败", &err, "warn");
                        return self.snapshot_locked(&guard);
                    }
                } else {
                    let mut guard = self.inner.write().await;
                    guard.snapshot.is_transmitting = false;
                    self.audio.set_transmitting(false);
                    guard.push_event("DMR 发射失败", "DMR 未初始化", "warn");
                    return self.snapshot_locked(&guard);
                }
                let mut guard = self.inner.write().await;
                guard.push_event("发射切换", "DMR 发射链路进入发送状态（AMBE+2）", "accent");
                return self.snapshot_locked(&guard);
            }
            if is_fmo {
                let mode = guard.config.fmo_voice_mode.clone();
                drop(guard);
                let fmo = self.fmo_state().await;
                if let Some(fmo) = fmo {
                    if let Err(err) = fmo.start_tx(&mode).await {
                        let mut guard = self.inner.write().await;
                        guard.snapshot.is_transmitting = false;
                        self.audio.set_transmitting(false);
                        guard.push_event("FMO 发射失败", &err, "warn");
                        return self.snapshot_locked(&guard);
                    }
                }
                let mut guard = self.inner.write().await;
                let mode_label = if mode == "opus" { "Opus" } else { "IMA ADPCM" };
                guard.push_event(
                    "发射切换",
                    &format!("FMO 发射链路进入发送状态（{mode_label}）"),
                    "accent",
                );
                return self.snapshot_locked(&guard);
            }
            "NRL 发射链路进入发送状态，等待真实麦克风与编码器挂接"
        } else {
            guard.snapshot.tx_level = 0.0;
            guard.snapshot.tx_spectrum.fill(0.0);
            guard.snapshot.uplink_kbps = 0.0;
            let duration_ms = guard
                .outgoing_voice_start
                .map(|s| s.elapsed().as_millis())
                .unwrap_or(0);
            let voice_data = guard.outgoing_voice_data.clone();
            guard.outgoing_voice_data.clear();
            guard.outgoing_voice_start = None;
            if is_dmr {
                drop(guard);
                if let Some(dmr) = self.dmr_state().await {
                    dmr.stop_tx().await;
                }
                if !voice_data.is_empty() && duration_ms > 100 {
                    self.emit_outgoing_voice_message_with_data(voice_data, duration_ms, "DMR")
                        .await;
                }
                if let Some(app) = self.app.read().await.clone() {
                    let _ = app.emit(
                        "dmr://audio-state",
                        serde_json::json!({
                            "slot": 0,
                            "rxLevel": 0.0,
                            "rxSpectrum": vec![0.0_f32; SPECTRUM_BANDS],
                            "txLevel": 0.0,
                            "txSpectrum": vec![0.0_f32; SPECTRUM_BANDS],
                        }),
                    );
                }
                let mut guard = self.inner.write().await;
                guard.push_event("发射切换", "DMR 发射结束，返回监听模式", "accent");
                return self.snapshot_locked(&guard);
            }
            if is_fmo {
                drop(guard);
                if let Some(fmo) = self.fmo_state().await {
                    fmo.stop_tx().await;
                }
                if !voice_data.is_empty() && duration_ms > 100 {
                    let data_copy = voice_data.clone();
                    let dur_copy = duration_ms;
                    self.emit_outgoing_voice_message_with_data(data_copy, dur_copy, "FMO")
                        .await;
                }
                let mut guard = self.inner.write().await;
                guard.push_event("发射切换", "FMO 发射结束，返回监听模式", "accent");
                return self.snapshot_locked(&guard);
            }
            if !voice_data.is_empty() && duration_ms > 100 {
                let data_copy = voice_data.clone();
                let dur_copy = duration_ms;
                drop(guard);
                self.emit_outgoing_voice_message_with_data(data_copy, dur_copy, "NRL")
                    .await;
                let mut guard = self.inner.write().await;
                guard.push_event("发射切换", "NRL 发射结束，返回监听模式", "accent");
                return self.snapshot_locked(&guard);
            }
            "NRL 发射结束，返回监听模式"
        };
        guard.push_event("发射切换", detail, "accent");
        self.snapshot_locked(&guard)
    }

    pub async fn toggle_monitor(&self) -> SessionSnapshot {
        let mut guard = self.inner.write().await;
        guard.snapshot.is_monitoring = !guard.snapshot.is_monitoring;
        self.audio.set_monitoring(guard.snapshot.is_monitoring);
        let detail = if guard.snapshot.is_monitoring {
            "监听链路已开启"
        } else {
            "监听链路已关闭"
        };
        guard.push_event("监听切换", detail, "info");
        self.snapshot_locked(&guard)
    }

    /// 语音互转（桥接）模式循环：0=关闭 → 1=FMO→NRL → 2=NRL→FMO → 3=双向 → 0。
    pub async fn cycle_bridge_mode(&self) -> SessionSnapshot {
        let new_mode = {
            let mut guard = self.inner.write().await;
            guard.snapshot.bridge_mode = (guard.snapshot.bridge_mode + 1) % 4;
            guard.snapshot.bridge_mode
        };
        // 新模式不含 NRL→FMO 位时，停掉 FMO 侧桥接发射会话
        if new_mode & 2 == 0 {
            if let Some(fmo) = self.fmo_state().await {
                fmo.bridge_stop_tx().await;
            }
            *self.fmo_bridge_last_frame.lock().unwrap() = None;
        }
        let detail = match new_mode {
            1 => "FMO→NRL",
            2 => "NRL→FMO",
            3 => "NRL⇄FMO",
            _ => "已关闭",
        };
        self.push_runtime_event("语音互转", detail, "accent").await;
        self.snapshot().await
    }

    /// 桥接发送失败日志限速：返回 true 表示本次应记录（2s 内最多一条）。
    fn bridge_warn_allowed(&self) -> bool {
        let mut last = self.bridge_warn_last_log.lock().unwrap();
        if last
            .map(|t| t.elapsed() < Duration::from_secs(2))
            .unwrap_or(false)
        {
            return false;
        }
        *last = Some(Instant::now());
        true
    }

    /// 桥接 FMO→NRL：FMO 解码出的 8k PCM 按 NRL 侧编码配置转发发射。
    /// 不做呼号回环判断：MQTT no_local（默认开启）已保证 broker 不回显本机发布的帧，
    /// 同呼号帧可能是同一台呼从网关/另一台设备真实发言，必须照常转发。
    pub async fn bridge_fmo_pcm_to_nrl(&self, pcm: &[i16], speaker: &str) {
        if self.inner.read().await.snapshot.bridge_mode & 1 == 0 {
            return;
        }
        let config = self.current_config().await;
        // 新转发突发（空闲 800ms 后首帧）记一条时间线，便于确认桥接确实在发
        let new_burst = {
            let mut last = self.fmo2nrl_bridge_last_frame.lock().unwrap();
            let burst = last
                .map(|t| t.elapsed() > Duration::from_millis(800))
                .unwrap_or(true);
            *last = Some(Instant::now());
            burst
        };
        if new_burst {
            self.push_runtime_event(
                "语音互转",
                &format!("FMO→NRL 开始转发：{speaker}"),
                "accent",
            )
            .await;
            self.spawn_fmo2nrl_bridge_watchdog();
        }
        // NRL 语音帧约定为 20ms（160 样本 @8k）。FMO 解码块是 40ms(320)/80ms(640)，
        // 统一切成 160 样本再发，使桥接流量与 PTT 流量形态一致
        // （FMO 两种解码块均为 160 的整数倍，无残帧）。
        for frame in pcm.chunks_exact(160) {
            if config.voice_codec == "opus" {
                self.send_nrl_opus_voice(&config, frame).await;
            } else if let Err(err) = self.udp.send_voice_frame(&config, frame).await {
                if self.bridge_warn_allowed() {
                    self.push_runtime_event(
                        "语音互转",
                        &format!("FMO→NRL 发送失败：{err}"),
                        "warn",
                    )
                    .await;
                }
                break;
            }
        }
    }

    /// 桥接 NRL→FMO：NRL 解码出的 8k PCM 按 FMO 侧语音模式转发发射。
    /// 不做呼号回环判断（同 FMO→NRL 方向）。
    pub async fn bridge_nrl_pcm_to_fmo(&self, pcm: &[i16], speaker: &str) {
        if self.inner.read().await.snapshot.bridge_mode & 2 == 0 {
            return;
        }
        let config = self.current_config().await;
        let Some(fmo) = self.fmo_state().await else {
            return;
        };
        let created = fmo.bridge_feed_pcm(pcm, &config.fmo_voice_mode).await;
        *self.fmo_bridge_last_frame.lock().unwrap() = Some(Instant::now());
        if created {
            self.push_runtime_event(
                "语音互转",
                &format!("NRL→FMO 开始转发：{speaker}"),
                "accent",
            )
            .await;
            self.spawn_fmo_bridge_watchdog();
        }
    }

    /// FMO 桥接发射空闲看门狗：800ms 无新帧则关闭桥接 TxSession（发 END 帧）。
    fn spawn_fmo_bridge_watchdog(&self) {
        if self.fmo_bridge_watch_running.swap(true, Ordering::Relaxed) {
            return;
        }
        let runtime = self.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_millis(200)).await;
                let Some(fmo) = runtime.fmo_state().await else {
                    break;
                };
                if fmo.bridge_tx.lock().await.is_none() {
                    break;
                }
                let idle = runtime
                    .fmo_bridge_last_frame
                    .lock()
                    .unwrap()
                    .map(|t| t.elapsed() > Duration::from_millis(800))
                    .unwrap_or(true);
                if idle {
                    fmo.bridge_stop_tx().await;
                    *runtime.fmo_bridge_last_frame.lock().unwrap() = None;
                    break;
                }
            }
            runtime.fmo_bridge_watch_running.store(false, Ordering::Relaxed);
            // 桥接发射结束，推送 snapshot 熄灭 FMO 侧 PTT 按钮
            runtime.emit_snapshot().await;
        });
    }

    /// FMO→NRL 桥接空闲看门狗：800ms 无新帧则推送 snapshot 熄灭 NRL 侧 PTT 按钮。
    fn spawn_fmo2nrl_bridge_watchdog(&self) {
        if self
            .fmo2nrl_bridge_watch_running
            .swap(true, Ordering::Relaxed)
        {
            return;
        }
        let runtime = self.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_millis(200)).await;
                let idle = runtime
                    .fmo2nrl_bridge_last_frame
                    .lock()
                    .unwrap()
                    .map(|t| t.elapsed() > Duration::from_millis(800))
                    .unwrap_or(true);
                if idle {
                    break;
                }
            }
            runtime
                .fmo2nrl_bridge_watch_running
                .store(false, Ordering::Relaxed);
            runtime.emit_snapshot().await;
        });
    }

    /// 向前端推送一次当前 snapshot（桥接发射状态变化后调用）。
    async fn emit_snapshot(&self) {
        if let Some(app) = self.app.read().await.clone() {
            let _ = app.emit("runtime://snapshot", self.snapshot().await);
        }
    }

    pub async fn update_jitter_buffer(&self, value: u32) -> SessionSnapshot {
        let mut guard = self.inner.write().await;
        guard.snapshot.devices.jitter_buffer_ms = value;
        guard.push_event(
            "调整缓冲",
            &format!("抖动缓冲更新为 {value}ms，后续会驱动真实 jitter buffer"),
            "accent",
        );
        self.snapshot_locked(&guard)
    }

    pub async fn send_text_message(
        &self,
        config: &RuntimeConfig,
        message: String,
    ) -> SessionSnapshot {
        if config.protocol == "fmo" {
            // FMO 无统一文本通道：仅在本地记录
            {
                let mut guard = self.inner.write().await;
                guard.snapshot.last_text_message = "FMO 文本消息（本地记录）".into();
                guard.push_event("FMO 文本", &message, "info");
            }
            self.emit_chat_message("self", &message, &config.callsign, config.ssid)
                .await;
            return self.snapshot().await;
        }
        let _ = self.udp.send_text(config, &message).await;
        {
            let mut guard = self.inner.write().await;
            guard.snapshot.last_text_message = "文本消息已发送".into();
            guard.push_event("文本消息", &message, "info");
        }
        self.emit_chat_message("self", &message, &config.callsign, config.ssid)
            .await;
        self.snapshot().await
    }

    pub async fn set_config(&self, config: RuntimeConfig) {
        let mut guard = self.inner.write().await;
        guard.config = config;
    }

    pub async fn save_config_snapshot(&self, config: &RuntimeConfig) -> SessionSnapshot {
        let mut guard = self.inner.write().await;
        guard.config = config.clone();
        guard.snapshot.callsign = config.callsign.clone();
        guard.snapshot.ssid = config.ssid;
        guard.snapshot.room_name = config.room_name.clone();
        guard.push_event(
            "配置已保存",
            &format!(
                "{}:{} / {}-{}",
                config.server, config.port, config.callsign, config.ssid
            ),
            "accent",
        );
        self.snapshot_locked(&guard)
    }

    pub async fn udp_send_at_state(
        &self,
        config: &RuntimeConfig,
        lines: &[String],
    ) -> Result<(), String> {
        self.udp.send_at_state(config, lines).await
    }

    pub async fn serial_tunnel_snapshot(&self) -> SerialTunnelSnapshot {
        self.serial_tunnel.snapshot().await
    }

    async fn emit_serial_tunnel_snapshot(&self) {
        if let Some(app) = self.app.read().await.clone() {
            let _ = app.emit(
                "runtime://serial-tunnel",
                self.serial_tunnel.snapshot().await,
            );
        }
    }

    async fn emit_serial_frame(&self, dir: &str, data: &[u8]) {
        if data.is_empty() {
            return;
        }
        if let Some(app) = self.app.read().await.clone() {
            let sample = &data[..data.len().min(512)];
            let _ = app.emit(
                "runtime://serial-frame",
                serde_json::json!({
                    "dir": dir,
                    "bytes": sample,
                }),
            );
        }
    }

    pub async fn start_serial_tunnel(
        &self,
        config: SerialTunnelConfig,
    ) -> Result<SerialTunnelSnapshot, String> {
        let (read_tx, mut read_rx) = tokio::sync::mpsc::unbounded_channel::<Vec<u8>>();
        let (ptt_tx, mut ptt_rx) = tokio::sync::mpsc::unbounded_channel::<bool>();
        let rt_ctrl = self.clone();
        let on_ctrl_lines: crate::serial_tunnel::CtrlLinesCallback = Arc::new(move |dtr, rts| {
            let r = rt_ctrl.clone();
            tokio::spawn(async move {
                let ptt = r.remote_ctrl.read().await.ptt_tx;
                let _ = r.send_ctrl_lines(dtr, rts, ptt).await;
            });
        });
        let snapshot = self
            .serial_tunnel
            .start_with_callbacks(config.clone(), read_tx, Some(ptt_tx), Some(on_ctrl_lines))
            .await?;
        {
            let mut guard = self.inner.write().await;
            guard.config.serial_tunnel = config;
            guard.push_event("串口透传", "串口/TCP 透传网关已启动", "accent");
        }
        self.emit_serial_tunnel_snapshot().await;
        let runtime = self.clone();
        tokio::spawn(async move {
            while let Some(data) = read_rx.recv().await {
                let config = runtime.current_config().await;
                let frame_copy = data.clone();
                match runtime.udp.send_serial_tunnel(&config, data).await {
                    Ok(()) => {
                        runtime.emit_serial_frame("tx_net", &frame_copy).await;
                        runtime.emit_serial_tunnel_snapshot().await;
                    }
                    Err(err) => {
                        runtime
                            .push_runtime_event("串口透传发送失败", &err, "warn")
                            .await;
                    }
                }
            }
        });
        let runtime_ptt = self.clone();
        tokio::spawn(async move {
            while let Some(on) = ptt_rx.recv().await {
                let (dtr, rts) = {
                    let g = runtime_ptt.remote_ctrl.read().await;
                    (g.dtr, g.rts)
                };
                let _ = runtime_ptt.send_ctrl_lines(dtr, rts, on).await;
                runtime_ptt.set_transmit_proto("nrl", on).await;
            }
        });
        Ok(snapshot)
    }

    pub async fn rigctld_snapshot(&self) -> RigctldSnapshot {
        self.rigctld.snapshot().await
    }

    pub async fn sync_rigctld_from_ui(
        &self,
        freq_hz: u64,
        mode: &str,
        s_meter: f32,
        civ_addr: u8,
        is_yaesu: bool,
    ) {
        self.rigctld
            .update_from_ui(freq_hz, mode, s_meter, civ_addr, is_yaesu)
            .await;
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn start_rigctld(
        &self,
        bind_addr: String,
        port: u16,
        civ_addr: u8,
        is_yaesu: bool,
        link_nrl_ptt: bool,
        initial_freq_hz: u64,
        initial_mode: String,
    ) -> Result<RigctldSnapshot, String> {
        {
            let mut guard = self.inner.write().await;
            guard.config.rigctld_bind = bind_addr.clone();
            guard.config.rigctld_port = port;
            guard.config.rigctld_civ_addr = civ_addr;
            guard.config.rigctld_link_nrl_ptt = link_nrl_ptt;
            if let Some(app) = self.app.read().await.clone() {
                let _ = crate::config::save(&app, &guard.config);
            }
        }
        let rt = self.clone();
        let rt_ptt = self.clone();
        let rt_cw = self.clone();
        let rt_cw_stop = self.clone();
        let rt_state = self.clone();
        let callbacks = RigctldCallbacks {
            on_cat_bytes: Arc::new(move |bytes| {
                let r = rt.clone();
                tokio::spawn(async move {
                    let _ = r.send_serial_tunnel_bytes(bytes).await;
                });
            }),
            on_ptt: Arc::new(move |on| {
                let r = rt_ptt.clone();
                tokio::spawn(async move {
                    let (dtr, rts) = {
                        let g = r.remote_ctrl.read().await;
                        (g.dtr, g.rts)
                    };
                    let _ = r.send_ctrl_lines(dtr, rts, on).await;
                    r.set_transmit_proto("nrl", on).await;
                });
            }),
            on_send_morse: Arc::new(move |text| {
                let r = rt_cw.clone();
                tokio::spawn(async move {
                    let _ = r.cw_send_text(text, None).await;
                });
            }),
            on_stop_morse: Arc::new(move || {
                let r = rt_cw_stop.clone();
                tokio::spawn(async move {
                    let _ = r.cw_abort().await;
                });
            }),
            on_state_changed: Arc::new(move |snap| {
                let r = rt_state.clone();
                tokio::spawn(async move {
                    if let Some(app) = r.app.read().await.clone() {
                        let _ = app.emit("runtime://rigctld-state", snap);
                    }
                });
            }),
        };
        self.rigctld
            .start(
                bind_addr,
                port,
                civ_addr,
                is_yaesu,
                link_nrl_ptt,
                initial_freq_hz,
                initial_mode,
                callbacks,
            )
            .await
    }

    pub async fn stop_rigctld(&self) -> RigctldSnapshot {
        let snap = self.rigctld.stop().await;
        if let Some(app) = self.app.read().await.clone() {
            let _ = app.emit("runtime://rigctld-state", snap.clone());
        }
        snap
    }

    pub async fn apply_digital_mode(
        &self,
        enabled: bool,
        digital_input: String,
        digital_output: String,
        tx_gain: f32,
        rx_gain: f32,
    ) -> Result<SessionSnapshot, String> {
        let tx_g = tx_gain.clamp(0.1, 3.0);
        let rx_g = rx_gain.clamp(0.1, 3.0);
        let (target_in, target_out) = {
            let mut guard = self.inner.write().await;
            guard.config.digital_mode = enabled;
            guard.config.digital_input_device = digital_input.trim().to_string();
            guard.config.digital_output_device = digital_output.trim().to_string();
            guard.config.digital_tx_gain = tx_g;
            guard.config.digital_rx_gain = rx_g;
            if let Some(app) = self.app.read().await.clone() {
                crate::config::save(&app, &guard.config)?;
            }
            if enabled {
                (
                    guard.config.digital_input_device.clone(),
                    guard.config.digital_output_device.clone(),
                )
            } else {
                (
                    guard.config.input_device.clone(),
                    guard.config.output_device.clone(),
                )
            }
        };

        self.audio.set_digital_bypass(enabled, rx_g);
        {
            // Reset Opus encoder so next TX switches cleanly between VOIP and AUDIO(40k)
            let mut enc = self.nrl_opus_tx.lock().unwrap();
            *enc = None;
        }
        self.audio.set_preferred_devices(
            if target_in.is_empty() { None } else { Some(target_in) },
            if target_out.is_empty() { None } else { Some(target_out) },
        );
        self.audio.stop();
        for _ in 0..25 {
            if !self.capture_task_running.load(Ordering::Relaxed) {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        let is_monitoring = self.inner.read().await.snapshot.is_monitoring;
        let audio = self.audio.clone();
        let start_res = tokio::task::spawn_blocking(move || audio.start())
            .await
            .map_err(|e| format!("音频线程异常：{e}"))?;
        let (devices, logs) = start_res?;
        self.audio.set_monitoring(is_monitoring);
        self.spawn_capture_forwarder();
        let snap = {
            let mut guard = self.inner.write().await;
            guard.snapshot.devices = devices;
            guard.push_event(
                "数字模式直通",
                if enabled {
                    "已开启 (禁用 AEC/降噪/AGC · Opus Audio 40k)"
                } else {
                    "已关闭，恢复常规语音设备与链路"
                },
                "accent",
            );
            self.snapshot_locked(&guard)
        };
        for line in &logs {
            self.push_runtime_event("音频设备", line, "info").await;
        }
        if let Some(app) = self.app.read().await.clone() {
            let _ = app.emit("runtime://snapshot", snap.clone());
        }
        Ok(snap)
    }

    pub async fn stop_serial_tunnel(&self) -> SerialTunnelSnapshot {
        let snapshot = self.serial_tunnel.stop().await;
        let (dtr, rts, ptt) = {
            let c = self.remote_ctrl.read().await;
            (c.dtr, c.rts, c.ptt_tx)
        };
        if dtr || rts || ptt {
            let _ = self.send_ctrl_lines(false, false, false).await;
        }
        {
            let mut guard = self.inner.write().await;
            guard.push_event("串口透传", "串口透传已关闭", "info");
        }
        self.emit_serial_tunnel_snapshot().await;
        snapshot
    }

    pub async fn write_serial_tunnel_data(&self, data: &[u8]) {
        self.emit_serial_frame("rx_net", data).await;
        if !self.serial_tunnel.is_running() {
            return;
        }
        match self.serial_tunnel.write(data).await {
            Ok(()) => {
                self.emit_serial_tunnel_snapshot().await;
            }
            Err(err) => {
                self.push_runtime_event("串口透传写入失败", &err, "warn")
                    .await;
            }
        }
    }

    pub async fn send_serial_tunnel_bytes(&self, data: Vec<u8>) -> Result<(), String> {
        let config = self.current_config().await;
        let frame_copy = data.clone();
        let ctrl = self.current_uplink_ctrl_bits().await;
        self.udp
            .send_serial_tunnel_ext(&config, NRL_SUBCH_SCI, ctrl, data)
            .await?;
        self.emit_serial_frame("tx_net", &frame_copy).await;
        Ok(())
    }

    pub async fn remote_ctrl_snapshot(&self) -> RemoteCtrlLines {
        self.remote_ctrl.read().await.clone()
    }

    pub async fn remote_tcp_targets_snapshot(&self) -> Vec<RemoteTcpTarget> {
        self.remote_tcp_targets.read().await.clone()
    }

    pub async fn last_switch_reply(&self) -> String {
        self.last_switch_reply.read().await.clone()
    }

    pub async fn rotator_snapshot(&self) -> RotatorSnapshot {
        self.rotctld.snapshot().await
    }

    pub async fn subch_proxy_snapshot(&self) -> SubChProxySnapshot {
        self.subch_proxy.snapshot().await
    }

    async fn current_uplink_ctrl_bits(&self) -> u8 {
        let c = self.remote_ctrl.read().await;
        let mut bits = NRL_CTRL_VALID;
        if c.dtr {
            bits |= NRL_CTRL_DTR;
        }
        if c.rts {
            bits |= NRL_CTRL_RTS;
        }
        if c.ptt_tx {
            bits |= NRL_CTRL_PTT;
        }
        bits
    }

    pub async fn send_ctrl_lines(&self, dtr: bool, rts: bool, ptt: bool) -> Result<(), String> {
        let snap = {
            let mut c = self.remote_ctrl.write().await;
            c.valid = true;
            c.dtr = dtr;
            c.rts = rts;
            c.ptt_tx = ptt;
            c.clone()
        };
        if let Some(app) = self.app.read().await.clone() {
            let _ = app.emit("runtime://remote-ctrl", snap);
        }
        let config = self.current_config().await;
        let bits = self.current_uplink_ctrl_bits().await;
        let res = self
            .udp
            .send_serial_tunnel_ext(&config, NRL_SUBCH_SCI, bits, Vec::new())
            .await;
        if (dtr || rts || ptt)
            && !self
                .remote_ptt_keepalive_running
                .swap(true, Ordering::SeqCst)
        {
            let me = self.clone();
            tokio::spawn(async move {
                loop {
                    tokio::time::sleep(std::time::Duration::from_secs(5)).await;
                    let (ldtr, lrts, lptt) = {
                        let c = me.remote_ctrl.read().await;
                        (c.dtr, c.rts, c.ptt_tx)
                    };
                    if !(ldtr || lrts || lptt) {
                        me.remote_ptt_keepalive_running
                            .store(false, Ordering::SeqCst);
                        break;
                    }
                    let cfg = me.current_config().await;
                    let b = me.current_uplink_ctrl_bits().await;
                    let _ = me
                        .udp
                        .send_serial_tunnel_ext(&cfg, NRL_SUBCH_SCI, b, Vec::new())
                        .await;
                }
            });
        }
        res
    }

    pub async fn send_subchannel_bytes(&self, sub_ch: u8, data: Vec<u8>) -> Result<(), String> {
        let config = self.current_config().await;
        let frame_copy = data.clone();
        let ctrl = self.current_uplink_ctrl_bits().await;
        self.udp
            .send_serial_tunnel_ext(&config, sub_ch, ctrl, data)
            .await?;
        self.emit_serial_frame(&format!("tx_ch{sub_ch}"), &frame_copy)
            .await;
        Ok(())
    }

    pub async fn query_remote_tcp_targets(&self) -> Result<(), String> {
        let config = self.current_config().await;
        let ctrl = self.current_uplink_ctrl_bits().await;
        self.udp
            .send_serial_tunnel_ext(&config, NRL_SUBCH_CTRL, ctrl, vec![NRL_CTRL_CMD_DIR_REQ])
            .await
    }

    pub async fn handle_incoming_type12(
        &self,
        app: &AppHandle,
        sub_channel: u8,
        ctrl_bits: u8,
        data: &[u8],
    ) {
        if (ctrl_bits & NRL_CTRL_VALID) != 0 {
            let snap = {
                let mut c = self.remote_ctrl.write().await;
                c.valid = true;
                c.cts = (ctrl_bits & NRL_CTRL_CTS) != 0;
                c.dsr = (ctrl_bits & NRL_CTRL_DSR) != 0;
                c.dcd = (ctrl_bits & NRL_CTRL_DCD) != 0;
                c.ri = (ctrl_bits & NRL_CTRL_RI) != 0;
                c.ptt_rx = (ctrl_bits & NRL_CTRL_PTT) != 0;
                c.clone()
            };
            self.serial_tunnel.push_modem_state(ctrl_bits).await;
            let _ = app.emit("runtime://remote-ctrl", snap);
        }

        match sub_channel {
            NRL_SUBCH_SCI => {
                if !data.is_empty() {
                    let _ = app.emit("rig://com-rx", data.to_vec());
                    self.write_serial_tunnel_data(data).await;
                    self.throttled_emit_snapshot(app).await;
                }
            }
            NRL_SUBCH_CW => {
                if data.first() == Some(&NRL_CW_CMD_STATUS_RESP) && data.len() > 1 {
                    if let Ok(val) = serde_json::from_slice::<serde_json::Value>(&data[1..]) {
                        let snap = {
                            let mut c = self.cw_state.write().await;
                            if let Some(s) = val.get("sending").and_then(|v| v.as_u64()) {
                                c.sending = s != 0;
                            }
                            if let Some(w) = val.get("wpm").and_then(|v| v.as_u64()) {
                                c.wpm = (w as u8).clamp(5, 45);
                            }
                            if let Some(l) = val.get("lead").and_then(|v| v.as_u64()) {
                                c.lead_ms = l as u16;
                            }
                            if let Some(h) = val.get("hang").and_then(|v| v.as_u64()) {
                                c.hang_ms = h as u16;
                            }
                            if let Some(a) = val.get("auto_ptt").and_then(|v| v.as_u64()) {
                                c.auto_ptt = a != 0;
                            }
                            c.clone()
                        };
                        let _ = app.emit("runtime://cw-state", snap);
                    }
                }
            }
            NRL_SUBCH_CTRL => {
                if data.first() == Some(&NRL_CTRL_CMD_DIR_RESP) && data.len() > 1 {
                    if let Ok(val) = serde_json::from_slice::<serde_json::Value>(&data[1..]) {
                        if let Some(arr) = val.get("targets").and_then(|v| v.as_array()) {
                            let list: Vec<RemoteTcpTarget> = arr
                                .iter()
                                .filter_map(|item| {
                                    Some(RemoteTcpTarget {
                                        ch: item.get("ch")?.as_u64()? as u8,
                                        enabled: item.get("en").and_then(|v| v.as_u64()).unwrap_or(0) != 0,
                                        kind: item.get("kind").and_then(|v| v.as_u64()).unwrap_or(0) as u8,
                                        keepalive: item.get("ka").and_then(|v| v.as_u64()).unwrap_or(0) != 0,
                                        connected: item.get("st").and_then(|v| v.as_u64()).unwrap_or(0) != 0,
                                        tx_bytes: item.get("tx").and_then(|v| v.as_u64()).unwrap_or(0),
                                        rx_bytes: item.get("rx").and_then(|v| v.as_u64()).unwrap_or(0),
                                        name: item.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                                        host: item.get("host").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                                        port: item.get("port").and_then(|v| v.as_u64()).unwrap_or(0) as u16,
                                    })
                                })
                                .collect();
                            *self.remote_tcp_targets.write().await = list.clone();
                            let _ = app.emit("runtime://remote-tcp-targets", list);
                        }
                    }
                }
            }
            ch if (1..=249).contains(&ch) => {
                if !data.is_empty() {
                    self.emit_serial_frame(&format!("rx_ch{ch}"), data).await;
                    if self.rotctld.sub_channel().await == Some(ch) {
                        self.rotctld.feed_rx_bytes(data).await;
                    }
                    if self.subch_proxy.active_sub_channel() == Some(ch) {
                        self.subch_proxy.push_downlink(data).await;
                    }
                    let sw_ch = self.inner.read().await.config.antenna_switch.sub_channel;
                    if ch == sw_ch {
                        let reply = String::from_utf8_lossy(data).trim().to_string();
                        if !reply.is_empty() {
                            *self.last_switch_reply.write().await = reply.clone();
                            let _ = app.emit("runtime://switch-reply", reply);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn start_rotctld(
        &self,
        bind_addr: String,
        port: u16,
        transport: String,
        sub_channel: u8,
        direct_host: String,
        direct_port: u16,
        speed: u8,
    ) -> Result<RotatorSnapshot, String> {
        {
            let mut g = self.inner.write().await;
            g.config.rotator.bind_addr = bind_addr.clone();
            g.config.rotator.port = port;
            g.config.rotator.transport = transport.clone();
            g.config.rotator.sub_channel = sub_channel;
            g.config.rotator.direct_host = direct_host.clone();
            g.config.rotator.direct_port = direct_port;
            g.config.rotator.speed = speed;
            if let Some(app) = self.app.read().await.clone() {
                let _ = crate::config::save(&app, &g.config);
            }
        }
        let rt_tx = self.clone();
        let rt_st = self.clone();
        let cb = RotctldCallbacks {
            on_nrl_tx: Arc::new(move |ch, bytes| {
                let r = rt_tx.clone();
                tokio::spawn(async move {
                    let _ = r.send_subchannel_bytes(ch, bytes).await;
                });
            }),
            on_state_changed: Arc::new(move |snap| {
                let r = rt_st.clone();
                tokio::spawn(async move {
                    if let Some(app) = r.app.read().await.clone() {
                        let _ = app.emit("runtime://rotctld-state", snap);
                    }
                });
            }),
        };
        self.rotctld
            .start(
                bind_addr,
                port,
                transport,
                sub_channel,
                direct_host,
                direct_port,
                speed,
                cb,
            )
            .await
    }

    pub async fn stop_rotctld(&self) -> RotatorSnapshot {
        self.rotctld.stop().await
    }

    pub async fn rotator_goto(&self, az: f32, el: Option<f32>) {
        // Ensure callback exists even when rotctld TCP listener is stopped.
        if self.rotctld.sub_channel().await.is_some() {
            let rt_tx = self.clone();
            let rt_st = self.clone();
            self.rotctld
                .set_callbacks(RotctldCallbacks {
                    on_nrl_tx: Arc::new(move |ch, bytes| {
                        let r = rt_tx.clone();
                        tokio::spawn(async move {
                            let _ = r.send_subchannel_bytes(ch, bytes).await;
                        });
                    }),
                    on_state_changed: Arc::new(move |snap| {
                        let r = rt_st.clone();
                        tokio::spawn(async move {
                            if let Some(app) = r.app.read().await.clone() {
                                let _ = app.emit("runtime://rotctld-state", snap);
                            }
                        });
                    }),
                })
                .await;
        }
        self.rotctld.goto(az, el).await;
    }

    pub async fn rotator_stop(&self) {
        self.rotctld.stop_motion().await;
    }

    pub async fn rotator_set_speed(&self, speed: u8) {
        self.rotctld.set_speed(speed).await;
    }

    pub async fn rotator_poll(&self) {
        self.rotctld.poll_position().await;
    }

    pub async fn start_subch_proxy(
        &self,
        bind_addr: String,
        local_port: u16,
        sub_channel: u8,
    ) -> Result<SubChProxySnapshot, String> {
        {
            let mut g = self.inner.write().await;
            g.config.tcp_map.bind_addr = bind_addr.clone();
            g.config.tcp_map.local_port = local_port;
            g.config.tcp_map.sub_channel = sub_channel;
            if let Some(app) = self.app.read().await.clone() {
                let _ = crate::config::save(&app, &g.config);
            }
        }
        let rt = self.clone();
        self.subch_proxy
            .start(
                bind_addr,
                local_port,
                sub_channel,
                Arc::new(move |ch, bytes| {
                    let r = rt.clone();
                    tokio::spawn(async move {
                        let _ = r.send_subchannel_bytes(ch, bytes).await;
                    });
                }),
            )
            .await
    }

    pub async fn stop_subch_proxy(&self) -> SubChProxySnapshot {
        self.subch_proxy.stop().await
    }

    pub async fn cw_snapshot(&self) -> CwKeyerSnapshot {
        self.cw_state.read().await.clone()
    }

    async fn emit_cw_state(&self) {
        let snap = self.cw_state.read().await.clone();
        if let Some(app) = self.app.read().await.clone() {
            let _ = app.emit("runtime://cw-state", snap);
        }
    }

    pub async fn cw_send_text(&self, text: String, wpm_override: Option<u8>) -> Result<(), String> {
        let clean = text.trim().to_ascii_uppercase();
        if clean.is_empty() {
            return Ok(());
        }
        let (wpm, sidetone, tone_hz) = {
            let cfg = self.inner.read().await.config.cw.clone();
            let w = wpm_override.unwrap_or(cfg.wpm).clamp(5, 45);
            let mut st = self.cw_state.write().await;
            st.wpm = w;
            st.last_text = clean.clone();
            st.sending = true;
            st.last_error.clear();
            (w, st.sidetone_enabled, cfg.sidetone_hz)
        };
        if sidetone {
            let pcm = synthesize_cw_sidetone_8k(&clean, wpm, tone_hz);
            let me = self.clone();
            tokio::spawn(async move {
                // Feed in 160-sample chunks (20ms) so playback starts immediately.
                for chunk in pcm.chunks(160) {
                    me.enqueue_monitor_pcm(chunk);
                    tokio::time::sleep(std::time::Duration::from_millis(18)).await;
                }
            });
        }
        let mut payload = Vec::with_capacity(2 + clean.len());
        payload.push(NRL_CW_CMD_TEXT);
        payload.push(wpm);
        payload.extend_from_slice(clean.as_bytes());
        let res = self.send_subchannel_bytes(NRL_SUBCH_CW, payload).await;
        self.emit_cw_state().await;
        res
    }

    pub async fn cw_abort(&self) -> Result<(), String> {
        {
            let mut st = self.cw_state.write().await;
            st.sending = false;
        }
        let res = self
            .send_subchannel_bytes(NRL_SUBCH_CW, vec![NRL_CW_CMD_ABORT])
            .await;
        self.emit_cw_state().await;
        res
    }

    pub async fn cw_direct_key(&self, key_down: bool) -> Result<(), String> {
        {
            let mut st = self.cw_state.write().await;
            st.sending = key_down;
        }
        let res = self
            .send_subchannel_bytes(NRL_SUBCH_CW, vec![NRL_CW_CMD_DIRECT, u8::from(key_down)])
            .await;
        self.emit_cw_state().await;
        res
    }

    pub async fn cw_set_config(
        &self,
        wpm: u8,
        lead_ms: u16,
        hang_ms: u16,
        auto_ptt: bool,
        sidetone_enabled: bool,
    ) -> Result<(), String> {
        let w = wpm.clamp(5, 45);
        let l = lead_ms.min(500);
        let h = hang_ms.min(3000);
        {
            let mut g = self.inner.write().await;
            g.config.cw.wpm = w;
            g.config.cw.lead_ms = l;
            g.config.cw.hang_ms = h;
            g.config.cw.auto_ptt = auto_ptt;
            g.config.cw.sidetone_enabled = sidetone_enabled;
            if let Some(app) = self.app.read().await.clone() {
                let _ = crate::config::save(&app, &g.config);
            }
        }
        {
            let mut st = self.cw_state.write().await;
            st.wpm = w;
            st.lead_ms = l;
            st.hang_ms = h;
            st.auto_ptt = auto_ptt;
            st.sidetone_enabled = sidetone_enabled;
        }
        let mut payload = vec![NRL_CW_CMD_CONFIG, w];
        payload.extend_from_slice(&l.to_be_bytes());
        payload.extend_from_slice(&h.to_be_bytes());
        payload.push(u8::from(auto_ptt));
        let res = self.send_subchannel_bytes(NRL_SUBCH_CW, payload).await;
        self.emit_cw_state().await;
        res
    }

    pub async fn cw_query_status(&self) -> Result<(), String> {
        self.send_subchannel_bytes(NRL_SUBCH_CW, vec![NRL_CW_CMD_STATUS_REQ])
            .await
    }

    pub async fn cw_set_rx_decode(&self, enabled: bool) {
        self.cw_rx_decode_enabled.store(enabled, Ordering::Relaxed);
        {
            let mut g = self.inner.write().await;
            g.config.cw.rx_decode_enabled = enabled;
            if let Some(app) = self.app.read().await.clone() {
                let _ = crate::config::save(&app, &g.config);
            }
        }
        {
            let mut st = self.cw_state.write().await;
            st.rx_decode_enabled = enabled;
        }
        self.emit_cw_state().await;
    }

    pub async fn cw_clear_rx_text(&self) {
        if let Ok(mut dec) = self.cw_rx_decoder.lock() {
            dec.clear();
        }
        {
            let mut st = self.cw_state.write().await;
            st.rx_text.clear();
        }
        self.emit_cw_state().await;
    }

    pub async fn start_winkeyer(&self, bind_addr: String, port: u16) -> Result<CwKeyerSnapshot, String> {
        let initial_wpm = {
            let mut g = self.inner.write().await;
            g.config.cw.winkeyer_bind = bind_addr.clone();
            g.config.cw.winkeyer_port = port;
            if let Some(app) = self.app.read().await.clone() {
                let _ = crate::config::save(&app, &g.config);
            }
            g.config.cw.wpm
        };
        let rt_t = self.clone();
        let rt_a = self.clone();
        let rt_d = self.clone();
        let rt_c = self.clone();
        let rt_s = self.clone();
        let cb = WinKeyerCallbacks {
            on_text: Arc::new(move |txt, wpm| {
                let r = rt_t.clone();
                tokio::spawn(async move {
                    let _ = r.cw_send_text(txt, Some(wpm)).await;
                });
            }),
            on_abort: Arc::new(move || {
                let r = rt_a.clone();
                tokio::spawn(async move {
                    let _ = r.cw_abort().await;
                });
            }),
            on_direct_key: Arc::new(move |kd| {
                let r = rt_d.clone();
                tokio::spawn(async move {
                    let _ = r.cw_direct_key(kd).await;
                });
            }),
            on_config: Arc::new(move |wpm_opt, lh_opt| {
                let r = rt_c.clone();
                tokio::spawn(async move {
                    let cur = r.cw_state.read().await.clone();
                    let w = wpm_opt.unwrap_or(cur.wpm);
                    let (l, h) = lh_opt.unwrap_or((cur.lead_ms, cur.hang_ms));
                    let _ = r.cw_set_config(w, l, h, cur.auto_ptt, cur.sidetone_enabled).await;
                });
            }),
            on_clients_changed: Arc::new(move |running, bind, p, cnt| {
                let r = rt_s.clone();
                tokio::spawn(async move {
                    {
                        let mut st = r.cw_state.write().await;
                        st.winkeyer_running = running;
                        st.winkeyer_bind = bind;
                        st.winkeyer_port = p;
                        st.winkeyer_clients = cnt;
                    }
                    r.emit_cw_state().await;
                });
            }),
        };
        let (b, p) = self.winkeyer.start(bind_addr, port, initial_wpm, cb).await?;
        {
            let mut st = self.cw_state.write().await;
            st.winkeyer_running = true;
            st.winkeyer_bind = b;
            st.winkeyer_port = p;
            st.last_error.clear();
        }
        let snap = self.cw_snapshot().await;
        self.emit_cw_state().await;
        Ok(snap)
    }

    pub async fn stop_winkeyer(&self) -> CwKeyerSnapshot {
        self.winkeyer.stop().await;
        {
            let mut st = self.cw_state.write().await;
            st.winkeyer_running = false;
            st.winkeyer_clients = 0;
        }
        let snap = self.cw_snapshot().await;
        self.emit_cw_state().await;
        snap
    }

    pub async fn send_radio_json_text(&self, message: String) -> Result<(), String> {
        let config = self.current_config().await;
        self.udp.send_text(&config, &message).await
    }

    pub async fn current_config(&self) -> RuntimeConfig {
        self.inner.read().await.config.clone()
    }

    pub async fn at_state_lines(&self) -> Vec<String> {
        let guard = self.inner.read().await;
        let duck_mic = if guard.at_state.duck_mic { "ON" } else { "OFF" };
        let duck_music = if guard.at_state.duck_music {
            "ON"
        } else {
            "OFF"
        };
        vec![
            "AT+PLAY_ID=1".into(),
            "AT+PREW=1".into(),
            "AT+NEXT=1".into(),
            "AT+PAUSE=1".into(),
            format!("AT+VOLUME={}", guard.at_state.volume),
            format!("AT+DUCK_MIC={duck_mic}"),
            format!("AT+DUCK_MUSIC={duck_music}"),
            format!("AT+DUCK_SCALE={}", guard.at_state.duck_scale),
        ]
    }

    pub async fn push_runtime_event(&self, title: &str, detail: &str, tone: &str) {
        let event = {
            let mut guard = self.inner.write().await;
            guard.push_event(title, detail, tone)
        };
        let has_app = self.app.read().await.is_some();
        eprintln!("[Runtime] push_runtime_event: title={title:?} has_app={has_app}");
        if let Some(app) = self.app.read().await.clone() {
            let r1 = app.emit("runtime://timeline", &event);
            let r2 = app.emit("runtime://snapshot", self.snapshot().await);
            eprintln!("[Runtime] emit timeline={r1:?} snapshot={r2:?}");
        }
    }

    pub async fn note_voice_frame(
        &self,
        callsign: String,
        ssid: u8,
        samples: usize,
        level: f32,
        spectrum: &[f32],
        pcm_data: &[i16],
    ) {
        self.note_voice_frame_impl(
            callsign, ssid, samples, level, spectrum, pcm_data, true, "nrl",
        )
        .await
    }

    /// FMO 专用：录音与会话逻辑与 NRL 一致，但不更新共享显示字段
    /// （rx_spectrum/rx_level/active_speaker 等保持 NRL 独立，FMO 用自己的 fmo.stats）。
    pub async fn note_fmo_voice_frame(
        &self,
        callsign: String,
        samples: usize,
        level: f32,
        spectrum: &[f32],
        pcm_data: &[i16],
    ) {
        self.note_voice_frame_impl(
            callsign, 0, samples, level, spectrum, pcm_data, false, "fmo",
        )
        .await
    }

    pub async fn note_dmr_voice_frame(
        &self,
        callsign: String,
        samples: usize,
        level: f32,
        spectrum: &[f32],
        pcm_data: &[i16],
    ) {
        self.note_voice_frame_impl(
            callsign, 0, samples, level, spectrum, pcm_data, false, "dmr",
        )
        .await
    }

    pub async fn note_wall_voice_frame(&self, callsign: String, pcm_data: &[i16]) {
        if pcm_data.is_empty() {
            return;
        }
        {
            let guard = self.inner.read().await;
            if !guard.config.record_wall {
                return;
            }
        }
        self.note_voice_frame_impl(
            callsign, 0, pcm_data.len(), 0.0, &[], pcm_data, false, "wall",
        )
        .await
    }

    async fn note_voice_frame_impl(
        &self,
        callsign: String,
        ssid: u8,
        samples: usize,
        level: f32,
        spectrum: &[f32],
        pcm_data: &[i16],
        update_display: bool,
        protocol: &'static str,
    ) {
        let now = Instant::now();
        let emitted = Vec::new();
        // 在持有写锁期间收集需要 emit 的旧会话，锁释放后再发送
        // 不能在写锁内调用 emit_voice_message：该函数会再次获取 inner.read()，同一 task
        // 内持有写锁再等读锁会永久死锁，导致所有后续锁操作（包括群组切换的 save_config）卡住
        let finished_session: Option<(VoiceSession, u128)> = {
            let mut guard = self.inner.write().await;
            if update_display {
                // RFC 3550 风格的抖动估算：|到达间隔 - 期望间隔| 的 EWMA，期望间隔=20ms（160 样本 @ 8kHz）
                if let Some(prev) = guard.last_voice_arrival_at {
                    let delta_ms = now.saturating_duration_since(prev).as_secs_f32() * 1000.0;
                    let expected_ms = (samples as f32 / 8.0).max(1.0);
                    let dev = (delta_ms - expected_ms).abs();
                    let next = match guard.jitter_ewma_ms {
                        Some(prev) => prev + (dev - prev) / 16.0,
                        None => dev,
                    };
                    guard.jitter_ewma_ms = Some(next);
                    guard.snapshot.jitter_ms = next.round().max(0.0) as u32;
                }
                guard.last_voice_arrival_at = Some(now);
                guard.snapshot.active_speaker = callsign.clone();
                guard.snapshot.active_speaker_ssid = ssid;
                guard.snapshot.rx_level = level;
                guard.snapshot.rx_spectrum = spectrum.to_vec();
                guard.snapshot.queued_frames = (samples / 160).max(1) as u32;
                guard.snapshot.downlink_kbps = packet_kbps(samples / 2);
                guard.push_presence(&callsign, ssid, "远端节点", "speaking");
            }

            // 按协议选槽：NRL/FMO/DMR 各自独立，同协议不同说话人才顶会话
            let slot = if protocol == "fmo" {
                &mut guard.voice_session_fmo
            } else if protocol == "dmr" {
                &mut guard.voice_session_dmr
            } else if protocol == "wall" {
                &mut guard.voice_session_wall
            } else {
                &mut guard.voice_session_nrl
            };
            match slot.take() {
                Some(mut session) if session.callsign == callsign && session.ssid == ssid => {
                    session.last_seen_at = now;
                    let next_len = session.audio_data.len().saturating_add(pcm_data.len());
                    if next_len <= MAX_VOICE_SESSION_SAMPLES {
                        session.audio_data.extend_from_slice(pcm_data);
                        *slot = Some(session);
                        None
                    } else {
                        let remaining =
                            MAX_VOICE_SESSION_SAMPLES.saturating_sub(session.audio_data.len());
                        if remaining > 0 {
                            session.audio_data.extend_from_slice(&pcm_data[..remaining]);
                        }
                        let elapsed = now.duration_since(session.started_at).as_millis();
                        let mut new_session = VoiceSession {
                            callsign: callsign.clone(),
                            ssid,
                            protocol,
                            started_at: now,
                            last_seen_at: now,
                            audio_data: Vec::new(),
                        };
                        if remaining < pcm_data.len() {
                            new_session
                                .audio_data
                                .extend_from_slice(&pcm_data[remaining..]);
                        }
                        *slot = Some(new_session);
                        Some((session, elapsed))
                    }
                }
                Some(session) => {
                    let elapsed = now.duration_since(session.started_at).as_millis();
                    let mut new_session = VoiceSession {
                        callsign: callsign.clone(),
                        ssid,
                        protocol,
                        started_at: now,
                        last_seen_at: now,
                        audio_data: Vec::new(),
                    };
                    new_session.audio_data.extend_from_slice(pcm_data);
                    *slot = Some(new_session);
                    Some((session, elapsed))
                }
                None => {
                    let mut new_session = VoiceSession {
                        callsign: callsign.clone(),
                        ssid,
                        protocol,
                        started_at: now,
                        last_seen_at: now,
                        audio_data: Vec::new(),
                    };
                    new_session.audio_data.extend_from_slice(pcm_data);
                    *slot = Some(new_session);
                    None
                }
            }
        }; // 写锁在此处释放
           // 锁释放后再 emit，避免 emit_voice_message 内的 inner.read() 与写锁死锁
        if let Some((session, elapsed)) = finished_session {
            self.emit_voice_message(&session, elapsed).await;
        }
        self.emit_runtime_updates(emitted).await;
    }

    pub async fn note_transmit_frame(&self, samples: usize, level: f32, spectrum: &[f32]) {
        {
            let mut guard = self.inner.write().await;
            if !guard.snapshot.is_transmitting {
                return;
            }
            guard.snapshot.tx_level = level;
            guard.snapshot.tx_spectrum = spectrum.to_vec();
            guard.snapshot.uplink_kbps = packet_kbps(samples / 2);
        }
        if let Some(app) = self.app.read().await.clone() {
            self.throttled_emit_audio_state(&app).await;
        }
    }

    pub fn enqueue_received_pcm(&self, pcm: &[i16], channel: RxChannel) {
        self.audio.enqueue_received_pcm(pcm, channel);
        if channel == RxChannel::Nrl && self.cw_rx_decode_enabled.load(Ordering::Relaxed) {
            let decoded_info = self.cw_rx_decoder.lock().ok().and_then(|mut dec| {
                let newly = dec.feed(pcm);
                if newly.is_empty() {
                    None
                } else {
                    Some((dec.decoded_text.clone(), dec.estimated_wpm))
                }
            });
            if let Some((text, est_wpm)) = decoded_info {
                let me = self.clone();
                tokio::spawn(async move {
                    {
                        let mut st = me.cw_state.write().await;
                        st.rx_text = text;
                        st.rx_wpm = est_wpm;
                    }
                    me.emit_cw_state().await;
                });
            }
        }
    }

    pub fn enqueue_monitor_pcm(&self, pcm: &[i16]) {
        let _ = self.audio.ensure_monitor_output();
        self.audio.enqueue_received_pcm(pcm, RxChannel::Monitor);
    }

    pub fn analyze_pcm(pcm: &[i16]) -> (f32, Vec<f32>) {
        let analysis = analyze_pcm_frame(pcm);
        (analysis.level, analysis.spectrum.to_vec())
    }

    pub fn set_monitor_audio_enabled(&self, enabled: bool) {
        self.audio.set_monitor_enabled(enabled);
    }

    pub async fn note_remote_activity(&self, callsign: &str, ssid: u8, state: &str) {
        let mut guard = self.inner.write().await;
        guard.push_presence(callsign, ssid, "远端节点", state);
    }

    pub async fn note_heartbeat_sent(&self) {
        let mut guard = self.inner.write().await;
        if guard.last_heartbeat_sent_at.is_none() {
            guard.last_heartbeat_sent_at = Some(Instant::now());
        }
    }

    pub async fn note_heartbeat(&self, callsign: &str, ssid: u8) {
        let mut emitted = Vec::new();
        {
            let mut guard = self.inner.write().await;
            let first_confirm = guard.last_heartbeat_at.is_none();
            let recovered = guard.heartbeat_timeout_reported;
            let now = Instant::now();
            if let Some(sent_at) = guard.last_heartbeat_sent_at.take() {
                let rtt_ms = now.saturating_duration_since(sent_at).as_secs_f32() * 1000.0;
                let next = match guard.latency_ewma_ms {
                    Some(prev) => prev + (rtt_ms - prev) * 0.2,
                    None => rtt_ms,
                };
                guard.latency_ewma_ms = Some(next);
                guard.snapshot.latency_ms = next.round().max(0.0) as u32;
            }
            guard.push_presence(callsign, ssid, "远端节点", "online");
            guard.nrl_connected = true;
            guard.snapshot.connection = "connected".into();
            guard.snapshot.last_text_message = format!("收到 {}-{} 心跳确认", callsign, ssid);
            guard.last_heartbeat_at = Some(now);
            guard.heartbeat_timeout_reported = false;
            if recovered {
                emitted.push(guard.push_event(
                    "心跳恢复",
                    &format!("{}-{} 心跳恢复正常", callsign, ssid),
                    "accent",
                ));
            } else if first_confirm {
                emitted.push(guard.push_event(
                    "心跳已建立",
                    &format!("收到 {}-{} 首次心跳确认", callsign, ssid),
                    "info",
                ));
            }
        }
        self.emit_runtime_updates(emitted).await;
    }

    pub async fn apply_text_message(&self, text: &str) {
        let mut guard = self.inner.write().await;
        guard.snapshot.last_text_message = text.into();
    }

    pub async fn note_text_message(&self, text: &str, callsign: &str, ssid: u8) {
        self.emit_chat_message("remote", text, callsign, ssid).await;
    }

    pub async fn apply_at_command(&self, command: &str, value: &str) {
        let mut guard = self.inner.write().await;
        guard.at_state.last_command = format!("{command}={value}");
        match command {
            "AT+VOLUME" => {
                if let Ok(parsed) = value.parse::<u8>() {
                    guard.at_state.volume = parsed.min(100);
                }
            }
            "AT+DUCK_MIC" => {
                guard.at_state.duck_mic = value.eq_ignore_ascii_case("ON");
            }
            "AT+DUCK_MUSIC" => {
                guard.at_state.duck_music = value.eq_ignore_ascii_case("ON");
            }
            "AT+DUCK_SCALE" => {
                if let Ok(parsed) = value.parse::<u8>() {
                    guard.at_state.duck_scale = parsed.min(100);
                }
            }
            _ => {}
        }
    }

    async fn ensure_audio_started(&self) {
        {
            let cfg = self.current_config().await;
            let pref_in = {
                let s = cfg.input_device.trim();
                if s.is_empty() { None } else { Some(s.to_string()) }
            };
            let pref_out = {
                let s = cfg.output_device.trim();
                if s.is_empty() { None } else { Some(s.to_string()) }
            };
            self.audio.set_preferred_devices(pref_in, pref_out);
        }
        eprintln!("[Runtime] ensure_audio_started: calling audio.start()");
        match self.audio.start() {
            Ok((devices, logs)) => {
                eprintln!(
                    "[Runtime] audio.start() OK: input={} output={}",
                    devices.input_device, devices.output_device
                );
                {
                    let mut guard = self.inner.write().await;
                    guard.snapshot.devices = devices.clone();
                }
                self.audio.set_monitoring(true);
                for line in &logs {
                    self.push_runtime_event("音频设备", line, "info").await;
                }
                let input_mode = if devices.input_resampling {
                    format!("{}Hz→8000Hz重采样", devices.input_device_rate)
                } else {
                    "8000Hz直通".to_string()
                };
                let output_mode = if devices.output_resampling {
                    format!("8000Hz→{}Hz重采样", devices.output_device_rate)
                } else {
                    "8000Hz直通".to_string()
                };
                self.push_runtime_event(
                    "音频链已启动",
                    &format!(
                        "输入: {}({}) / 输出: {}({})",
                        devices.input_device, input_mode, devices.output_device, output_mode
                    ),
                    "accent",
                )
                .await;
            }
            Err(err) => {
                eprintln!("[Runtime] audio.start() FAILED: {err}");
                self.push_runtime_event("音频启动失败", &err, "warn").await;
            }
        }
    }

    fn spawn_capture_forwarder(&self) {
        if self.capture_task_running.swap(true, Ordering::Relaxed) {
            return;
        }
        let Some(mut rx) = self.audio.take_capture_receiver() else {
            self.capture_task_running.store(false, Ordering::Relaxed);
            return;
        };
        let runtime = self.clone();
        tokio::spawn(async move {
            while let Some(mut frame) = rx.recv().await {
                let config = runtime.current_config().await;
                if config.digital_mode && (config.digital_tx_gain - 1.0).abs() > 0.01 {
                    let g = config.digital_tx_gain;
                    for s in &mut frame {
                        *s = (*s as f32 * g).clamp(i16::MIN as f32, i16::MAX as f32) as i16;
                    }
                }
                let tx_proto = runtime.inner.read().await.tx_protocol.clone();
                let analysis = analyze_pcm_frame(&frame);
                runtime
                    .note_transmit_frame(frame.len(), analysis.level, &analysis.spectrum)
                    .await;
                let is_transmitting = runtime.inner.read().await.snapshot.is_transmitting;
                if is_transmitting {
                    let mut guard = runtime.inner.write().await;
                    guard.outgoing_voice_data.extend_from_slice(&frame);
                }
                if tx_proto == "dmr" {
                    if is_transmitting {
                        if let Some(dmr) = runtime.dmr_state().await {
                            dmr.feed_pcm(&frame);
                        }
                        if let Some(app) = runtime.app.read().await.clone() {
                            let _ = app.emit(
                                "dmr://audio-state",
                                serde_json::json!({
                                    "slot": 0,
                                    "rxLevel": 0.0,
                                    "rxSpectrum": vec![0.0_f32; SPECTRUM_BANDS],
                                    "txLevel": analysis.level,
                                    "txSpectrum": analysis.spectrum.to_vec(),
                                }),
                            );
                        }
                    }
                } else if tx_proto == "fmo" {
                    if is_transmitting {
                        if let Some(fmo) = runtime.fmo_state().await {
                            fmo.feed_pcm(&frame).await;
                        }
                    }
                } else if config.voice_codec == "opus" {
                    runtime.send_nrl_opus_voice(&config, &frame).await;
                } else {
                    let _ = runtime.udp.send_voice_frame(&config, &frame).await;
                }
            }
            runtime.capture_task_running.store(false, Ordering::Relaxed);
        });
    }

    /// NRL type=8 Opus 接收解码：16k 解码 → 8k 下采样 → i16。
    pub async fn decode_nrl_opus_frame(&self, packet: &[u8]) -> Option<Vec<i16>> {
        let mut init_err: Option<String> = None;
        let decoded = {
            let mut decoder = self.nrl_opus_rx.lock().unwrap();
            if decoder.is_none() {
                match NrlOpusDecoder::new() {
                    Ok(d) => {
                        *decoder = Some(d);
                        decoder.as_mut().unwrap().decode(packet).ok()
                    }
                    Err(err) => {
                        init_err = Some(err);
                        None
                    }
                }
            } else {
                decoder.as_mut().unwrap().decode(packet).ok()
            }
        };
        if let Some(err) = init_err {
            self.push_runtime_event("Opus 解码器初始化失败", &err, "warn")
                .await;
            return None;
        }
        decoded.map(|pcm16| crate::opus::resample_16k_to_8k(&pcm16))
    }

    /// NRL type=8 Opus 发射：8k PCM → 16k 上采样 → Opus 包 → UDP。
    async fn send_nrl_opus_voice(&self, config: &RuntimeConfig, frame: &[i16]) {
        let mut init_err: Option<String> = None;
        let packets: Vec<Vec<u8>> = {
            let mut encoder = self.nrl_opus_tx.lock().unwrap();
            if encoder.is_none() {
                match NrlOpusEncoder::new_with_mode(config.digital_mode) {
                    Ok(e) => {
                        *encoder = Some(e);
                        match encoder.as_mut().unwrap().feed(frame) {
                            Ok(pkts) => pkts,
                            Err(err) => {
                                init_err = Some(err);
                                Vec::new()
                            }
                        }
                    }
                    Err(err) => {
                        init_err = Some(err);
                        Vec::new()
                    }
                }
            } else {
                match encoder.as_mut().unwrap().feed(frame) {
                    Ok(pkts) => pkts,
                    Err(err) => {
                        init_err = Some(err);
                        Vec::new()
                    }
                }
            }
        };
        if let Some(err) = init_err {
            self.push_runtime_event("Opus 编码失败", &err, "warn").await;
            return;
        }
        for pkt in packets {
            let _ = self.udp.send_voice_frame_opus(config, &pkt).await;
        }
    }

    fn spawn_heartbeat_watchdog(&self) {
        if self
            .heartbeat_watchdog_running
            .swap(true, Ordering::Relaxed)
        {
            return;
        }
        let runtime = self.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(1)).await;
                let mut emitted = Vec::new();
                {
                    let mut guard = runtime.inner.write().await;
                    if guard.snapshot.connection == "disconnected" {
                        // Keep one lightweight watchdog alive for later manual
                        // reconnects. The UDP heartbeat task itself is stopped
                        // by UdpSession::disconnect().
                        continue;
                    }
                    let Some(last_activity_at) =
                        guard.last_heartbeat_at.or(guard.nrl_connect_started_at)
                    else {
                        continue;
                    };
                    if guard.heartbeat_timeout_reported
                        || last_activity_at.elapsed() < Duration::from_secs(6)
                    {
                        continue;
                    }
                    guard.heartbeat_timeout_reported = true;
                    guard.snapshot.last_text_message =
                        "服务器心跳超时，保持 Socket 与心跳等待恢复".into();
                    emitted.push(guard.push_event(
                        "心跳超时",
                        "超过 6 秒未收到服务器心跳确认，连接保持打开并继续发送心跳",
                        "warn",
                    ));
                }
                runtime.emit_runtime_updates(emitted).await;
            }
        });
    }

    fn spawn_voice_session_watchdog(&self) {
        if self.voice_watchdog_running.swap(true, Ordering::Relaxed) {
            return;
        }
        let runtime = self.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_millis(200)).await;
                let emitted = Vec::new();
                let session_info = {
                    let mut guard = runtime.inner.write().await;
                    // NRL/FMO/DMR 三个槽各自检查超时（1s 无新帧视为发言结束）
                    let mut finished = Vec::new();
                    {
                        let RuntimeData {
                            voice_session_nrl,
                            voice_session_wall,
                            voice_session_fmo,
                            voice_session_dmr,
                            ..
                        } = &mut *guard;
                        for slot in [
                            voice_session_nrl,
                            voice_session_wall,
                            voice_session_fmo,
                            voice_session_dmr,
                        ] {
                            let Some(session) = slot.take() else {
                                continue;
                            };
                            if session.last_seen_at.elapsed() < Duration::from_secs(1) {
                                *slot = Some(session);
                                continue;
                            }
                            let elapsed = session
                                .last_seen_at
                                .duration_since(session.started_at)
                                .as_millis();
                            finished.push((session, elapsed));
                        }
                    }
                    // 只有 NRL 会话结束时才清 NRL 的显示状态（FMO/DMR 有独立统计）
                    if finished.iter().any(|(s, _)| s.protocol == "nrl") {
                        guard.snapshot.rx_level = 0.0;
                        guard.snapshot.rx_spectrum.fill(0.0);
                        guard.snapshot.queued_frames = 0;
                        guard.snapshot.downlink_kbps = 0.0;
                        guard.snapshot.active_speaker.clear();
                        guard.snapshot.active_speaker_ssid = 0;
                        guard.last_voice_arrival_at = None;
                    }
                    finished
                };
                if !session_info.is_empty() {
                    for (session, elapsed) in session_info {
                        runtime.emit_voice_message(&session, elapsed).await;
                    }
                    // 语音结束后主动推一次 snapshot，通知前端 rx_level/rx_spectrum 已归零
                    // watchdog 已将这些字段清零（write lock 内），但没有 emit，前端会一直显示旧波形
                    if let Some(app) = runtime.app.read().await.clone() {
                        let _ = app.emit(
                            "runtime://audio-state",
                            runtime.realtime_audio_state().await,
                        );
                        let _ = app.emit("runtime://snapshot", runtime.snapshot().await);
                    }
                }
                runtime.emit_runtime_updates(emitted).await;
            }
        });
    }

    async fn emit_runtime_updates(&self, events: Vec<TimelineEvent>) {
        if events.is_empty() {
            return;
        }
        if let Some(app) = self.app.read().await.clone() {
            for event in events {
                let _ = app.emit("runtime://timeline", event);
            }
            let _ = app.emit("runtime://snapshot", self.snapshot().await);
        }
    }

    async fn emit_chat_message(&self, side: &str, text: &str, callsign: &str, ssid: u8) {
        if let Some(app) = self.app.read().await.clone() {
            let id = {
                let mut guard = self.inner.write().await;
                guard.tick += 1;
                guard.tick
            };
            let time = chrono_local_now();
            let event = ChatMessageEvent {
                id: format!("chat-{id}"),
                side: side.into(),
                text: text.into(),
                meta: format!("{callsign}-{ssid}"),
                time,
                type_: None,
                waveform: None,
                file_path: None,
                duration: None,
            };
            let _ = app.emit("runtime://chat-message", event);
        }
    }

    async fn emit_voice_message(&self, session: &VoiceSession, duration_ms: u128) {
        // 过短的碎片会话（<100ms）不产生消息/录音，与发射侧口径一致
        if duration_ms < 100 {
            return;
        }
        let (record_enabled, voice_save_path) = {
            let guard = self.inner.read().await;
            (
                guard.config.is_recording_enabled(session.protocol),
                guard.config.voice_save_path.clone(),
            )
        };
        let file_path = if record_enabled {
            match voice_file_path(
                session.protocol,
                "RX",
                &session.callsign,
                session.ssid,
                duration_ms,
                &voice_save_path,
            ) {
                Ok(path) => Some(path),
                Err(e) => {
                    eprintln!("[Runtime] Failed to prepare voice path: {}", e);
                    None
                }
            }
        } else {
            None
        };

        // 先立即 emit chat 消息，保证前端通话记录出现不被文件写入延迟（即使录音关闭也生成一条通话记录）
        if let Some(app) = self.app.read().await.clone() {
            let id = {
                let mut guard = self.inner.write().await;
                guard.tick += 1;
                guard.tick
            };
            let time = chrono_local_now();
            let duration_sec = duration_ms as f64 / 1000.0;
            let event = ChatMessageEvent {
                id: format!("chat-{id}"),
                side: "remote".into(),
                text: String::new(),
                meta: format!(
                    "{}-{}-{}-{}",
                    session.protocol.to_uppercase(),
                    session.callsign,
                    session.ssid,
                    format!("{:.1}s", duration_sec)
                ),
                time,
                type_: Some("voice".into()),
                waveform: if record_enabled {
                    Some(build_waveform_preview(&session.audio_data, 40))
                } else {
                    None
                },
                file_path: file_path
                    .as_ref()
                    .map(|path| path.to_string_lossy().to_string()),
                duration: Some(duration_sec),
            };
            let _ = app.emit("runtime://chat-message", event);
        }

        // 文件写入放入独立阻塞线程，不占用 tokio worker，不阻塞 UDP reader
        // 避免文件 I/O 期间 UDP 包积压、Tauri snapshot 事件堆积导致前端误判仍在接收
        let callsign = session.callsign.clone();
        let ssid = session.ssid;
        let audio_data_save = session.audio_data.clone();
        if let Some(file_path_save) = file_path {
            tokio::task::spawn_blocking(move || {
                if let Err(e) = save_voice_to_wav(&file_path_save, &audio_data_save) {
                    eprintln!(
                        "[Runtime] Failed to save voice {}-{} to {}: {}",
                        callsign,
                        ssid,
                        file_path_save.display(),
                        e
                    );
                }
            });
        }
        // 不 await：文件写在后台异步完成，调用方立即返回
    }

    async fn emit_outgoing_voice_message_with_data(
        &self,
        audio_data: Vec<i16>,
        duration_ms: u128,
        protocol: &str,
    ) {
        let (record_enabled, callsign, ssid, voice_save_path) = {
            let guard = self.inner.read().await;
            let config = &guard.config;
            (
                config.is_recording_enabled(protocol),
                config.callsign.clone(),
                config.ssid,
                config.voice_save_path.clone(),
            )
        };

        if audio_data.is_empty() || duration_ms < 100 {
            return;
        }

        let file_path = if record_enabled {
            match voice_file_path(
                protocol,
                "TX",
                &callsign,
                ssid,
                duration_ms,
                &voice_save_path,
            ) {
                Ok(path) => Some(path),
                Err(e) => {
                    eprintln!("[Runtime] Failed to prepare outgoing voice path: {}", e);
                    None
                }
            }
        } else {
            None
        };

        // 先 emit chat 消息（即使录音关闭也生成一条通话记录）
        if let Some(app) = self.app.read().await.clone() {
            let id = {
                let mut guard = self.inner.write().await;
                guard.tick += 1;
                guard.tick
            };
            let time = chrono_local_now();
            let duration_sec = duration_ms as f64 / 1000.0;
            let event = ChatMessageEvent {
                id: format!("chat-{id}"),
                side: "self".into(),
                text: String::new(),
                meta: format!(
                    "{}-{}-{}-{}",
                    protocol,
                    callsign,
                    ssid,
                    format!("{:.1}s", duration_sec)
                ),
                time,
                type_: Some("voice".into()),
                waveform: if record_enabled {
                    Some(build_waveform_preview(&audio_data, 40))
                } else {
                    None
                },
                file_path: file_path
                    .as_ref()
                    .map(|path| path.to_string_lossy().to_string()),
                duration: Some(duration_sec),
            };
            let _ = app.emit("runtime://chat-message", event);
        }

        // 文件写入同样放入阻塞线程，不阻塞 set_transmit 及 runAction，防止 busy 卡死
        if let Some(file_path_save) = file_path {
            tokio::task::spawn_blocking(move || {
                if let Err(e) = save_voice_to_wav(&file_path_save, &audio_data) {
                    eprintln!(
                        "[Runtime] Failed to save outgoing voice {}-{} to {}: {}",
                        callsign,
                        ssid,
                        file_path_save.display(),
                        e
                    );
                }
            });
        }
    }
}

impl RuntimeData {
    fn seed() -> Self {
        Self {
            config: RuntimeConfig::default(),
            tx_protocol: "nrl".into(),
            nrl_connected: false,
            nrl_connect_started_at: None,
            snapshot: SessionSnapshot {
                room_name: "NRL East Hub".into(),
                callsign: "B1NRL".into(),
                ssid: 110,
                active_speaker: String::new(),
                active_speaker_ssid: 0,
                connection: "disconnected".into(),
                nrl_connected: false,
                nrl_last_rx_ms: 0,
                packet_loss: 0.0,
                latency_ms: 0,
                jitter_ms: 0,
                uplink_kbps: 0.0,
                downlink_kbps: 0.0,
                rx_level: 0.0,
                tx_level: 0.0,
                rx_spectrum: vec![0.0; SPECTRUM_BANDS],
                tx_spectrum: vec![0.0; SPECTRUM_BANDS],
                is_transmitting: false,
                bridge_mode: 0,
                bridge_tx_nrl: false,
                bridge_tx_fmo: false,
                tx_protocol: "nrl".into(),
                is_monitoring: true,
                queued_frames: 0,
                last_text_message: "等待连接服务器".into(),
                devices: DeviceSettings {
                    input_device: "Default Microphone".into(),
                    output_device: "Default Speaker".into(),
                    sample_rate: 8_000,
                    input_device_rate: 8_000,
                    output_device_rate: 8_000,
                    input_resampling: false,
                    output_resampling: false,
                    jitter_buffer_ms: 120,
                    agc_enabled: false,
                    noise_suppression: false,
                    aec_enabled: false,
                },
            },
            presence: vec![],
            timeline: vec![],
            at_state: AtState {
                volume: 100,
                duck_mic: false,
                duck_music: false,
                duck_scale: 50,
                last_command: "AT+VOLUME=100".into(),
            },
            voice_session_nrl: None,
            voice_session_wall: None,
            voice_session_fmo: None,
            voice_session_dmr: None,
            outgoing_voice_data: vec![],
            outgoing_voice_start: None,
            last_heartbeat_at: None,
            heartbeat_timeout_reported: false,
            last_heartbeat_sent_at: None,
            latency_ewma_ms: None,
            last_voice_arrival_at: None,
            jitter_ewma_ms: None,
            tick: 0,
        }
    }

    fn push_event(&mut self, title: &str, detail: &str, tone: &str) -> TimelineEvent {
        self.tick += 1;
        let event = TimelineEvent {
            id: format!("event-{}", self.tick),
            time: chrono_local_now(),
            title: title.into(),
            detail: detail.into(),
            tone: tone.into(),
        };
        self.timeline.insert(0, event.clone());
        self.timeline.truncate(10);
        event
    }

    fn push_presence(&mut self, callsign: &str, ssid: u8, role: &str, state: &str) {
        let id = format!("{}-{}", callsign.to_lowercase(), ssid);
        if let Some(item) = self.presence.iter_mut().find(|item| item.id == id) {
            item.state = state.into();
            item.signal = -48;
            item.last_seen = "now".into();
            return;
        }

        self.presence.insert(
            0,
            PresenceItem {
                id,
                callsign: callsign.into(),
                ssid,
                role: role.into(),
                state: state.into(),
                signal: -48,
                last_seen: "now".into(),
            },
        );
        self.presence.truncate(24);
    }
}

fn packet_kbps(payload_bytes: usize) -> f32 {
    ((payload_bytes * 8) as f32) / 1000.0
}

pub(crate) fn analyze_pcm_frame(samples: &[i16]) -> FrameAnalysis {
    if samples.is_empty() {
        return FrameAnalysis {
            level: 0.0,
            spectrum: [0.0; SPECTRUM_BANDS],
        };
    }

    let mut peak = 0.0_f32;
    let mut rms_acc = 0.0_f32;
    let mut input = vec![Complex32::new(0.0, 0.0); SPECTRUM_FFT_SIZE];
    let sample_count = samples.len().min(SPECTRUM_FFT_SIZE);

    for (i, &sample) in samples.iter().take(sample_count).enumerate() {
        let normalized = sample as f32 / i16::MAX as f32;
        peak = peak.max(normalized.abs());
        rms_acc += normalized * normalized;
        let window = 0.5
            - 0.5
                * ((2.0 * std::f32::consts::PI * i as f32)
                    / (sample_count.saturating_sub(1).max(1) as f32))
                    .cos();
        input[i] = Complex32::new(normalized * window, 0.0);
    }

    spectrum_fft().process(&mut input);

    let bin_hz = SPECTRUM_SAMPLE_RATE / SPECTRUM_FFT_SIZE as f32;
    let max_bin = SPECTRUM_FFT_SIZE / 2;
    let mut magnitudes = vec![0.0_f32; max_bin + 1];
    let mut global_max = 0.0_f32;
    for bin in 1..=max_bin {
        let mag = input[bin].norm();
        magnitudes[bin] = mag;
        global_max = global_max.max(mag);
    }

    let mut spectrum = [0.0_f32; SPECTRUM_BANDS];
    if global_max > 0.0 {
        let log_min = SPECTRUM_MIN_FREQ.ln();
        let log_max = SPECTRUM_MAX_FREQ.ln();
        for band_index in 0..SPECTRUM_BANDS {
            let start_ratio = band_index as f32 / SPECTRUM_BANDS as f32;
            let end_ratio = (band_index + 1) as f32 / SPECTRUM_BANDS as f32;
            let start_freq = (log_min + (log_max - log_min) * start_ratio).exp();
            let end_freq = (log_min + (log_max - log_min) * end_ratio).exp();
            let start_bin = ((start_freq / bin_hz).floor() as usize).clamp(1, max_bin);
            let end_bin = ((end_freq / bin_hz).ceil() as usize).clamp(start_bin + 1, max_bin + 1);

            let mut band_energy = 0.0_f32;
            let mut count = 0usize;
            for mag in magnitudes.iter().take(end_bin).skip(start_bin) {
                band_energy += *mag * *mag;
                count += 1;
            }
            if count > 0 {
                let rms = (band_energy / count as f32).sqrt();
                spectrum[band_index] = (rms / global_max).powf(0.72).min(1.0);
            }
        }
    }

    let rms = (rms_acc / sample_count.max(1) as f32).sqrt();
    FrameAnalysis {
        level: (rms * 1.8).powf(0.85).min(1.0),
        spectrum,
    }
}
