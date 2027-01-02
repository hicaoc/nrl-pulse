use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use nrl_core::RuntimeState;
use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, watch};
use tokio_tungstenite::tungstenite::Message;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct MonitorSpeaker {
    #[serde(default)]
    pub callsign: String,
    #[serde(default)]
    pub ssid: i32,
    #[serde(default)]
    pub dmrid: Option<i64>,
}

impl MonitorSpeaker {
    pub fn display(&self) -> String {
        format!("{}-{}", self.callsign, self.ssid)
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct MonitorRoom {
    /// Server wire format uses `room_key` (fallback alias `key` for safety)
    #[serde(default, alias = "key")]
    pub room_key: String,
    #[serde(default)]
    pub server_id: String,
    #[serde(default)]
    pub server_name: String,
    #[serde(default)]
    pub room_id: i32,
    #[serde(default)]
    pub room_name: String,
    #[serde(default)]
    pub room_type: i32,
    /// Server wire format uses `online_dev_number`
    #[serde(default, alias = "online_devices")]
    pub online_dev_number: i32,
    #[serde(default)]
    pub total_dev_number: i32,
    /// Optional top-level single speaker fields
    #[serde(default)]
    pub callsign: String,
    #[serde(default)]
    pub ssid: i32,
    #[serde(default)]
    pub active: bool,
    #[serde(default)]
    pub speakers: Vec<MonitorSpeaker>,
    #[serde(default)]
    pub subscriber_count: i32,
}

impl MonitorRoom {
    pub fn speaker_text(&self) -> String {
        if !self.speakers.is_empty() {
            self.speakers
                .iter()
                .filter(|s| !s.callsign.trim().is_empty())
                .map(|s| s.display())
                .collect::<Vec<_>>()
                .join(" / ")
        } else if !self.callsign.trim().is_empty() {
            format!("{}-{}", self.callsign.trim(), self.ssid)
        } else {
            String::new()
        }
    }

    /// Merge partial `room_state` JSON update without clobbering existing metadata
    pub fn apply_patch(&mut self, obj: &serde_json::Map<String, serde_json::Value>) {
        if let Some(v) = obj.get("room_id").and_then(|x| x.as_i64()) {
            self.room_id = v as i32;
        }
        if let Some(v) = obj.get("room_name").and_then(|x| x.as_str()) {
            if !v.is_empty() {
                self.room_name = v.to_string();
            }
        }
        if let Some(v) = obj.get("room_type").and_then(|x| x.as_i64()) {
            self.room_type = v as i32;
        }
        if let Some(v) = obj.get("server_id").and_then(|x| x.as_str()) {
            self.server_id = v.to_string();
        }
        if let Some(v) = obj.get("server_name").and_then(|x| x.as_str()) {
            self.server_name = v.to_string();
        }
        if let Some(v) = obj
            .get("online_dev_number")
            .or_else(|| obj.get("online_devices"))
            .and_then(|x| x.as_i64())
        {
            self.online_dev_number = v as i32;
        }
        if let Some(v) = obj.get("total_dev_number").and_then(|x| x.as_i64()) {
            self.total_dev_number = v as i32;
        }
        if let Some(v) = obj.get("subscriber_count").and_then(|x| x.as_i64()) {
            self.subscriber_count = v as i32;
        }
        if let Some(v) = obj.get("callsign").and_then(|x| x.as_str()) {
            self.callsign = v.to_string();
        }
        if let Some(v) = obj.get("ssid").and_then(|x| x.as_i64()) {
            self.ssid = v as i32;
        }
        if let Some(spks_val) = obj.get("speakers") {
            if spks_val.is_null() {
                self.speakers.clear();
            } else if let Ok(spks) = serde_json::from_value::<Vec<MonitorSpeaker>>(spks_val.clone())
            {
                self.speakers = spks;
            }
        }
        if let Some(active) = obj.get("active").and_then(|x| x.as_bool()) {
            self.active = active;
            if !active {
                if !obj.contains_key("speakers") {
                    self.speakers.clear();
                }
                if !obj.contains_key("callsign") {
                    self.callsign.clear();
                }
            }
        }
    }
}

#[derive(Clone, Debug)]
pub enum MonitorEvent {
    Connecting,
    Connected,
    Disconnected {
        error: Option<String>,
    },
    Snapshot {
        rooms: Vec<MonitorRoom>,
        subscriptions: Vec<String>,
        total_subs: usize,
        connected_clients: usize,
        online_devices: usize,
    },
    Rooms(Vec<MonitorRoom>),
    RoomStatePatch {
        room_key: String,
        raw: serde_json::Value,
    },
    Subscriptions(Vec<String>),
    Stats {
        total_subs: usize,
        connected_clients: usize,
        online_devices: usize,
    },
    Error(String),
    AudioFrame {
        level: f32,
        spectrum: Vec<f32>,
    },
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push('%');
            out.push_str(&format!("{b:02X}"));
        }
    }
    out
}

