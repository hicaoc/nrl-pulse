//! Built-in Hamlib `rigctld`-compatible TCP server for zero-driver integration
//! with WSJT-X, JTDX, JS8Call, FLDigi, N1MM+, Log4OM, MacLoggerDX, etc.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{watch, RwLock};

use crate::models::RigctldSnapshot;

#[derive(Clone, Debug)]
pub struct RigctldSharedState {
    pub frequency_hz: u64,
    pub mode: String,
    pub passband_hz: u32,
    pub ptt: bool,
    pub s_meter: f32,
    pub civ_addr: u8,
    pub is_yaesu: bool,
    pub link_nrl_ptt: bool,
    pub last_command: String,
    pub last_error: String,
}

impl Default for RigctldSharedState {
    fn default() -> Self {
        Self {
            frequency_hz: 14_074_000,
            mode: "USB".into(),
            passband_hz: 2400,
            ptt: false,
            s_meter: 0.0,
            civ_addr: 0x94,
            is_yaesu: false,
            link_nrl_ptt: true,
            last_command: String::new(),
            last_error: String::new(),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct RigctldReply {
    pub response: String,
    pub close: bool,
    pub cat_bytes: Option<Vec<u8>>,
    pub ptt_action: Option<bool>,
    pub morse_text: Option<String>,
    pub stop_morse: bool,
    pub state_changed: bool,
}

#[derive(Clone)]
pub struct RigctldCallbacks {
    pub on_cat_bytes: Arc<dyn Fn(Vec<u8>) + Send + Sync>,
    pub on_ptt: Arc<dyn Fn(bool) + Send + Sync>,
    pub on_send_morse: Arc<dyn Fn(String) + Send + Sync>,
    pub on_stop_morse: Arc<dyn Fn() + Send + Sync>,
    pub on_state_changed: Arc<dyn Fn(RigctldSnapshot) + Send + Sync>,
}

#[derive(Clone)]
pub struct RigctldServer {
    running: Arc<AtomicBool>,
    client_count: Arc<AtomicU32>,
    bind_addr: Arc<RwLock<String>>,
    port: Arc<AtomicU32>,
    state: Arc<RwLock<RigctldSharedState>>,
    stop_tx: Arc<RwLock<Option<watch::Sender<bool>>>>,
}

impl Default for RigctldServer {
    fn default() -> Self {
        Self::new()
    }
}

impl RigctldServer {
    pub fn new() -> Self {
        Self {
            running: Arc::new(AtomicBool::new(false)),
            client_count: Arc::new(AtomicU32::new(0)),
            bind_addr: Arc::new(RwLock::new("127.0.0.1".into())),
            port: Arc::new(AtomicU32::new(4532)),
            state: Arc::new(RwLock::new(RigctldSharedState::default())),
            stop_tx: Arc::new(RwLock::new(None)),
        }
    }

    pub async fn snapshot(&self) -> RigctldSnapshot {
        let st = self.state.read().await;
        RigctldSnapshot {
            running: self.running.load(Ordering::Relaxed),
            bind_addr: self.bind_addr.read().await.clone(),
            port: self.port.load(Ordering::Relaxed) as u16,
            client_count: self.client_count.load(Ordering::Relaxed),
            civ_addr: st.civ_addr,
            frequency_hz: st.frequency_hz,
            mode: st.mode.clone(),
            ptt: st.ptt,
            last_command: st.last_command.clone(),
            last_error: st.last_error.clone(),
        }
    }

    pub async fn update_from_ui(
        &self,
        freq_hz: u64,
        mode: &str,
        s_meter: f32,
        civ_addr: u8,
        is_yaesu: bool,
    ) {
        let mut st = self.state.write().await;
        if freq_hz > 0 {
            st.frequency_hz = freq_hz;
        }
        if !mode.trim().is_empty() {
            st.mode = mode.trim().to_ascii_uppercase();
        }
        st.s_meter = s_meter.clamp(0.0, 1.0);
        st.civ_addr = civ_addr;
        st.is_yaesu = is_yaesu;
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn start(
        &self,
        bind_addr: String,
        port: u16,
        civ_addr: u8,
        is_yaesu: bool,
        link_nrl_ptt: bool,
        initial_freq_hz: u64,
        initial_mode: String,
        callbacks: RigctldCallbacks,
    ) -> Result<RigctldSnapshot, String> {
        self.stop().await;

        let addr = format!("{}:{}", bind_addr.trim(), port);
        let listener = TcpListener::bind(&addr)
            .await
            .map_err(|e| format!("绑定 rigctld {addr} 失败: {e}"))?;

        let (stop_tx, stop_rx) = watch::channel(false);
        {
            let mut b = self.bind_addr.write().await;
            *b = bind_addr.trim().to_string();
        }
        self.port.store(u32::from(port), Ordering::Relaxed);
        self.client_count.store(0, Ordering::Relaxed);
        self.running.store(true, Ordering::Relaxed);
        {
            let mut st = self.state.write().await;
            st.civ_addr = civ_addr;
            st.is_yaesu = is_yaesu;
            st.link_nrl_ptt = link_nrl_ptt;
            if initial_freq_hz > 0 {
                st.frequency_hz = initial_freq_hz;
            }
            if !initial_mode.trim().is_empty() {
                st.mode = initial_mode.trim().to_ascii_uppercase();
            }
            st.last_error.clear();
        }
        {
            let mut guard = self.stop_tx.write().await;
            *guard = Some(stop_tx);
        }

        let srv = self.clone();
        let cb = callbacks.clone();
        tokio::spawn(async move {
            let mut stop_rx = stop_rx;
            loop {
                tokio::select! {
                    changed = stop_rx.changed() => {
                        if changed.is_err() || *stop_rx.borrow() {
                            break;
                        }
                    }
                    accept_res = listener.accept() => {
                        match accept_res {
                            Ok((stream, _peer)) => {
                                let srv_c = srv.clone();
                                let cb_c = cb.clone();
                                let stop_c = stop_rx.clone();
                                srv_c.client_count.fetch_add(1, Ordering::Relaxed);
                                (cb_c.on_state_changed)(srv_c.snapshot().await);
                                tokio::spawn(async move {
                                    handle_client(stream, srv_c.clone(), cb_c.clone(), stop_c).await;
                                    srv_c.client_count.fetch_sub(1, Ordering::Relaxed);
                                    (cb_c.on_state_changed)(srv_c.snapshot().await);
                                });
                            }
                            Err(err) => {
                                {
                                    let mut st = srv.state.write().await;
                                    st.last_error = format!("accept 失败: {err}");
                                }
                                (cb.on_state_changed)(srv.snapshot().await);
                                break;
                            }
                        }
                    }
                }
            }
            srv.running.store(false, Ordering::Relaxed);
            (cb.on_state_changed)(srv.snapshot().await);
        });

        let snap = self.snapshot().await;
        (callbacks.on_state_changed)(snap.clone());
        Ok(snap)
    }

    pub async fn stop(&self) -> RigctldSnapshot {
        self.running.store(false, Ordering::Relaxed);
        if let Some(tx) = self.stop_tx.write().await.take() {
            let _ = tx.send(true);
        }
        self.client_count.store(0, Ordering::Relaxed);
        {
            let mut st = self.state.write().await;
            st.ptt = false;
        }
        self.snapshot().await
    }
}

async fn handle_client(
    stream: TcpStream,
    srv: RigctldServer,
    callbacks: RigctldCallbacks,
    mut stop_rx: watch::Receiver<bool>,
) {
    let (reader, mut writer) = stream.into_split();
    let mut lines = BufReader::new(reader).lines();

    loop {
        tokio::select! {
            changed = stop_rx.changed() => {
                if changed.is_err() || *stop_rx.borrow() {
                    break;
                }
            }
            res = lines.next_line() => {
                match res {
                    Ok(Some(line)) => {
                        let reply = {
                            let mut st = srv.state.write().await;
                            handle_rigctld_line(&mut st, &line)
                        };
                        if !reply.response.is_empty()
                            && writer.write_all(reply.response.as_bytes()).await.is_err()
                        {
                            break;
                        }
                        if let Some(cat) = reply.cat_bytes {
                            (callbacks.on_cat_bytes)(cat);
                        }
                        if let Some(ptt) = reply.ptt_action {
                            (callbacks.on_ptt)(ptt);
                        }
                        if let Some(morse) = reply.morse_text {
                            (callbacks.on_send_morse)(morse);
                        }
                        if reply.stop_morse {
                            (callbacks.on_stop_morse)();
                        }
                        if reply.state_changed {
                            (callbacks.on_state_changed)(srv.snapshot().await);
                        }
                        if reply.close {
                            break;
                        }
                    }
                    _ => break,
                }
            }
        }
    }
}

pub fn encode_civ_freq_bcd(freq_hz: u64) -> [u8; 5] {
    let mut v = freq_hz;
    let mut out = [0u8; 5];
    for slot in &mut out {
        let lo = (v % 10) as u8;
        v /= 10;
        let hi = (v % 10) as u8;
        v /= 10;
        *slot = (hi << 4) | lo;
    }
    out
}

pub fn build_civ_frame(civ_addr: u8, cmd: u8, sub: Option<u8>, data: &[u8]) -> Vec<u8> {
    let mut f = Vec::with_capacity(7 + data.len());
    f.extend_from_slice(&[0xFE, 0xFE, civ_addr, 0xE0, cmd]);
    if let Some(s) = sub {
        f.push(s);
    }
    f.extend_from_slice(data);
    f.push(0xFD);
    f
}

fn format_ok(ext_cmd: Option<&str>, lines: &[String]) -> String {
    if let Some(cmd) = ext_cmd {
        let mut out = format!("{cmd}:");
        for l in lines {
            out.push('\n');
            out.push_str(l);
        }
        out.push_str("\nRPRT 0\n");
        out
    } else if lines.is_empty() {
        "RPRT 0\n".to_string()
    } else {
        let mut out = lines.join("\n");
        out.push('\n');
        out
    }
}

fn mode_to_civ(mode: &str) -> (u8, bool) {
    match mode.to_ascii_uppercase().as_str() {
        "LSB" => (0x00, false),
        "PKTLSB" | "LSB-D" => (0x00, true),
        "USB" => (0x01, false),
        "PKTUSB" | "USB-D" | "DIGU" | "DATA" => (0x01, true),
        "AM" => (0x02, false),
        "CW" | "CWR" => (0x03, false),
        "RTTY" | "RTTYR" => (0x04, false),
        "FM" | "PKTFM" => (0x05, false),
        _ => (0x01, false),
    }
}

fn s_meter_to_db(s: f32) -> i32 {
    // Map normalized 0.0..=1.0 to Hamlib STRENGTH dB relative to S9 (-54..=+40)
    ((s.clamp(0.0, 1.0) * 94.0) - 54.0).round() as i32
}

pub fn handle_rigctld_line(st: &mut RigctldSharedState, raw_line: &str) -> RigctldReply {
    let trimmed = raw_line.trim();
    if trimmed.is_empty() {
        return RigctldReply::default();
    }
    let (ext_mode, body) = if let Some(rest) = trimmed.strip_prefix('+') {
        (true, rest.trim())
    } else {
        (false, trimmed)
    };
    let mut parts = body.split_whitespace();
    let cmd = parts.next().unwrap_or("");
    let ext_label = if ext_mode { Some(cmd) } else { None };
    st.last_command = body.to_string();

    match cmd {
        "q" | "Q" | "\\quit" => RigctldReply {
            close: true,
            ..Default::default()
        },
        "f" | "\\get_freq" => RigctldReply {
            response: format_ok(ext_label, &[st.frequency_hz.to_string()]),
            ..Default::default()
        },
        "F" | "\\set_freq" => {
            let val = parts
                .next()
                .and_then(|s| s.parse::<f64>().ok())
                .unwrap_or(st.frequency_hz as f64)
                .round() as u64;
            let clamped = val.clamp(30_000, 470_000_000);
            st.frequency_hz = clamped;
            let cat = if st.is_yaesu {
                format!("FA{:09};", clamped).into_bytes()
            } else {
                let bcd = encode_civ_freq_bcd(clamped);
                build_civ_frame(st.civ_addr, 0x05, None, &bcd)
            };
            RigctldReply {
                response: format_ok(ext_label, &[]),
                cat_bytes: Some(cat),
                state_changed: true,
                ..Default::default()
            }
        }
        "m" | "\\get_mode" => RigctldReply {
            response: format_ok(
                ext_label,
                &[st.mode.clone(), st.passband_hz.to_string()],
            ),
            ..Default::default()
        },
        "M" | "\\set_mode" => {
            let mode = parts
                .next()
                .unwrap_or("USB")
                .to_ascii_uppercase();
            let pb = parts
                .next()
                .and_then(|s| s.parse::<i32>().ok())
                .filter(|&v| v > 0)
                .unwrap_or(2400) as u32;
            st.mode = mode.clone();
            st.passband_hz = pb;
            let cat = if st.is_yaesu {
                let code = match mode.as_str() {
                    "LSB" => "1",
                    "USB" => "2",
                    "CW" => "3",
                    "FM" => "4",
                    "AM" => "5",
                    "RTTY" => "6",
                    "PKTLSB" => "8",
                    "PKTUSB" => "C",
                    _ => "2",
                };
                format!("MD0{code};").into_bytes()
            } else {
                let (code, is_data) = mode_to_civ(&mode);
                let mut frames = build_civ_frame(st.civ_addr, 0x06, None, &[code, 0x01]);
                if is_data {
                    frames.extend_from_slice(&build_civ_frame(
                        st.civ_addr,
                        0x1A,
                        Some(0x06),
                        &[0x01, 0x01],
                    ));
                }
                frames
            };
            RigctldReply {
                response: format_ok(ext_label, &[]),
                cat_bytes: Some(cat),
                state_changed: true,
                ..Default::default()
            }
        }
        "t" | "\\get_ptt" => RigctldReply {
            response: format_ok(ext_label, &[if st.ptt { "1" } else { "0" }.to_string()]),
            ..Default::default()
        },
        "T" | "\\set_ptt" => {
            let arg = parts.next().unwrap_or("0");
            let on = arg == "1" || arg == "2" || arg == "3";
            st.ptt = on;
            let cat = if st.is_yaesu {
                if on {
                    b"TX1;".to_vec()
                } else {
                    b"TX0;".to_vec()
                }
            } else {
                build_civ_frame(st.civ_addr, 0x1C, Some(0x00), &[if on { 0x01 } else { 0x00 }])
            };
            RigctldReply {
                response: format_ok(ext_label, &[]),
                cat_bytes: Some(cat),
                ptt_action: if st.link_nrl_ptt { Some(on) } else { None },
                state_changed: true,
                ..Default::default()
            }
        }
        "v" | "\\get_vfo" => RigctldReply {
            response: format_ok(ext_label, &["VFOA".to_string()]),
            ..Default::default()
        },
        "V" | "\\set_vfo" | "S" | "\\set_split_vfo" | "I" | "\\set_split_freq"
        | "X" | "\\set_split_mode" => RigctldReply {
            response: format_ok(ext_label, &[]),
            ..Default::default()
        },
        "s" | "\\get_split_vfo" => RigctldReply {
            response: format_ok(ext_label, &["0".to_string(), "VFOA".to_string()]),
            ..Default::default()
        },
        "l" | "\\get_level" => {
            let lvl = parts.next().unwrap_or("STRENGTH").to_ascii_uppercase();
            let val = if lvl == "STRENGTH" {
                s_meter_to_db(st.s_meter).to_string()
            } else {
                "0".to_string()
            };
            RigctldReply {
                response: format_ok(ext_label, &[val]),
                ..Default::default()
            }
        }
        "\\chk_vfo" => RigctldReply {
            response: format_ok(ext_label, &["0".to_string()]),
            ..Default::default()
        },
        "\\get_powerstat" => RigctldReply {
            response: format_ok(ext_label, &["1".to_string()]),
            ..Default::default()
        },
        "b" | "\\send_morse" => {
            let text = parts.collect::<Vec<_>>().join(" ").trim().to_string();
            RigctldReply {
                response: format_ok(ext_label, &[]),
                morse_text: if text.is_empty() { None } else { Some(text) },
                ..Default::default()
            }
        }
        "\\stop_morse" => RigctldReply {
            response: format_ok(ext_label, &[]),
            stop_morse: true,
            ..Default::default()
        },
        "\\dump_state" => {
            let mut resp = String::new();
            // Minimal Hamlib rigctld protocol v1 dump accepted by WSJT-X 2.6/2.7+, JTDX, FLDigi
            resp.push_str("1\n");
            resp.push_str("2\n"); // model = NET rigctl
            resp.push_str("0\n"); // region
            resp.push_str("150000.000000 470000000.000000 0x1ff -1 -1 0x10000003 0xf\n");
            resp.push_str("0 0 0 0 0 0 0\n");
            resp.push_str("1800000.000000 450000000.000000 0x1ff 5000 100000 0x10000003 0xf\n");
            resp.push_str("0 0 0 0 0 0 0\n");
            resp.push_str("0x1ff 1\n"); // tuning steps
            resp.push_str("0 0\n");
            resp.push_str("0x1ff 2400\n"); // filters
            resp.push_str("0 0\n");
            resp.push_str("0\n0\n0\n0\n"); // max_rit, max_xit, max_ifshift, announces
            resp.push_str("0\n0\n0\n0\n0\n0\n"); // preamp, attenuator, has_get_func..has_set_parm
            resp.push_str("0x0\n0x0\n0x0\n0x0\n0x0\n0x0\n");
            if ext_mode {
                resp.push_str("RPRT 0\n");
            }
            RigctldReply {
                response: resp,
                ..Default::default()
            }
        }
        "\\dump_caps" => RigctldReply {
            response: "Caps dump for NRL Pulse rigctld\nModel name:\tNRL Pulse Bridge\nRPRT 0\n"
                .to_string(),
            ..Default::default()
        },
        _ => RigctldReply {
            response: "RPRT 0\n".to_string(),
            ..Default::default()
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civ_bcd_encoding_matches_icom_spec() {
        // 14.074.000 Hz -> 00 40 07 14 00
        assert_eq!(encode_civ_freq_bcd(14_074_000), [0x00, 0x40, 0x07, 0x14, 0x00]);
        // 438.500.000 Hz -> 00 00 50 38 04
        assert_eq!(encode_civ_freq_bcd(438_500_000), [0x00, 0x00, 0x50, 0x38, 0x04]);
    }

    #[test]
    fn rigctld_commands_freq_mode_ptt_and_extended_prefix() {
        let mut st = RigctldSharedState::default();
        let r = handle_rigctld_line(&mut st, "F 7074000");
        assert_eq!(r.response, "RPRT 0\n");
        assert_eq!(st.frequency_hz, 7_074_000);
        assert_eq!(
            r.cat_bytes.unwrap(),
            vec![0xFE, 0xFE, 0x94, 0xE0, 0x05, 0x00, 0x40, 0x07, 0x07, 0x00, 0xFD]
        );

        let r2 = handle_rigctld_line(&mut st, "+f");
        assert!(r2.response.contains("7074000"));
        assert!(r2.response.ends_with("RPRT 0\n"));

        let r3 = handle_rigctld_line(&mut st, "M PKTUSB 2400");
        assert_eq!(r3.response, "RPRT 0\n");
        assert_eq!(st.mode, "PKTUSB");
        assert!(r3.cat_bytes.unwrap().len() > 7); // mode + data mode frame

        let r4 = handle_rigctld_line(&mut st, "T 1");
        assert_eq!(r4.ptt_action, Some(true));
        assert!(st.ptt);
        assert_eq!(
            r4.cat_bytes.unwrap(),
            vec![0xFE, 0xFE, 0x94, 0xE0, 0x1C, 0x00, 0x01, 0xFD]
        );

        let r5 = handle_rigctld_line(&mut st, "t");
        assert_eq!(r5.response, "1\n");
    }

    #[test]
    fn rigctld_dump_state_and_chk_vfo_valid() {
        let mut st = RigctldSharedState::default();
        assert_eq!(handle_rigctld_line(&mut st, "\\chk_vfo").response, "0\n");
        assert_eq!(handle_rigctld_line(&mut st, "\\get_powerstat").response, "1\n");
        let dump = handle_rigctld_line(&mut st, "\\dump_state").response;
        assert!(dump.starts_with("1\n"));
        assert!(dump.contains("150000.000000"));
    }

    #[test]
    fn rigctld_send_and_stop_morse() {
        let mut st = RigctldSharedState::default();
        let r = handle_rigctld_line(&mut st, "b CQ DE BH4RPN");
        assert_eq!(r.response, "RPRT 0\n");
        assert_eq!(r.morse_text, Some("CQ DE BH4RPN".to_string()));
        let r2 = handle_rigctld_line(&mut st, "\\stop_morse");
        assert_eq!(r2.response, "RPRT 0\n");
        assert!(r2.stop_morse);
    }
}
