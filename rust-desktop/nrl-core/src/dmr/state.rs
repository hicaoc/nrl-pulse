use crate::dmr::config::{load_config, save_config, DmrConfig, DmrTalkgroup};
use crate::dmr::frame::{terminator, voice_burst, voice_lc_header, DmrDFrame, DmrFrameParams};
use crate::dmr::protocol::{
    essid as compute_essid, parse as parse_homebrew, rpt_close, rpt_options, rpt_ping, rptc, rptk,
    rptl, HomebrewConfig, HomebrewPacket,
};
use crate::dmr::radioid::{RadioIdRecord, RadioIdStore};
use crate::dmr::vocoder::{DmrVocoder, ENCODER_DELAY_FRAMES, PCM_SAMPLE_COUNT};
use rand::Rng;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use crate::events::CoreHandle as AppHandle;
use tokio::net::UdpSocket;
use tokio::sync::{mpsc, RwLock};

const SILENCE_AMBE: [u8; 9] = [0xb9, 0xe8, 0x81, 0x52, 0x61, 0x73, 0x00, 0x2a, 0x6b];
const PING_INTERVAL: Duration = Duration::from_secs(5);
const RECONNECT_DELAY: Duration = Duration::from_secs(10);
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
const RX_INACTIVITY_TIMEOUT: Duration = Duration::from_secs(2);
const MAX_LOGS: usize = 100;
const MAX_RECENT_CALLS: usize = 50;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DmrActiveCall {
    pub slot: u8,
    pub talkgroup_id: u32,
    pub talkgroup_name: String,
    pub source_id: u32,
    pub speaker: String,
    #[serde(default)]
    pub name: String,
    pub location: String,
}