pub fn build_ws_url(server_host: &str, token: &str) -> String {
    let mut host = server_host.trim();
    for prefix in ["wss://", "ws://", "https://", "http://"] {
        if let Some(rest) = host.strip_prefix(prefix) {
            host = rest;
            break;
        }
    }
    let host = host.trim_end_matches('/');
    let host = if host.is_empty() { "nrlptt.com" } else { host };
    let scheme = if host.starts_with("localhost") || host.starts_with("127.0.0.1") {
        "ws"
    } else {
        "wss"
    };
    let tok = token.trim();
    if tok.is_empty() {
        format!("{scheme}://{host}/ws/calls")
    } else {
        format!("{scheme}://{host}/ws/calls?token={}", percent_encode(tok))
    }
}

pub fn subscribe_json(room_key: &str) -> String {
    serde_json::json!({
        "action": "subscribe",
        "room_keys": [room_key],
    })
    .to_string()
}

pub fn unsubscribe_json(room_key: &str) -> String {
    serde_json::json!({
        "action": "unsubscribe",
        "room_keys": [room_key],
    })
    .to_string()
}

pub fn subscribe_many_json(room_keys: &[String]) -> String {
    serde_json::json!({
        "action": "subscribe",
        "room_keys": room_keys,
    })
    .to_string()
}

pub fn unsubscribe_many_json(room_keys: &[String]) -> String {
    serde_json::json!({
        "action": "unsubscribe",
        "room_keys": room_keys,
    })
    .to_string()
}

fn parse_text_message(text: &str) -> Option<MonitorEvent> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    let ty = v.get("type").and_then(|t| t.as_str()).unwrap_or("");
    match ty {
        "snapshot" => {
            let mut rooms: Vec<MonitorRoom> = v
                .get("rooms")
                .cloned()
                .and_then(|x| serde_json::from_value(x).ok())
                .unwrap_or_default();
            rooms.retain(|r| !r.room_key.trim().is_empty());
            let subscriptions: Vec<String> = v
                .get("subscriptions")
                .cloned()
                .and_then(|x| serde_json::from_value(x).ok())
                .unwrap_or_default();
            let total_subs = v.get("total_subs").and_then(|x| x.as_u64()).unwrap_or(0) as usize;
            let connected_clients = v
                .get("connected_clients")
                .and_then(|x| x.as_u64())
                .unwrap_or(0) as usize;
            let online_devices = v
                .get("online_devices")
                .and_then(|x| x.as_u64())
                .unwrap_or(0) as usize;
            Some(MonitorEvent::Snapshot {
                rooms,
                subscriptions,
                total_subs,
                connected_clients,
                online_devices,
            })
        }
        "rooms" => {
            let mut rooms: Vec<MonitorRoom> = v
                .get("rooms")
                .cloned()
                .and_then(|x| serde_json::from_value(x).ok())
                .unwrap_or_default();
            rooms.retain(|r| !r.room_key.trim().is_empty());
            Some(MonitorEvent::Rooms(rooms))
        }
        "room_state" => {
            let raw = v.get("room")?.clone();
            let room_key = raw
                .get("room_key")
                .or_else(|| raw.get("key"))
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            if room_key.is_empty() {
                return None;
            }
            Some(MonitorEvent::RoomStatePatch { room_key, raw })
        }
        "subscriptions" => {
            let subscriptions: Vec<String> = v
                .get("subscriptions")
                .cloned()
                .and_then(|x| serde_json::from_value(x).ok())
                .unwrap_or_default();
            Some(MonitorEvent::Subscriptions(subscriptions))
        }
        "stats" => {
            let total_subs = v.get("total_subs").and_then(|x| x.as_u64()).unwrap_or(0) as usize;
            let connected_clients = v
                .get("connected_clients")
                .and_then(|x| x.as_u64())
                .unwrap_or(0) as usize;
            let online_devices = v
                .get("online_devices")
                .and_then(|x| x.as_u64())
                .unwrap_or(0) as usize;
            Some(MonitorEvent::Stats {
                total_subs,
                connected_clients,
                online_devices,
            })
        }
        "error" => {
            let msg = v
                .get("message")
                .and_then(|x| x.as_str())
                .unwrap_or("监控服务返回未知错误")
                .to_string();
            Some(MonitorEvent::Error(msg))
        }
        _ => None,
    }
}

fn track_local_subscription(active_subs: &mut HashSet<String>, cmd: &str) {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(cmd) else {
        return;
    };
    let action = v.get("action").and_then(|a| a.as_str()).unwrap_or("");
    let Some(keys) = v.get("room_keys").and_then(|k| k.as_array()) else {
        return;
    };
    for key in keys.iter().filter_map(|x| x.as_str()) {
        let k = key.trim();
        if k.is_empty() {
            continue;
        }
        match action {
            "subscribe" => {
                active_subs.insert(k.to_string());
            }
            "unsubscribe" => {
                active_subs.remove(k);
            }
            _ => {}
        }
    }
}

pub async fn run_monitor_loop(
    server_host: String,
    mut token: String,
    runtime: RuntimeState,
    audio_enabled: Arc<AtomicBool>,
    mut cmd_rx: mpsc::UnboundedReceiver<String>,
    mut cancel_rx: watch::Receiver<bool>,
    ev_tx: mpsc::UnboundedSender<(u64, MonitorEvent)>,
    generation: u64,
) {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let mut active_subs: HashSet<String> = HashSet::new();
    let mut latest_wall_speaker: String = "WALL".to_string();
    let mut last_audio_notify = Instant::now() - Duration::from_secs(1);

    loop {
        if *cancel_rx.borrow() {
            break;
        }

        let url = build_ws_url(&server_host, &token);
        let _ = ev_tx.send((generation, MonitorEvent::Connecting));

        let connect_res = tokio::select! {
            res = tokio_tungstenite::connect_async(&url) => res,
            _ = cancel_rx.changed() => break,
        };

        let ws_stream = match connect_res {
            Ok((stream, _)) => stream,
            Err(err) => {
                let _ = ev_tx.send((
                    generation,
                    MonitorEvent::Disconnected {
                        error: Some(format!("连接失败: {err}")),
                    },
                ));
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_secs(2)) => {}
                    _ = cancel_rx.changed() => break,
                }
                continue;
            }
        };

        let _ = ev_tx.send((generation, MonitorEvent::Connected));
        let (mut write, mut read) = ws_stream.split();
        let mut received_any_message = false;

        // Re-subscribe any rooms we were listening to before a brief reconnect
        if !active_subs.is_empty() {
            let keys: Vec<String> = active_subs.iter().cloned().collect();
            let msg = serde_json::json!({
                "action": "subscribe",
                "room_keys": keys,
            })
            .to_string();
            let _ = write.send(Message::Text(msg.into())).await;
        }

        let mut ping_interval = tokio::time::interval(Duration::from_secs(10));
        ping_interval.tick().await; // consume immediate tick

        let mut disconnect_err: Option<String> = None;

        loop {
            tokio::select! {
                _ = cancel_rx.changed() => {
                    let _ = write.send(Message::Close(None)).await;
                    return;
                }
                _ = ping_interval.tick() => {
                    if let Err(e) = write.send(Message::Text(r#"{"action":"ping"}"#.into())).await {
                        disconnect_err = Some(format!("心跳发送失败: {e}"));
                        break;
                    }
                }
                maybe_cmd = cmd_rx.recv() => {
                    let Some(cmd) = maybe_cmd else {
                        let _ = write.send(Message::Close(None)).await;
                        return;
                    };
                    track_local_subscription(&mut active_subs, &cmd);
                    if let Err(e) = write.send(Message::Text(cmd.into())).await {
                        disconnect_err = Some(format!("指令发送失败: {e}"));
                        break;
                    }
                }
                maybe_msg = read.next() => {
                    match maybe_msg {
                        Some(Ok(Message::Text(text))) => {
                            received_any_message = true;
                            if let Some(ev) = parse_text_message(text.as_str()) {
                                match &ev {
                                    MonitorEvent::Snapshot {
                                        rooms,
                                        subscriptions,
                                        ..
                                    } => {
                                        if active_subs.is_empty() && !subscriptions.is_empty() {
                                            active_subs = subscriptions.iter().cloned().collect();
                                        }
                                        if let Some(spk) = rooms
                                            .iter()
                                            .find(|r| {
                                                r.active && active_subs.contains(&r.room_key)
                                            })
                                            .map(|r| {
                                                let s = r.speaker_text();
                                                if !s.is_empty() {
                                                    s
                                                } else if !r.room_name.trim().is_empty() {
                                                    r.room_name.trim().to_string()
                                                } else {
                                                    format!("R{}", r.room_id)
                                                }
                                            })
                                        {
                                            latest_wall_speaker = spk;
                                        }
                                    }
                                    MonitorEvent::Rooms(rooms) => {
                                        if let Some(spk) = rooms
                                            .iter()
                                            .find(|r| {
                                                r.active && active_subs.contains(&r.room_key)
                                            })
                                            .map(|r| {
                                                let s = r.speaker_text();
                                                if !s.is_empty() {
                                                    s
                                                } else if !r.room_name.trim().is_empty() {
                                                    r.room_name.trim().to_string()
                                                } else {
                                                    format!("R{}", r.room_id)
                                                }
                                            })
                                        {
                                            latest_wall_speaker = spk;
                                        }
                                    }
                                    MonitorEvent::RoomStatePatch { room_key, raw } => {
                                        if active_subs.contains(room_key)
                                            && raw
                                                .get("active")
                                                .and_then(|x| x.as_bool())
                                                .unwrap_or(false)
                                        {
                                            if let Some(cs) = raw
                                                .get("callsign")
                                                .and_then(|x| x.as_str())
                                                .filter(|s| !s.trim().is_empty())
                                            {
                                                latest_wall_speaker = cs.trim().to_string();
                                            }
                                        }
                                    }
                                    MonitorEvent::Subscriptions(subs) => {
                                        active_subs = subs.iter().cloned().collect();
                                    }
                                    _ => {}
                                }
                                let _ = ev_tx.send((generation, ev));
                            }
                        }
                        Some(Ok(Message::Binary(bytes))) => {
                            received_any_message = true;
                            if audio_enabled.load(Ordering::Relaxed) && !bytes.is_empty() {
                                let pcm = nrl_core::g711::decode_alaw_frame(&bytes);
                                runtime.enqueue_monitor_pcm(&pcm);
                                runtime
                                    .note_wall_voice_frame(latest_wall_speaker.clone(), &pcm)
                                    .await;
                                if last_audio_notify.elapsed() >= Duration::from_millis(32) {
                                    last_audio_notify = Instant::now();
                                    let (level, spectrum) = RuntimeState::analyze_pcm(&pcm);
                                    let _ = ev_tx.send((
                                        generation,
                                        MonitorEvent::AudioFrame { level, spectrum },
                                    ));
                                }
                            }
                        }
                        Some(Ok(Message::Ping(payload))) => {
                            let _ = write.send(Message::Pong(payload)).await;
                        }
                        Some(Ok(Message::Pong(_))) | Some(Ok(Message::Frame(_))) => {}
                        Some(Ok(Message::Close(_))) => {
                            break;
                        }
                        Some(Err(e)) => {
                            disconnect_err = Some(format!("连接中断: {e}"));
                            break;
                        }
                        None => {
                            break;
                        }
                    }
                }
            }
        }

        // If server accepted handshake and closed immediately without any data,
        // token may be rejected/expired — fall back to anonymous mode on retry
        if !received_any_message && !token.trim().is_empty() {
            token.clear();
            disconnect_err = Some("登录 Token 无效或被监控服务拒绝，正在以匿名模式重连…".into());
        }

        let _ = ev_tx.send((
            generation,
            MonitorEvent::Disconnected {
                error: disconnect_err,
            },
        ));

        tokio::select! {
            _ = tokio::time::sleep(Duration::from_secs(2)) => {}
            _ = cancel_rx.changed() => break,
        }
    }
}