fn default_dmr_codec() -> String {
    "AMBE+".into()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DmrCallRecord {
    pub id: String,
    pub time: String,
    pub slot: u8,
    pub talkgroup_id: u32,
    pub talkgroup_name: String,
    pub source_id: u32,
    pub speaker: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub location: String,
    #[serde(default = "default_dmr_codec")]
    pub codec: String,
    pub direction: String,
    pub duration_ms: u64,
    #[serde(default)]
    pub jitter_ms: u32,
    #[serde(default)]
    pub packet_loss: f32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DmrLogEntry {
    pub time: String,
    pub level: String,
    pub message: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DmrStateSnapshot {
    pub config: DmrConfig,
    pub computed_essid: u32,
    pub connection: String,
    pub last_error: Option<String>,
    pub rx_frames: u64,
    pub tx_frames: u64,
    pub is_transmitting: bool,
    pub active_slot1: Option<DmrActiveCall>,
    pub active_slot2: Option<DmrActiveCall>,
    pub recent_calls: Vec<DmrCallRecord>,
    pub logs: Vec<DmrLogEntry>,
    pub radio_id_count: usize,
    pub radio_id_updated_at_ms: Option<u64>,
    #[serde(default)]
    pub latency_ms: u32,
    #[serde(default)]
    pub jitter_ms: u32,
    #[serde(default)]
    pub packet_loss: f32,
}

pub type OnDmrRxPcm =
    Box<dyn Fn(u8, u32, u32, String, Vec<i16>, bool) + Send + Sync + 'static>;

struct SlotRxState {
    vocoder: Option<DmrVocoder>,
    stream_id: Option<u32>,
    source_id: u32,
    talkgroup_id: u32,
    speaker: String,
    name: String,
    location: String,
    started_at: Option<Instant>,
    last_seen_at: Option<Instant>,
    active_call: Option<DmrActiveCall>,
    last_seq: Option<u8>,
    last_voice_at: Option<Instant>,
    expected_pkts: u64,
    received_pkts: u64,
    lost_pkts: u64,
    jitter_ewma_ms: f32,
}

impl SlotRxState {
    fn new() -> Self {
        Self {
            vocoder: None,
            stream_id: None,
            source_id: 0,
            talkgroup_id: 0,
            speaker: String::new(),
            name: String::new(),
            location: String::new(),
            started_at: None,
            last_seen_at: None,
            active_call: None,
            last_seq: None,
            last_voice_at: None,
            expected_pkts: 0,
            received_pkts: 0,
            lost_pkts: 0,
            jitter_ewma_ms: 0.0,
        }
    }

    fn note_voice_packet(&mut self, seq: u8, now: Instant) {
        self.received_pkts += 1;
        let delta = if let Some(prev) = self.last_seq {
            seq.wrapping_sub(prev) as u64
        } else {
            1
        };
        if self.last_seq.is_none() {
            self.expected_pkts = 1;
        } else if delta == 0 {
            return;
        } else if delta <= 64 {
            self.lost_pkts += delta - 1;
            self.expected_pkts += delta;
        } else {
            self.expected_pkts += 1;
        }
        self.last_seq = Some(seq);
        if let Some(prev_at) = self.last_voice_at {
            let dt_ms = now.saturating_duration_since(prev_at).as_secs_f32() * 1000.0;
            if delta > 0 && delta <= 10 && dt_ms < 1000.0 {
                let expected_ms = 60.0 * (delta as f32);
                let dev = (dt_ms - expected_ms).abs();
                self.jitter_ewma_ms = if self.received_pkts <= 2 {
                    dev
                } else {
                    self.jitter_ewma_ms + (dev - self.jitter_ewma_ms) / 8.0
                };
            }
        }
        self.last_voice_at = Some(now);
    }

    fn call_metrics(&self) -> (u32, f32) {
        let jitter_ms = self.jitter_ewma_ms.round().max(0.0) as u32;
        let loss_pct = if self.expected_pkts > 0 {
            (self.lost_pkts as f32 * 100.0 / self.expected_pkts as f32).clamp(0.0, 100.0)
        } else {
            0.0
        };
        (jitter_ms, loss_pct)
    }
}

struct TxState {
    vocoder: DmrVocoder,
    params: DmrFrameParams,
    pcm_buf: Vec<i16>,
    ambe_buf: Vec<u8>,
    sequence: u8,
    burst: u8,
    started_at: Instant,
}

struct DmrInner {
    connection: String,
    last_error: Option<String>,
    generation: u64,
    want_connected: bool,
    tx_sender: Option<mpsc::UnboundedSender<Vec<u8>>>,
    slot1_rx: SlotRxState,
    slot2_rx: SlotRxState,
    tx: Option<TxState>,
    recent_calls: VecDeque<DmrCallRecord>,
    logs: VecDeque<DmrLogEntry>,
    tick: u64,
    last_ping_sent_at: Option<Instant>,
    latency_ewma_ms: Option<f32>,
    latency_ms: u32,
    jitter_ms: u32,
    packet_loss: f32,
    last_live_snap_at: Option<Instant>,
}

impl DmrInner {
    fn new() -> Self {
        Self {
            connection: "disconnected".into(),
            last_error: None,
            generation: 0,
            want_connected: false,
            tx_sender: None,
            slot1_rx: SlotRxState::new(),
            slot2_rx: SlotRxState::new(),
            tx: None,
            recent_calls: VecDeque::new(),
            logs: VecDeque::new(),
            tick: 0,
            last_ping_sent_at: None,
            latency_ewma_ms: None,
            latency_ms: 0,
            jitter_ms: 0,
            packet_loss: 0.0,
            last_live_snap_at: None,
        }
    }

    fn push_log(&mut self, level: &str, message: impl Into<String>) {
        let entry = DmrLogEntry {
            time: chrono::Local::now().format("%H:%M:%S").to_string(),
            level: level.into(),
            message: message.into(),
        };
        self.logs.push_front(entry);
        while self.logs.len() > MAX_LOGS {
            self.logs.pop_back();
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn push_call(
        &mut self,
        slot: u8,
        talkgroup_id: u32,
        talkgroup_name: String,
        source_id: u32,
        speaker: String,
        name: String,
        location: String,
        direction: &str,
        duration_ms: u64,
        jitter_ms: u32,
        packet_loss: f32,
    ) {
        self.tick += 1;
        let rec = DmrCallRecord {
            id: format!("dmr-call-{}", self.tick),
            time: chrono::Local::now().format("%H:%M:%S").to_string(),
            slot,
            talkgroup_id,
            talkgroup_name,
            source_id,
            speaker,
            name,
            location,
            codec: default_dmr_codec(),
            direction: direction.into(),
            duration_ms,
            jitter_ms,
            packet_loss,
        };
        self.recent_calls.push_front(rec);
        while self.recent_calls.len() > MAX_RECENT_CALLS {
            self.recent_calls.pop_back();
        }
    }

    fn reset_rx_slot(&mut self, slot: u8, cfg: &DmrConfig) -> bool {
        let (finished, had_stream) = {
            let st = if slot == 1 {
                &mut self.slot1_rx
            } else {
                &mut self.slot2_rx
            };
            let had = st.stream_id.is_some();
            let fin = if had {
                let dur = st
                    .started_at
                    .map(|t| t.elapsed().as_millis() as u64)
                    .unwrap_or(0);
                let (jitter_ms, packet_loss) = st.call_metrics();
                Some((
                    st.talkgroup_id,
                    st.source_id,
                    st.speaker.clone(),
                    st.name.clone(),
                    st.location.clone(),
                    dur,
                    jitter_ms,
                    packet_loss,
                ))
            } else {
                None
            };
            st.vocoder = None;
            st.stream_id = None;
            st.source_id = 0;
            st.talkgroup_id = 0;
            st.speaker.clear();
            st.name.clear();
            st.location.clear();
            st.started_at = None;
            st.last_seen_at = None;
            st.active_call = None;
            st.last_seq = None;
            st.last_voice_at = None;
            st.expected_pkts = 0;
            st.received_pkts = 0;
            st.lost_pkts = 0;
            st.jitter_ewma_ms = 0.0;
            (fin, had)
        };
        if let Some((tg_id, src_id, speaker, name, location, dur, jitter_ms, packet_loss)) = finished {
            if dur >= 150 {
                self.push_call(
                    slot,
                    tg_id,
                    cfg.talkgroup_name(tg_id),
                    src_id,
                    speaker,
                    name,
                    location,
                    "rx",
                    dur,
                    jitter_ms,
                    packet_loss,
                );
            }
        }
        had_stream
    }

    fn reset_all_rx(&mut self, cfg: &DmrConfig) -> bool {
        let r1 = self.reset_rx_slot(1, cfg);
        let r2 = self.reset_rx_slot(2, cfg);
        r1 || r2
    }
}

pub struct DmrState {
    data_dir: PathBuf,
    app: RwLock<Option<AppHandle>>,
    config: Mutex<DmrConfig>,
    inner: Mutex<DmrInner>,
    pub radioid: Arc<RadioIdStore>,
    pub rx_frames: AtomicU64,
    pub tx_frames: AtomicU64,
    pub on_rx_pcm: Mutex<Option<OnDmrRxPcm>>,
}

impl DmrState {
    pub fn new(data_dir: PathBuf) -> Arc<Self> {
        let cfg = load_config(&data_dir);
        let radioid = Arc::new(RadioIdStore::new(&data_dir));
        Arc::new(Self {
            data_dir,
            app: RwLock::new(None),
            config: Mutex::new(cfg),
            inner: Mutex::new(DmrInner::new()),
            radioid,
            rx_frames: AtomicU64::new(0),
            tx_frames: AtomicU64::new(0),
            on_rx_pcm: Mutex::new(None),
        })
    }

    pub async fn set_app(&self, app: AppHandle) {
        let mut guard = self.app.write().await;
        *guard = Some(app);
    }

    pub async fn emit_snapshot(&self) {
        let snap = self.snapshot();
        if let Some(app) = self.app.read().await.clone() {
            let _ = app.emit("dmr://snapshot", snap);
        }
    }

    pub fn snapshot(&self) -> DmrStateSnapshot {
        let cfg = self.config.lock().unwrap().clone();
        let computed_essid = compute_essid(cfg.dmr_id, cfg.essid).unwrap_or(cfg.dmr_id);
        let (radio_id_count, radio_id_updated_at_ms) = self.radioid.stats();
        let inner = self.inner.lock().unwrap();
        DmrStateSnapshot {
            config: cfg,
            computed_essid,
            connection: inner.connection.clone(),
            last_error: inner.last_error.clone(),
            rx_frames: self.rx_frames.load(Ordering::Relaxed),
            tx_frames: self.tx_frames.load(Ordering::Relaxed),
            is_transmitting: inner.tx.is_some(),
            active_slot1: inner.slot1_rx.active_call.clone(),
            active_slot2: inner.slot2_rx.active_call.clone(),
            recent_calls: inner.recent_calls.iter().cloned().collect(),
            logs: inner.logs.iter().cloned().collect(),
            radio_id_count,
            radio_id_updated_at_ms,
            latency_ms: inner.latency_ms,
            jitter_ms: inner.jitter_ms,
            packet_loss: inner.packet_loss,
        }
    }

    pub fn lookup_id(&self, dmr_id: u32) -> Option<RadioIdRecord> {
        self.radioid.lookup(dmr_id)
    }

    pub fn lookup_callsign(&self, callsign: &str) -> Option<RadioIdRecord> {
        self.radioid.lookup_callsign(callsign)
    }

    pub fn speaker_identity(&self, dmr_id: u32) -> (String, String, String) {
        if let Some(rec) = self.radioid.lookup(dmr_id) {
            let cs = if rec.callsign.trim().is_empty() {
                format!("DMR {dmr_id}")
            } else {
                rec.callsign
            };
            (cs, rec.name, rec.location)
        } else {
            (format!("DMR {dmr_id}"), String::new(), String::new())
        }
    }

    pub fn speaker_label(&self, dmr_id: u32) -> (String, String) {
        let (cs, _, loc) = self.speaker_identity(dmr_id);
        (cs, loc)
    }

    pub async fn save_config(self: &Arc<Self>, next: DmrConfig) -> Result<DmrStateSnapshot, String> {
        let saved = save_config(&self.data_dir, &next)?;
        let (need_reconnect, prev_connected) = {
            let mut cfg_guard = self.config.lock().unwrap();
            let req = cfg_guard.requires_reconnect(&saved);
            *cfg_guard = saved.clone();
            let inner = self.inner.lock().unwrap();
            (req, inner.want_connected)
        };
        if !saved.dual_slot_monitor {
            let other = if saved.slot == 1 { 2 } else { 1 };
            self.inner.lock().unwrap().reset_rx_slot(other, &saved);
        }
        if prev_connected && need_reconnect {
            self.connect().await?;
        } else {
            self.emit_snapshot().await;
        }
        Ok(self.snapshot())
    }

    pub async fn select_slot(&self, slot: u8) -> DmrStateSnapshot {
        let s = if slot == 1 { 1 } else { 2 };
        let cfg = {
            let mut cfg_guard = self.config.lock().unwrap();
            cfg_guard.slot = s;
            let _ = save_config(&self.data_dir, &cfg_guard);
            cfg_guard.clone()
        };
        if !cfg.dual_slot_monitor {
            let other = if s == 1 { 2 } else { 1 };
            self.inner.lock().unwrap().reset_rx_slot(other, &cfg);
        }
        self.emit_snapshot().await;
        self.snapshot()
    }

    pub async fn delete_recent_call(&self, call_id: &str) -> DmrStateSnapshot {
        {
            let mut inner = self.inner.lock().unwrap();
            inner.recent_calls.retain(|c| c.id != call_id);
        }
        self.emit_snapshot().await;
        self.snapshot()
    }

    pub async fn clear_recent_calls(&self) -> DmrStateSnapshot {
        {
            let mut inner = self.inner.lock().unwrap();
            inner.recent_calls.clear();
        }
        self.emit_snapshot().await;
        self.snapshot()
    }

    pub async fn set_talkgroup(
        &self,
        slot: u8,
        tg_id: u32,
        name: String,
        save_to_favorites: bool,
    ) -> Result<DmrStateSnapshot, String> {
        if !(1..=0x00ff_ffff).contains(&tg_id) {
            return Err("TG ID 范围应为 1–16777215".into());
        }
        let s = if slot == 1 { 1 } else { 2 };
        {
            let mut cfg_guard = self.config.lock().unwrap();
            let trimmed = name.trim().to_string();
            let resolved_name = if !trimmed.is_empty() {
                trimmed.clone()
            } else {
                cfg_guard
                    .favorite_talkgroups
                    .iter()
                    .find(|t| t.id == tg_id)
                    .map(|t| t.name.clone())
                    .unwrap_or_default()
            };
            if s == 1 {
                cfg_guard.slot1_talkgroup = tg_id;
                cfg_guard.slot1_name = resolved_name.clone();
            } else {
                cfg_guard.slot2_talkgroup = tg_id;
                cfg_guard.slot2_name = resolved_name.clone();
            }
            if save_to_favorites {
                if let Some(existing) = cfg_guard
                    .favorite_talkgroups
                    .iter_mut()
                    .find(|t| t.id == tg_id)
                {
                    if !trimmed.is_empty() {
                        existing.name = trimmed;
                    }
                } else {
                    cfg_guard.favorite_talkgroups.push(DmrTalkgroup {
                        id: tg_id,
                        name: resolved_name,
                    });
                }
            }
            save_config(&self.data_dir, &cfg_guard)?;
        }
        self.emit_snapshot().await;
        Ok(self.snapshot())
    }

    pub async fn set_favorites(&self, favorites: Vec<DmrTalkgroup>) -> Result<DmrStateSnapshot, String> {
        {
            let mut cfg_guard = self.config.lock().unwrap();
            cfg_guard.favorite_talkgroups = favorites;
            cfg_guard.normalize();
            let s1 = cfg_guard.slot1_talkgroup;
            let s2 = cfg_guard.slot2_talkgroup;
            cfg_guard.slot1_name = cfg_guard
                .favorite_talkgroups
                .iter()
                .find(|t| t.id == s1)
                .map(|t| t.name.clone())
                .unwrap_or_default();
            cfg_guard.slot2_name = cfg_guard
                .favorite_talkgroups
                .iter()
                .find(|t| t.id == s2)
                .map(|t| t.name.clone())
                .unwrap_or_default();
            save_config(&self.data_dir, &cfg_guard)?;
        }
        self.emit_snapshot().await;
        Ok(self.snapshot())
    }

    pub async fn set_dual_slot_monitor(&self, enabled: bool) -> DmrStateSnapshot {
        let cfg = {
            let mut cfg_guard = self.config.lock().unwrap();
            cfg_guard.dual_slot_monitor = enabled;
            let _ = save_config(&self.data_dir, &cfg_guard);
            cfg_guard.clone()
        };
        if !enabled {
            let other = if cfg.slot == 1 { 2 } else { 1 };
            self.inner.lock().unwrap().reset_rx_slot(other, &cfg);
        }
        self.emit_snapshot().await;
        self.snapshot()
    }

    pub async fn set_rx_play(&self, enabled: bool) -> DmrStateSnapshot {
        {
            let mut cfg_guard = self.config.lock().unwrap();
            cfg_guard.rx_play = enabled;
            let _ = save_config(&self.data_dir, &cfg_guard);
        }
        self.emit_snapshot().await;
        self.snapshot()
    }

    pub async fn update_radio_id(&self) -> Result<DmrStateSnapshot, String> {
        let url = self.config.lock().unwrap().radio_id_source_url.clone();
        let (count, _) = self.radioid.download_and_save(&url).await?;
        self.inner
            .lock()
            .unwrap()
            .push_log("info", format!("RadioID 数据库更新完成：{count} 条记录"));
        self.emit_snapshot().await;
        Ok(self.snapshot())
    }

    pub async fn connect(self: &Arc<Self>) -> Result<DmrStateSnapshot, String> {
        let cfg = self.config.lock().unwrap().clone();
        if cfg.server.trim().is_empty() {
            return Err("请先配置 DMR 服务器地址".into());
        }
        if !(1..=0x00ff_ffff).contains(&cfg.dmr_id) {
            return Err("请先在 DMR 设置中填写有效的 DMR ID（1–16777215）".into());
        }
        let essid = compute_essid(cfg.dmr_id, cfg.essid)?;

        // Invalidate previous session cleanly (send RPTCL if previously connected).
        let (gen, prev_tx, prev_essid) = {
            let mut inner = self.inner.lock().unwrap();
            let prev = if inner.connection == "connected" {
                inner.tx_sender.take()
            } else {
                inner.tx_sender = None;
                None
            };
            inner.tx = None;
            inner.reset_all_rx(&cfg);
            inner.generation = inner.generation.wrapping_add(1);
            inner.want_connected = true;
            inner.connection = "connecting".into();
            inner.last_error = None;
            inner.push_log(
                "info",
                format!("正在连接 {}:{}（ESSID {essid}）", cfg.server, cfg.port),
            );
            (inner.generation, prev, essid)
        };
        if let Some(tx) = prev_tx {
            let _ = tx.send(rpt_close(prev_essid));
        }

        self.emit_snapshot().await;

        let state = Arc::clone(self);
        tokio::spawn(async move {
            state.run_connection_loop(gen).await;
        });

        Ok(self.snapshot())
    }

    pub async fn disconnect(&self) -> DmrStateSnapshot {
        let cfg = self.config.lock().unwrap().clone();
        let essid = compute_essid(cfg.dmr_id, cfg.essid).unwrap_or(cfg.dmr_id);
        let prev_tx = {
            let mut inner = self.inner.lock().unwrap();
            inner.want_connected = false;
            inner.generation = inner.generation.wrapping_add(1);
            let tx = if inner.connection == "connected" {
                inner.tx_sender.take()
            } else {
                inner.tx_sender = None;
                None
            };
            inner.tx = None;
            inner.reset_all_rx(&cfg);
            inner.last_ping_sent_at = None;
            inner.latency_ewma_ms = None;
            inner.latency_ms = 0;
            inner.jitter_ms = 0;
            inner.packet_loss = 0.0;
            inner.connection = "disconnected".into();
            inner.last_error = None;
            inner.push_log("info", "已断开 DMR 服务器连接");
            tx
        };
        if let Some(tx) = prev_tx {
            let _ = tx.send(rpt_close(essid));
        }
        self.emit_snapshot().await;
        self.snapshot()
    }

    fn is_current(&self, gen: u64) -> bool {
        let inner = self.inner.lock().unwrap();
        inner.want_connected && inner.generation == gen
    }

    async fn run_connection_loop(self: Arc<Self>, gen: u64) {
        while self.is_current(gen) {
            let cfg = self.config.lock().unwrap().clone();
            let essid = match compute_essid(cfg.dmr_id, cfg.essid) {
                Ok(e) => e,
                Err(err) => {
                    {
                        let mut inner = self.inner.lock().unwrap();
                        if inner.generation != gen {
                            return;
                        }
                        inner.connection = "error".into();
                        inner.last_error = Some(err.clone());
                        inner.push_log("error", err);
                    }
                    self.emit_snapshot().await;
                    return;
                }
            };

            let addr = format!("{}:{}", cfg.server, cfg.port);
            let socket = match UdpSocket::bind("0.0.0.0:0").await {
                Ok(s) => s,
                Err(err) => {
                    self.handle_disconnect_retry(gen, format!("创建 UDP Socket 失败: {err}"), false)
                        .await;
                    tokio::time::sleep(RECONNECT_DELAY).await;
                    continue;
                }
            };
            if let Err(err) = socket.connect(&addr).await {
                self.handle_disconnect_retry(gen, format!("连接 {addr} 失败: {err}"), false)
                    .await;
                tokio::time::sleep(RECONNECT_DELAY).await;
                continue;
            }
            let socket = Arc::new(socket);
            let (out_tx, mut out_rx) = mpsc::unbounded_channel::<Vec<u8>>();
            {
                let mut inner = self.inner.lock().unwrap();
                if inner.generation != gen || !inner.want_connected {
                    return;
                }
                inner.tx_sender = Some(out_tx.clone());
                inner.connection = "connecting".into();
            }
            self.emit_snapshot().await;

            // Writer task
            let w_sock = Arc::clone(&socket);
            let w_state = Arc::clone(&self);
            let writer = tokio::spawn(async move {
                while let Some(pkt) = out_rx.recv().await {
                    if !w_state.is_current(gen) {
                        break;
                    }
                    if let Err(err) = w_sock.send(&pkt).await {
                        eprintln!("[DMR] UDP send error: {err}");
                        break;
                    }
                }
            });

            // Initiate handshake: RPTL
            let _ = out_tx.send(rptl(essid));

            let handshake_deadline = tokio::time::Instant::now() + HANDSHAKE_TIMEOUT;
            let mut ping_interval = tokio::time::interval(PING_INTERVAL);
            ping_interval.tick().await;
            let mut rx_watchdog = tokio::time::interval(Duration::from_millis(400));
            let mut buf = vec![0u8; 2048];
            let mut handshaked = false;
            let mut retry_reason = String::new();
            let mut report_error = false;

            loop {
                if !self.is_current(gen) {
                    break;
                }
                tokio::select! {
                    recv_res = socket.recv(&mut buf) => {
                        match recv_res {
                            Ok(len) => {
                                let raw = &buf[..len];
                                let pkt = match parse_homebrew(raw) {
                                    Ok(p) => p,
                                    Err(err) => {
                                        if !handshaked {
                                            retry_reason = err;
                                            break;
                                        }
                                        continue;
                                    }
                                };
                                match pkt {
                                    HomebrewPacket::Ack(salt) => {
                                        let cur = self.inner.lock().unwrap().connection.clone();
                                        if cur == "connecting" {
                                            if salt.len() != 4 {
                                                retry_reason = "RPTACK salt 长度无效".into();
                                                report_error = true;
                                                break;
                                            }
                                            match rptk(essid, &salt, &cfg.password) {
                                                Ok(k) => {
                                                    {
                                                        let mut inner = self.inner.lock().unwrap();
                                                        inner.connection = "authenticating".into();
                                                    }
                                                    let _ = out_tx.send(k);
                                                    self.emit_snapshot().await;
                                                }
                                                Err(e) => {
                                                    retry_reason = e;
                                                    report_error = true;
                                                    break;
                                                }
                                            }
                                        } else if cur == "authenticating" {
                                            let hb = HomebrewConfig::new(
                                                essid,
                                                cfg.callsign.clone(),
                                                cfg.color_code,
                                            );
                                            {
                                                let mut inner = self.inner.lock().unwrap();
                                                inner.connection = "configuring".into();
                                            }
                                            let _ = out_tx.send(rptc(&hb));
                                            self.emit_snapshot().await;
                                        } else if cur == "configuring" {
                                            handshaked = true;
                                            {
                                                let mut inner = self.inner.lock().unwrap();
                                                inner.connection = "connected".into();
                                                inner.last_error = None;
                                                inner.push_log(
                                                    "info",
                                                    format!("DMR 已连接 {}:{}（ESSID {essid}）", cfg.server, cfg.port),
                                                );
                                            }
                                            if !cfg.bm_options.trim().is_empty() {
                                                if let Ok(opt) = rpt_options(essid, cfg.bm_options.trim()) {
                                                    let _ = out_tx.send(opt);
                                                }
                                            }
                                            self.emit_snapshot().await;
                                        }
                                    }
                                    HomebrewPacket::Pong => {
                                        let mut updated = false;
                                        {
                                            let mut inner = self.inner.lock().unwrap();
                                            if let Some(sent_at) = inner.last_ping_sent_at.take() {
                                                let rtt_ms = sent_at.elapsed().as_secs_f32() * 1000.0;
                                                let next = match inner.latency_ewma_ms {
                                                    Some(prev) => prev + (rtt_ms - prev) * 0.25,
                                                    None => rtt_ms,
                                                };
                                                inner.latency_ewma_ms = Some(next);
                                                inner.latency_ms = next.round().max(0.0) as u32;
                                                updated = true;
                                            }
                                        }
                                        if updated {
                                            self.emit_snapshot().await;
                                        }
                                    }
                                    HomebrewPacket::Nak => {
                                        let cur = self.inner.lock().unwrap().connection.clone();
                                        retry_reason = if cur == "configuring" {
                                            "服务器拒绝配置参数（RPTC），请检查呼号、DMR ID 或频率配置".into()
                                        } else {
                                            "服务器拒绝连接，请检查 DMR ID、ESSID 或热点密码".into()
                                        };
                                        report_error = true;
                                        break;
                                    }
                                    HomebrewPacket::MasterClosed => {
                                        retry_reason = "DMR 服务器关闭了连接".into();
                                        break;
                                    }
                                    HomebrewPacket::Dmrd(data) => {
                                        if handshaked {
                                            self.handle_incoming_dmrd(&data).await;
                                        }
                                    }
                                }
                            }
                            Err(err) => {
                                retry_reason = format!("UDP 接收错误: {err}");
                                break;
                            }
                        }
                    }
                    _ = ping_interval.tick() => {
                        if handshaked {
                            self.inner.lock().unwrap().last_ping_sent_at = Some(Instant::now());
                            let _ = out_tx.send(rpt_ping(essid));
                        } else if tokio::time::Instant::now() >= handshake_deadline {
                            retry_reason = "连接 DMR 服务器超时，请检查服务器地址或网络".into();
                            report_error = true;
                            break;
                        }
                    }
                    _ = rx_watchdog.tick() => {
                        if !handshaked && tokio::time::Instant::now() >= handshake_deadline {
                            retry_reason = "连接 DMR 服务器超时，请检查服务器地址或网络".into();
                            report_error = true;
                            break;
                        }
                        if handshaked {
                            let live_cfg = self.config.lock().unwrap().clone();
                            let changed = {
                                let mut inner = self.inner.lock().unwrap();
                                let mut dirty = false;
                                if inner.slot1_rx.last_seen_at.map(|t| t.elapsed() >= RX_INACTIVITY_TIMEOUT).unwrap_or(false) {
                                    dirty |= inner.reset_rx_slot(1, &live_cfg);
                                }
                                if inner.slot2_rx.last_seen_at.map(|t| t.elapsed() >= RX_INACTIVITY_TIMEOUT).unwrap_or(false) {
                                    dirty |= inner.reset_rx_slot(2, &live_cfg);
                                }
                                dirty
                            };
                            if changed {
                                self.emit_snapshot().await;
                            }
                        }
                    }
                }
            }

            writer.abort();
            if !self.is_current(gen) {
                return;
            }
            self.handle_disconnect_retry(gen, retry_reason, report_error)
                .await;
            tokio::time::sleep(RECONNECT_DELAY).await;
        }
    }

    async fn handle_disconnect_retry(&self, gen: u64, reason: String, report_error: bool) {
        let cfg = self.config.lock().unwrap().clone();
        {
            let mut inner = self.inner.lock().unwrap();
            if inner.generation != gen || !inner.want_connected {
                return;
            }
            inner.tx_sender = None;
            inner.tx = None;
            inner.reset_all_rx(&cfg);
            inner.last_ping_sent_at = None;
            inner.latency_ewma_ms = None;
            inner.latency_ms = 0;
            inner.jitter_ms = 0;
            inner.packet_loss = 0.0;
            inner.connection = if report_error {
                "error".into()
            } else {
                "reconnecting".into()
            };
            inner.last_error = Some(reason.clone());
            inner.push_log(
                if report_error { "error" } else { "warn" },
                format!("{reason}（10 秒后重连）"),
            );
        }
        self.emit_snapshot().await;
    }

    async fn handle_incoming_dmrd(&self, packet: &[u8]) {
        let frame = match DmrDFrame::parse(packet) {
            Ok(f) => f,
            Err(_) => return,
        };
        let cfg = self.config.lock().unwrap().clone();
        let allowed_slot = if cfg.dual_slot_monitor {
            matches!(frame.slot, 1 | 2)
        } else {
            frame.slot == cfg.slot
        };
        if !allowed_slot {
            return;
        }
        let target_ok = if frame.is_group_call {
            frame.destination_id > 0
        } else {
            frame.destination_id == cfg.dmr_id
        };
        if !target_ok {
            return;
        }

        let (speaker, name, location) = self.speaker_identity(frame.source_id);
        let mut emit_snap = false;
        let mut decoded_pcm: Vec<i16> = Vec::new();
        let play_audio = cfg.rx_play;

        {
            let mut inner = self.inner.lock().unwrap();
            if inner.tx.is_some() {
                return;
            }
            if frame.is_end_of_transmission {
                let matches_active = {
                    let st = if frame.slot == 1 {
                        &inner.slot1_rx
                    } else {
                        &inner.slot2_rx
                    };
                    st.stream_id == Some(frame.stream_id) && st.source_id == frame.source_id
                };
                if matches_active {
                    emit_snap = inner.reset_rx_slot(frame.slot, &cfg);
                }
            } else if frame.is_header || frame.is_voice {
                let need_new = {
                    let st = if frame.slot == 1 {
                        &inner.slot1_rx
                    } else {
                        &inner.slot2_rx
                    };
                    if let Some(active_id) = st.stream_id {
                        if active_id != frame.stream_id || st.source_id != frame.source_id {
                            return;
                        }
                        st.vocoder.is_none()
                    } else {
                        true
                    }
                };
                if need_new {
                    inner.reset_rx_slot(frame.slot, &cfg);
                    let vocoder = match DmrVocoder::new() {
                        Ok(v) => v,
                        Err(err) => {
                            inner.push_log("error", err);
                            return;
                        }
                    };
                    let st = if frame.slot == 1 {
                        &mut inner.slot1_rx
                    } else {
                        &mut inner.slot2_rx
                    };
                    st.vocoder = Some(vocoder);
                    st.stream_id = Some(frame.stream_id);
                    st.source_id = frame.source_id;
                    st.talkgroup_id = frame.destination_id;
                    st.speaker = speaker.clone();
                    st.name = name.clone();
                    st.location = location.clone();
                    st.started_at = Some(Instant::now());
                    st.last_seen_at = Some(Instant::now());
                    st.active_call = Some(DmrActiveCall {
                        slot: frame.slot,
                        talkgroup_id: frame.destination_id,
                        talkgroup_name: cfg.talkgroup_name(frame.destination_id),
                        source_id: frame.source_id,
                        speaker: speaker.clone(),
                        name,
                        location,
                    });
                    emit_snap = true;
                }

                let live_metrics = {
                    let st = if frame.slot == 1 {
                        &mut inner.slot1_rx
                    } else {
                        &mut inner.slot2_rx
                    };
                    let now = Instant::now();
                    st.last_seen_at = Some(now);
                    if frame.is_voice {
                        self.rx_frames.fetch_add(1, Ordering::Relaxed);
                        st.note_voice_packet(frame.sequence, now);
                        if let Some(vocoder) = st.vocoder.as_mut() {
                            for ambe in &frame.ambe_frames {
                                if let Ok(pcm) = vocoder.decode(ambe) {
                                    decoded_pcm.extend_from_slice(&pcm);
                                }
                            }
                        }
                        Some(st.call_metrics())
                    } else {
                        None
                    }
                };
                if let Some((j, l)) = live_metrics {
                    inner.jitter_ms = j;
                    inner.packet_loss = l;
                    let should_emit = inner
                        .last_live_snap_at
                        .map(|t| t.elapsed() >= Duration::from_millis(300))
                        .unwrap_or(true);
                    if should_emit {
                        inner.last_live_snap_at = Some(Instant::now());
                        emit_snap = true;
                    }
                }
            }
        }

        if !decoded_pcm.is_empty() {
            if let Some(cb) = self.on_rx_pcm.lock().unwrap().as_ref() {
                cb(
                    frame.slot,
                    frame.source_id,
                    frame.destination_id,
                    speaker,
                    decoded_pcm,
                    play_audio,
                );
            }
        }
        if emit_snap {
            self.emit_snapshot().await;
        }
    }

    pub async fn start_tx(&self) -> Result<(), String> {
        let cfg = self.config.lock().unwrap().clone();
        if !(1..=0x00ff_ffff).contains(&cfg.dmr_id) {
            return Err("请先设置有效的 DMR ID".into());
        }
        let tg = cfg.current_talkgroup();
        if !(1..=0x00ff_ffff).contains(&tg) {
            return Err("请先选择有效的 Talk Group".into());
        }
        let essid = compute_essid(cfg.dmr_id, cfg.essid)?;
        let stream_id: u32 = rand::thread_rng().gen();
        let params = DmrFrameParams {
            source_id: cfg.dmr_id,
            destination_id: tg,
            repeater_id: essid,
            stream_id,
            slot: cfg.slot,
            color_code: cfg.color_code,
            is_group_call: true,
        };
        let header = voice_lc_header(&params)?;
        let vocoder = DmrVocoder::new()?;

        {
            let mut inner = self.inner.lock().unwrap();
            if inner.connection != "connected" {
                return Err("DMR 尚未连接服务器".into());
            }
            if inner.tx.is_some() {
                return Ok(());
            }
            let Some(tx_sender) = inner.tx_sender.clone() else {
                return Err("DMR 发送通道未就绪".into());
            };
            inner.reset_all_rx(&cfg);
            inner.tx = Some(TxState {
                vocoder,
                params,
                pcm_buf: Vec::with_capacity(PCM_SAMPLE_COUNT * 4),
                ambe_buf: Vec::with_capacity(54),
                sequence: 0,
                burst: 0,
                started_at: Instant::now(),
            });
            let _ = tx_sender.send(header.to_vec());
        }
        self.emit_snapshot().await;
        Ok(())
    }

    pub fn feed_pcm(&self, pcm: &[i16]) {
        if pcm.is_empty() {
            return;
        }
        let mut inner = self.inner.lock().unwrap();
        let Some(tx_sender) = inner.tx_sender.clone() else {
            return;
        };
        let Some(tx) = inner.tx.as_mut() else {
            return;
        };
        tx.pcm_buf.extend_from_slice(pcm);
        let mut sent = 0u64;
        while tx.pcm_buf.len() >= PCM_SAMPLE_COUNT {
            let chunk: Vec<i16> = tx.pcm_buf.drain(..PCM_SAMPLE_COUNT).collect();
            let frame_in: [i16; PCM_SAMPLE_COUNT] = chunk.try_into().unwrap();
            if let Ok(ambe) = tx.vocoder.encode(&frame_in) {
                tx.ambe_buf.extend_from_slice(&ambe);
                if tx.ambe_buf.len() >= 27 {
                    let b: [u8; 27] = tx.ambe_buf.drain(..27).collect::<Vec<u8>>().try_into().unwrap();
                    tx.sequence = tx.sequence.wrapping_add(1);
                    if let Ok(pkt) = voice_burst(&b, tx.burst, tx.sequence, &tx.params) {
                        let _ = tx_sender.send(pkt.to_vec());
                        sent += 1;
                    }
                    tx.burst = (tx.burst + 1) % 6;
                }
            }
        }
        if sent > 0 {
            self.tx_frames.fetch_add(sent, Ordering::Relaxed);
        }
    }

    pub async fn stop_tx(&self) {
        let cfg = self.config.lock().unwrap().clone();
        let (speaker, name, location) = self.speaker_identity(cfg.dmr_id);
        {
            let mut inner = self.inner.lock().unwrap();
            let Some(mut tx) = inner.tx.take() else {
                return;
            };
            if let Some(tx_sender) = inner.tx_sender.clone() {
                if !tx.pcm_buf.is_empty() {
                    let target = ((tx.pcm_buf.len() + PCM_SAMPLE_COUNT - 1) / PCM_SAMPLE_COUNT)
                        * PCM_SAMPLE_COUNT;
                    tx.pcm_buf.resize(target, 0);
                    while tx.pcm_buf.len() >= PCM_SAMPLE_COUNT {
                        let chunk: Vec<i16> = tx.pcm_buf.drain(..PCM_SAMPLE_COUNT).collect();
                        let frame_in: [i16; PCM_SAMPLE_COUNT] = chunk.try_into().unwrap();
                        if let Ok(ambe) = tx.vocoder.encode(&frame_in) {
                            tx.ambe_buf.extend_from_slice(&ambe);
                            if tx.ambe_buf.len() >= 27 {
                                let b: [u8; 27] = tx
                                    .ambe_buf
                                    .drain(..27)
                                    .collect::<Vec<u8>>()
                                    .try_into()
                                    .unwrap();
                                tx.sequence = tx.sequence.wrapping_add(1);
                                if let Ok(pkt) = voice_burst(&b, tx.burst, tx.sequence, &tx.params) {
                                    let _ = tx_sender.send(pkt.to_vec());
                                    self.tx_frames.fetch_add(1, Ordering::Relaxed);
                                }
                                tx.burst = (tx.burst + 1) % 6;
                            }
                        }
                    }
                }
                let silence = [0i16; PCM_SAMPLE_COUNT];
                for _ in 0..ENCODER_DELAY_FRAMES {
                    if let Ok(ambe) = tx.vocoder.encode(&silence) {
                        tx.ambe_buf.extend_from_slice(&ambe);
                        if tx.ambe_buf.len() >= 27 {
                            let b: [u8; 27] = tx
                                .ambe_buf
                                .drain(..27)
                                .collect::<Vec<u8>>()
                                .try_into()
                                .unwrap();
                            tx.sequence = tx.sequence.wrapping_add(1);
                            if let Ok(pkt) = voice_burst(&b, tx.burst, tx.sequence, &tx.params) {
                                let _ = tx_sender.send(pkt.to_vec());
                                self.tx_frames.fetch_add(1, Ordering::Relaxed);
                            }
                            tx.burst = (tx.burst + 1) % 6;
                        }
                    }
                }
                while !tx.ambe_buf.is_empty() {
                    tx.ambe_buf.extend_from_slice(&SILENCE_AMBE);
                    if tx.ambe_buf.len() >= 27 {
                        let b: [u8; 27] = tx
                            .ambe_buf
                            .drain(..27)
                            .collect::<Vec<u8>>()
                            .try_into()
                            .unwrap();
                        tx.sequence = tx.sequence.wrapping_add(1);
                        if let Ok(pkt) = voice_burst(&b, tx.burst, tx.sequence, &tx.params) {
                            let _ = tx_sender.send(pkt.to_vec());
                            self.tx_frames.fetch_add(1, Ordering::Relaxed);
                        }
                        tx.burst = (tx.burst + 1) % 6;
                    }
                }
                tx.sequence = tx.sequence.wrapping_add(1);
                if let Ok(term) = terminator(tx.sequence, &tx.params) {
                    let _ = tx_sender.send(term.to_vec());
                }
            }
            let dur = tx.started_at.elapsed().as_millis() as u64;
            if dur >= 150 {
                inner.push_call(
                    tx.params.slot,
                    tx.params.destination_id,
                    cfg.talkgroup_name(tx.params.destination_id),
                    tx.params.source_id,
                    if cfg.callsign.is_empty() { speaker } else { cfg.callsign },
                    name,
                    location,
                    "tx",
                    dur,
                    0,
                    0.0,
                );
            }
        }
        self.emit_snapshot().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slot_rx_tracks_jitter_and_packet_loss() {
        let mut st = SlotRxState::new();
        let t0 = Instant::now();
        // Receive seq 0, 1, 3 (seq 2 lost), 4 with jittery spacing
        st.note_voice_packet(0, t0);
        st.note_voice_packet(1, t0 + Duration::from_millis(60));
        st.note_voice_packet(3, t0 + Duration::from_millis(200)); // delta=2 (expected 120ms, dev 80ms)
        st.note_voice_packet(4, t0 + Duration::from_millis(260));
        let (jitter_ms, loss_pct) = st.call_metrics();
        assert_eq!(st.expected_pkts, 5);
        assert_eq!(st.lost_pkts, 1);
        assert!((loss_pct - 20.0).abs() < 0.1, "unexpected loss {loss_pct}");
        assert!(jitter_ms > 0, "expected non-zero jitter, got {jitter_ms}");
    }
}
