//! Built-in Hamlib `rotctld`-compatible TCP server (`127.0.0.1:4533`),
//! Yaesu GS-232B command encoder/parser, Maidenhead grid great-circle bearing
//! calculator, and generic local TCP-to-NRL-subchannel port proxy.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, watch, RwLock};

use crate::models::{RotatorSnapshot, SubChProxySnapshot};

pub type SubChTxCallback = Arc<dyn Fn(u8, Vec<u8>) + Send + Sync>;

// ─────────────────────────────────────────────────────────────────────────────
// GS-232B Protocol Helpers
// ─────────────────────────────────────────────────────────────────────────────

pub fn gs232b_cmd_poll() -> Vec<u8> {
    b"C2\r".to_vec()
}

pub fn gs232b_cmd_stop() -> Vec<u8> {
    b"S\r".to_vec()
}

pub fn gs232b_cmd_speed(speed: u8) -> Vec<u8> {
    let s = speed.clamp(1, 4);
    format!("X{s}\r").into_bytes()
}

pub fn gs232b_cmd_set_az(az_deg: f32) -> Vec<u8> {
    let az = az_deg.rem_euclid(360.0).round() as i32;
    let az = if az >= 360 { 0 } else { az };
    format!("M{az:03}\r").into_bytes()
}

pub fn gs232b_cmd_set_az_el(az_deg: f32, el_deg: f32) -> Vec<u8> {
    let az = az_deg.rem_euclid(360.0).round() as i32;
    let az = if az >= 360 { 0 } else { az };
    let el = el_deg.clamp(0.0, 180.0).round() as i32;
    format!("W{az:03} {el:03}\r").into_bytes()
}

pub fn gs232b_cmd_move(dir: i32) -> Vec<u8> {
    // Hamlib direction bitmask: 2=UP, 4=DOWN, 8=LEFT(CCW), 16=RIGHT(CW)
    match dir {
        2 => b"U\r".to_vec(),
        4 => b"D\r".to_vec(),
        8 => b"L\r".to_vec(),
        16 => b"R\r".to_vec(),
        _ => b"S\r".to_vec(),
    }
}

/// Parse a GS-232A/B position line, returning `(az, optional_el)`.
/// Handles: `AZ=180 EL=045`, `AZ=180`, `+0180+0045`, `+0180`.
pub fn parse_gs232b_position(line: &str) -> Option<(f32, Option<f32>)> {
    let s = line.trim().trim_end_matches(['\r', '\n']);
    if s.is_empty() {
        return None;
    }
    let upper = s.to_ascii_uppercase();
    if let Some(az_idx) = upper.find("AZ=") {
        let rest = &upper[az_idx + 3..];
        let az_str: String = rest
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == '.' || *c == '-')
            .collect();
        let az = az_str.parse::<f32>().ok()?.rem_euclid(360.0);
        let el = upper.find("EL=").and_then(|el_idx| {
            let erest = &upper[el_idx + 3..];
            let el_str: String = erest
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == '.' || *c == '-')
                .collect();
            el_str.parse::<f32>().ok().map(|v| v.clamp(0.0, 180.0))
        });
        return Some((az, el));
    }
    // Yaesu GS-232A format: "+0180+0045" or "+0180"
    if s.starts_with('+') && s.len() >= 5 {
        let az = s[1..5].parse::<f32>().ok()?.rem_euclid(360.0);
        let el = if s.len() >= 10 && &s[5..6] == "+" {
            s[6..10].parse::<f32>().ok().map(|v| v.clamp(0.0, 180.0))
        } else {
            None
        };
        return Some((az, el));
    }
    None
}

// ─────────────────────────────────────────────────────────────────────────────
// Maidenhead Grid Locator -> Great-Circle Bearing & Distance
// ─────────────────────────────────────────────────────────────────────────────

pub fn grid_to_latlon(grid: &str) -> Option<(f64, f64)> {
    let g = grid.trim().to_ascii_uppercase();
    let b = g.as_bytes();
    if b.len() < 4 {
        return None;
    }
    if !(b'A'..=b'R').contains(&b[0]) || !(b'A'..=b'R').contains(&b[1]) {
        return None;
    }
    if !b[2].is_ascii_digit() || !b[3].is_ascii_digit() {
        return None;
    }
    let mut lon = (b[0] - b'A') as f64 * 20.0 - 180.0 + (b[2] - b'0') as f64 * 2.0;
    let mut lat = (b[1] - b'A') as f64 * 10.0 - 90.0 + (b[3] - b'0') as f64 * 1.0;
    if b.len() >= 6 && (b'A'..=b'X').contains(&b[4]) && (b'A'..=b'X').contains(&b[5]) {
        lon += (b[4] - b'A') as f64 * (2.0 / 24.0) + (1.0 / 24.0);
        lat += (b[5] - b'A') as f64 * (1.0 / 24.0) + (0.5 / 24.0);
    } else {
        lon += 1.0;
        lat += 0.5;
    }
    Some((lat, lon))
}

pub fn grid_to_bearing_km(from_grid: &str, to_grid: &str) -> Option<(f32, f32)> {
    let (lat1_d, lon1_d) = grid_to_latlon(from_grid)?;
    let (lat2_d, lon2_d) = grid_to_latlon(to_grid)?;
    let lat1 = lat1_d.to_radians();
    let lat2 = lat2_d.to_radians();
    let dlon = (lon2_d - lon1_d).to_radians();
    let y = dlon.sin() * lat2.cos();
    let x = lat1.cos() * lat2.sin() - lat1.sin() * lat2.cos() * dlon.cos();
    let brg = y.atan2(x).to_degrees().rem_euclid(360.0) as f32;
    let sin_dlat = ((lat2 - lat1) / 2.0).sin();
    let sin_dlon = (dlon / 2.0).sin();
    let a = sin_dlat * sin_dlat + lat1.cos() * lat2.cos() * sin_dlon * sin_dlon;
    let c = 2.0 * a.sqrt().atan2((1.0 - a).max(0.0).sqrt());
    let km = (6371.0 * c) as f32;
    Some((brg, km))
}

// ─────────────────────────────────────────────────────────────────────────────
// Rotctld Server + GS-232B State
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Clone, Debug)]
struct RotatorShared {
    bind_addr: String,
    port: u16,
    transport: String,
    sub_channel: u8,
    direct_host: String,
    direct_port: u16,
    az_deg: f32,
    el_deg: f32,
    target_az: f32,
    target_el: f32,
    moving: bool,
    speed: u8,
    last_reply: String,
    last_error: String,
    rx_line_buf: String,
}

impl Default for RotatorShared {
    fn default() -> Self {
        Self {
            bind_addr: "127.0.0.1".into(),
            port: 4533,
            transport: "nrl".into(),
            sub_channel: 1,
            direct_host: String::new(),
            direct_port: 4001,
            az_deg: 0.0,
            el_deg: 0.0,
            target_az: 0.0,
            target_el: 0.0,
            moving: false,
            speed: 2,
            last_reply: String::new(),
            last_error: String::new(),
            rx_line_buf: String::new(),
        }
    }
}

#[derive(Clone)]
pub struct RotctldCallbacks {
    pub on_nrl_tx: SubChTxCallback,
    pub on_state_changed: Arc<dyn Fn(RotatorSnapshot) + Send + Sync>,
}

#[derive(Clone)]
pub struct RotctldServer {
    running: Arc<AtomicBool>,
    client_count: Arc<AtomicU32>,
    shared: Arc<RwLock<RotatorShared>>,
    direct_tx: Arc<RwLock<Option<mpsc::UnboundedSender<Vec<u8>>>>>,
    callbacks: Arc<RwLock<Option<RotctldCallbacks>>>,
    stop_tx: Arc<RwLock<Option<watch::Sender<bool>>>>,
}

impl Default for RotctldServer {
    fn default() -> Self {
        Self::new()
    }
}

impl RotctldServer {
    pub fn new() -> Self {
        Self {
            running: Arc::new(AtomicBool::new(false)),
            client_count: Arc::new(AtomicU32::new(0)),
            shared: Arc::new(RwLock::new(RotatorShared::default())),
            direct_tx: Arc::new(RwLock::new(None)),
            callbacks: Arc::new(RwLock::new(None)),
            stop_tx: Arc::new(RwLock::new(None)),
        }
    }

    pub async fn snapshot(&self) -> RotatorSnapshot {
        let s = self.shared.read().await;
        RotatorSnapshot {
            running: self.running.load(Ordering::Relaxed),
            bind_addr: s.bind_addr.clone(),
            port: s.port,
            transport: s.transport.clone(),
            sub_channel: s.sub_channel,
            client_count: self.client_count.load(Ordering::Relaxed),
            az_deg: s.az_deg,
            el_deg: s.el_deg,
            target_az: s.target_az,
            target_el: s.target_el,
            moving: s.moving,
            speed: s.speed,
            last_reply: s.last_reply.clone(),
            last_error: s.last_error.clone(),
        }
    }

    pub async fn sub_channel(&self) -> Option<u8> {
        let s = self.shared.read().await;
        if s.transport == "nrl" {
            Some(s.sub_channel)
        } else {
            None
        }
    }

    pub async fn set_callbacks(&self, callbacks: RotctldCallbacks) {
        *self.callbacks.write().await = Some(callbacks);
    }

    pub async fn configure_target(
        &self,
        transport: String,
        sub_channel: u8,
        direct_host: String,
        direct_port: u16,
        speed: u8,
    ) {
        let mut s = self.shared.write().await;
        s.transport = if transport == "tcp" {
            "tcp".into()
        } else {
            "nrl".into()
        };
        s.sub_channel = sub_channel.clamp(1, 249);
        s.direct_host = direct_host;
        s.direct_port = direct_port;
        s.speed = speed.clamp(1, 4);
    }

    pub async fn send_gs232b(&self, bytes: Vec<u8>) {
        let (transport, sub_ch) = {
            let s = self.shared.read().await;
            (s.transport.clone(), s.sub_channel)
        };
        if transport == "tcp" {
            let tx = self.direct_tx.read().await.clone();
            if let Some(tx) = tx {
                let _ = tx.send(bytes);
            }
        } else if let Some(cb) = self.callbacks.read().await.as_ref() {
            (cb.on_nrl_tx)(sub_ch, bytes);
        }
    }

    pub async fn goto(&self, az: f32, el: Option<f32>) {
        let az_norm = az.rem_euclid(360.0);
        let cmd = match el {
            Some(e) => {
                let e_norm = e.clamp(0.0, 180.0);
                {
                    let mut s = self.shared.write().await;
                    s.target_az = az_norm;
                    s.target_el = e_norm;
                    s.moving = true;
                }
                gs232b_cmd_set_az_el(az_norm, e_norm)
            }
            None => {
                {
                    let mut s = self.shared.write().await;
                    s.target_az = az_norm;
                    s.moving = true;
                }
                gs232b_cmd_set_az(az_norm)
            }
        };
        self.send_gs232b(cmd).await;
        self.notify_changed().await;
    }

    pub async fn stop_motion(&self) {
        {
            let mut s = self.shared.write().await;
            s.moving = false;
        }
        self.send_gs232b(gs232b_cmd_stop()).await;
        self.notify_changed().await;
    }

    pub async fn set_speed(&self, speed: u8) {
        let sp = speed.clamp(1, 4);
        {
            let mut s = self.shared.write().await;
            s.speed = sp;
        }
        self.send_gs232b(gs232b_cmd_speed(sp)).await;
        self.notify_changed().await;
    }

    pub async fn poll_position(&self) {
        self.send_gs232b(gs232b_cmd_poll()).await;
    }

    pub async fn feed_rx_bytes(&self, data: &[u8]) {
        let text = String::from_utf8_lossy(data);
        let mut changed = false;
        {
            let mut s = self.shared.write().await;
            s.rx_line_buf.push_str(&text);
            if s.rx_line_buf.len() > 1024 {
                s.rx_line_buf.clear();
            }
            while let Some(pos) = s.rx_line_buf.find(['\r', '\n']) {
                let line = s.rx_line_buf[..pos].trim().to_string();
                s.rx_line_buf = s.rx_line_buf[pos + 1..].to_string();
                if line.is_empty() {
                    continue;
                }
                s.last_reply = line.clone();
                if let Some((az, el)) = parse_gs232b_position(&line) {
                    s.az_deg = az;
                    if let Some(e) = el {
                        s.el_deg = e;
                    }
                    let az_diff = ((s.target_az - az + 540.0).rem_euclid(360.0) - 180.0).abs();
                    if az_diff <= 2.0 {
                        s.moving = false;
                    }
                }
                changed = true;
            }
        }
        if changed {
            self.notify_changed().await;
        }
    }

    async fn notify_changed(&self) {
        let snap = self.snapshot().await;
        if let Some(cb) = self.callbacks.read().await.as_ref() {
            (cb.on_state_changed)(snap);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn start(
        &self,
        bind_addr: String,
        port: u16,
        transport: String,
        sub_channel: u8,
        direct_host: String,
        direct_port: u16,
        speed: u8,
        callbacks: RotctldCallbacks,
    ) -> Result<RotatorSnapshot, String> {
        self.stop().await;
        let bind_ip = if bind_addr.trim().is_empty() {
            "127.0.0.1".to_string()
        } else {
            bind_addr.trim().to_string()
        };
        let port = if port == 0 { 4533 } else { port };
        let addr = format!("{bind_ip}:{port}");
        let listener = TcpListener::bind(&addr)
            .await
            .map_err(|e| format!("绑定 rotctld 端口 {addr} 失败: {e}"))?;

        let (stop_tx, mut stop_rx) = watch::channel(false);
        *self.stop_tx.write().await = Some(stop_tx);
        *self.callbacks.write().await = Some(callbacks);
        {
            let mut s = self.shared.write().await;
            s.bind_addr = bind_ip;
            s.port = port;
            s.transport = if transport == "tcp" {
                "tcp".into()
            } else {
                "nrl".into()
            };
            s.sub_channel = sub_channel.clamp(1, 249);
            s.direct_host = direct_host.clone();
            s.direct_port = direct_port;
            s.speed = speed.clamp(1, 4);
            s.last_error.clear();
        }
        self.client_count.store(0, Ordering::Relaxed);
        self.running.store(true, Ordering::Relaxed);

        // Optional direct LAN TCP client task when transport == "tcp"
        if transport == "tcp" && !direct_host.trim().is_empty() && direct_port > 0 {
            let (d_tx, mut d_rx) = mpsc::unbounded_channel::<Vec<u8>>();
            *self.direct_tx.write().await = Some(d_tx);
            let me = self.clone();
            let mut d_stop = stop_rx.clone();
            let target = format!("{}:{}", direct_host.trim(), direct_port);
            tokio::spawn(async move {
                loop {
                    if *d_stop.borrow() {
                        break;
                    }
                    match TcpStream::connect(&target).await {
                        Ok(stream) => {
                            let (mut r, mut w) = stream.into_split();
                            let mut buf = [0u8; 256];
                            loop {
                                tokio::select! {
                                    c = d_stop.changed() => {
                                        if c.is_err() || *d_stop.borrow() { return; }
                                    }
                                    out = d_rx.recv() => {
                                        let Some(bytes) = out else { return; };
                                        if w.write_all(&bytes).await.is_err() { break; }
                                    }
                                    got = r.read(&mut buf) => {
                                        match got {
                                            Ok(0) | Err(_) => break,
                                            Ok(n) => me.feed_rx_bytes(&buf[..n]).await,
                                        }
                                    }
                                }
                            }
                        }
                        Err(e) => {
                            {
                                let mut s = me.shared.write().await;
                                s.last_error = format!("直连旋转器 {target} 失败: {e}");
                            }
                            me.notify_changed().await;
                        }
                    }
                    tokio::select! {
                        c = d_stop.changed() => {
                            if c.is_err() || *d_stop.borrow() { break; }
                        }
                        _ = tokio::time::sleep(Duration::from_secs(3)) => {}
                    }
                }
            });
        } else {
            *self.direct_tx.write().await = None;
        }

        // Periodic C2 position poll task
        let me_poll = self.clone();
        let mut poll_stop = stop_rx.clone();
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(Duration::from_millis(1500));
            loop {
                tokio::select! {
                    c = poll_stop.changed() => {
                        if c.is_err() || *poll_stop.borrow() { break; }
                    }
                    _ = ticker.tick() => {
                        if me_poll.client_count.load(Ordering::Relaxed) > 0
                            || me_poll.shared.read().await.moving
                        {
                            me_poll.poll_position().await;
                        }
                    }
                }
            }
        });

        let me_srv = self.clone();
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    c = stop_rx.changed() => {
                        if c.is_err() || *stop_rx.borrow() { break; }
                    }
                    accept = listener.accept() => {
                        match accept {
                            Ok((stream, _peer)) => {
                                me_srv.client_count.fetch_add(1, Ordering::Relaxed);
                                me_srv.notify_changed().await;
                                let me_c = me_srv.clone();
                                let c_stop = stop_rx.clone();
                                tokio::spawn(async move {
                                    handle_rotctld_client(stream, me_c.clone(), c_stop).await;
                                    me_c.client_count.fetch_sub(1, Ordering::Relaxed);
                                    me_c.notify_changed().await;
                                });
                            }
                            Err(e) => {
                                let mut s = me_srv.shared.write().await;
                                s.last_error = format!("rotctld accept 失败: {e}");
                                break;
                            }
                        }
                    }
                }
            }
            me_srv.running.store(false, Ordering::Relaxed);
            me_srv.client_count.store(0, Ordering::Relaxed);
            me_srv.notify_changed().await;
        });

        let snap = self.snapshot().await;
        self.notify_changed().await;
        Ok(snap)
    }

    pub async fn stop(&self) -> RotatorSnapshot {
        self.running.store(false, Ordering::Relaxed);
        if let Some(tx) = self.stop_tx.write().await.take() {
            let _ = tx.send(true);
        }
        *self.direct_tx.write().await = None;
        self.client_count.store(0, Ordering::Relaxed);
        let snap = self.snapshot().await;
        self.notify_changed().await;
        snap
    }
}

pub fn handle_rotctld_line(raw: &str, az: f32, el: f32) -> (String, bool, Option<Vec<u8>>, Option<(f32, f32)>) {
    let line = raw.trim();
    if line.is_empty() {
        return (String::new(), false, None, None);
    }
    let (extended, body) = if let Some(rest) = line.strip_prefix('+') {
        (true, rest.trim())
    } else {
        (false, line)
    };
    let mut parts = body.split_whitespace();
    let Some(cmd) = parts.next() else {
        return (String::new(), false, None, None);
    };
    let args: Vec<&str> = parts.collect();
    let wrap = |ok_body: String, label: &str| {
        if extended {
            format!("{label}:\n{ok_body}RPRT 0\n")
        } else {
            ok_body
        }
    };

    match cmd {
        "q" | "Q" => (String::new(), true, None, None),
        "\\dump_state" | "\\dump_caps" => {
            let dump = "1\n603\n2\n0.0\n360.0\n0.0\n180.0\n";
            (dump.to_string(), false, None, None)
        }
        "_" | "\\get_info" => (wrap("NRL Pulse GS-232B Rotator\n".into(), "get_info"), false, None, None),
        "p" | "\\get_pos" => {
            let out = format!("{az:.2}\n{el:.2}\n");
            let resp = if extended {
                format!("get_pos:\nAzimuth: {az:.2}\nElevation: {el:.2}\nRPRT 0\n")
            } else {
                out
            };
            (resp, false, None, None)
        }
        "P" | "\\set_pos" => {
            if args.len() >= 2 {
                if let (Ok(naz), Ok(nel)) = (args[0].parse::<f32>(), args[1].parse::<f32>()) {
                    let az_n = naz.rem_euclid(360.0);
                    let el_n = nel.clamp(0.0, 180.0);
                    let resp = if extended {
                        format!("set_pos: {az_n:.2} {el_n:.2}\nRPRT 0\n")
                    } else {
                        "RPRT 0\n".to_string()
                    };
                    return (resp, false, Some(gs232b_cmd_set_az_el(az_n, el_n)), Some((az_n, el_n)));
                }
            }
            ("RPRT -1\n".to_string(), false, None, None)
        }
        "S" | "\\stop" => (
            if extended { "stop:\nRPRT 0\n".into() } else { "RPRT 0\n".into() },
            false,
            Some(gs232b_cmd_stop()),
            None,
        ),
        "K" | "\\park" => (
            if extended { "park:\nRPRT 0\n".into() } else { "RPRT 0\n".into() },
            false,
            Some(gs232b_cmd_set_az_el(0.0, 0.0)),
            Some((0.0, 0.0)),
        ),
        "R" | "\\reset" => (
            if extended { "reset:\nRPRT 0\n".into() } else { "RPRT 0\n".into() },
            false,
            Some(gs232b_cmd_set_az_el(0.0, 0.0)),
            Some((0.0, 0.0)),
        ),
        "M" | "\\move" => {
            let dir = args.first().and_then(|s| s.parse::<i32>().ok()).unwrap_or(0);
            (
                if extended { "move:\nRPRT 0\n".into() } else { "RPRT 0\n".into() },
                false,
                Some(gs232b_cmd_move(dir)),
                None,
            )
        }
        _ => ("RPRT 0\n".to_string(), false, None, None),
    }
}

async fn handle_rotctld_client(
    stream: TcpStream,
    server: RotctldServer,
    mut stop_rx: watch::Receiver<bool>,
) {
    let (r, mut w) = stream.into_split();
    let mut reader = BufReader::new(r);
    let mut line = String::new();
    loop {
        line.clear();
        tokio::select! {
            c = stop_rx.changed() => {
                if c.is_err() || *stop_rx.borrow() { break; }
            }
            got = reader.read_line(&mut line) => {
                match got {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        let (az, el) = {
                            let s = server.shared.read().await;
                            (s.az_deg, s.el_deg)
                        };
                        let (resp, close, cmd_bytes, new_target) = handle_rotctld_line(&line, az, el);
                        if let Some((taz, tel)) = new_target {
                            let mut s = server.shared.write().await;
                            s.target_az = taz;
                            s.target_el = tel;
                            s.moving = true;
                        }
                        if let Some(bytes) = cmd_bytes {
                            server.send_gs232b(bytes).await;
                        }
                        if !resp.is_empty() && w.write_all(resp.as_bytes()).await.is_err() {
                            break;
                        }
                        if close {
                            break;
                        }
                    }
                }
            }
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Generic Local TCP <-> NRL Sub-Channel Transparent Proxy
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Clone)]
pub struct SubChannelTcpProxy {
    running: Arc<AtomicBool>,
    bind_addr: Arc<RwLock<String>>,
    local_port: Arc<AtomicU32>,
    sub_channel: Arc<AtomicU32>,
    client_count: Arc<AtomicU32>,
    rx_bytes: Arc<AtomicU64>,
    tx_bytes: Arc<AtomicU64>,
    last_error: Arc<RwLock<String>>,
    downlink_tx: Arc<RwLock<Option<mpsc::UnboundedSender<Vec<u8>>>>>,
    stop_tx: Arc<RwLock<Option<watch::Sender<bool>>>>,
}

impl Default for SubChannelTcpProxy {
    fn default() -> Self {
        Self::new()
    }
}

impl SubChannelTcpProxy {
    pub fn new() -> Self {
        Self {
            running: Arc::new(AtomicBool::new(false)),
            bind_addr: Arc::new(RwLock::new("127.0.0.1".into())),
            local_port: Arc::new(AtomicU32::new(4002)),
            sub_channel: Arc::new(AtomicU32::new(2)),
            client_count: Arc::new(AtomicU32::new(0)),
            rx_bytes: Arc::new(AtomicU64::new(0)),
            tx_bytes: Arc::new(AtomicU64::new(0)),
            last_error: Arc::new(RwLock::new(String::new())),
            downlink_tx: Arc::new(RwLock::new(None)),
            stop_tx: Arc::new(RwLock::new(None)),
        }
    }

    pub fn active_sub_channel(&self) -> Option<u8> {
        if self.running.load(Ordering::Relaxed) {
            Some(self.sub_channel.load(Ordering::Relaxed) as u8)
        } else {
            None
        }
    }

    pub async fn snapshot(&self) -> SubChProxySnapshot {
        SubChProxySnapshot {
            running: self.running.load(Ordering::Relaxed),
            bind_addr: self.bind_addr.read().await.clone(),
            local_port: self.local_port.load(Ordering::Relaxed) as u16,
            sub_channel: self.sub_channel.load(Ordering::Relaxed) as u8,
            client_count: self.client_count.load(Ordering::Relaxed),
            rx_bytes: self.rx_bytes.load(Ordering::Relaxed),
            tx_bytes: self.tx_bytes.load(Ordering::Relaxed),
            last_error: self.last_error.read().await.clone(),
        }
    }

    pub async fn push_downlink(&self, data: &[u8]) {
        if data.is_empty() || !self.running.load(Ordering::Relaxed) {
            return;
        }
        self.rx_bytes.fetch_add(data.len() as u64, Ordering::Relaxed);
        if let Some(tx) = self.downlink_tx.read().await.as_ref() {
            let _ = tx.send(data.to_vec());
        }
    }

    pub async fn start(
        &self,
        bind_addr: String,
        local_port: u16,
        sub_channel: u8,
        on_uplink: SubChTxCallback,
    ) -> Result<SubChProxySnapshot, String> {
        self.stop().await;
        let bind_ip = if bind_addr.trim().is_empty() {
            "127.0.0.1".to_string()
        } else {
            bind_addr.trim().to_string()
        };
        let port = if local_port == 0 { 4002 } else { local_port };
        let ch = sub_channel.clamp(1, 249);
        let addr = format!("{bind_ip}:{port}");
        let listener = TcpListener::bind(&addr)
            .await
            .map_err(|e| format!("绑定本地 TCP 映射 {addr} 失败: {e}"))?;

        let (stop_tx, mut stop_rx) = watch::channel(false);
        let (dl_tx, mut dl_rx) = mpsc::unbounded_channel::<Vec<u8>>();
        *self.bind_addr.write().await = bind_ip;
        self.local_port.store(port as u32, Ordering::Relaxed);
        self.sub_channel.store(ch as u32, Ordering::Relaxed);
        self.client_count.store(0, Ordering::Relaxed);
        self.rx_bytes.store(0, Ordering::Relaxed);
        self.tx_bytes.store(0, Ordering::Relaxed);
        self.last_error.write().await.clear();
        *self.downlink_tx.write().await = Some(dl_tx);
        *self.stop_tx.write().await = Some(stop_tx);
        self.running.store(true, Ordering::Relaxed);

        let clients: Arc<RwLock<Vec<mpsc::UnboundedSender<Vec<u8>>>>> =
            Arc::new(RwLock::new(Vec::new()));
        let clients_out = clients.clone();
        let mut out_stop = stop_rx.clone();
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    c = out_stop.changed() => {
                        if c.is_err() || *out_stop.borrow() { break; }
                    }
                    msg = dl_rx.recv() => {
                        let Some(data) = msg else { break; };
                        let mut list = clients_out.write().await;
                        list.retain(|tx| tx.send(data.clone()).is_ok());
                    }
                }
            }
        });

        let running = self.running.clone();
        let cnt = self.client_count.clone();
        let tx_bytes = self.tx_bytes.clone();
        let last_err = self.last_error.clone();
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    c = stop_rx.changed() => {
                        if c.is_err() || *stop_rx.borrow() { break; }
                    }
                    accept = listener.accept() => {
                        match accept {
                            Ok((stream, _peer)) => {
                                let (c_tx, mut c_rx) = mpsc::unbounded_channel();
                                clients.write().await.push(c_tx);
                                cnt.fetch_add(1, Ordering::Relaxed);
                                let up = on_uplink.clone();
                                let tx_b = tx_bytes.clone();
                                let cnt_c = cnt.clone();
                                let mut c_stop = stop_rx.clone();
                                tokio::spawn(async move {
                                    let (mut r, mut w) = stream.into_split();
                                    let mut buf = [0u8; 512];
                                    loop {
                                        tokio::select! {
                                            cc = c_stop.changed() => {
                                                if cc.is_err() || *c_stop.borrow() { break; }
                                            }
                                            out = c_rx.recv() => {
                                                let Some(d) = out else { break; };
                                                if w.write_all(&d).await.is_err() { break; }
                                            }
                                            got = r.read(&mut buf) => {
                                                match got {
                                                    Ok(0) | Err(_) => break,
                                                    Ok(n) => {
                                                        tx_b.fetch_add(n as u64, Ordering::Relaxed);
                                                        (up)(ch, buf[..n].to_vec());
                                                    }
                                                }
                                            }
                                        }
                                    }
                                    cnt_c.fetch_sub(1, Ordering::Relaxed);
                                });
                            }
                            Err(e) => {
                                *last_err.write().await = format!("proxy accept: {e}");
                                break;
                            }
                        }
                    }
                }
            }
            running.store(false, Ordering::Relaxed);
            cnt.store(0, Ordering::Relaxed);
        });

        Ok(self.snapshot().await)
    }

    pub async fn stop(&self) -> SubChProxySnapshot {
        self.running.store(false, Ordering::Relaxed);
        if let Some(tx) = self.stop_tx.write().await.take() {
            let _ = tx.send(true);
        }
        *self.downlink_tx.write().await = None;
        self.client_count.store(0, Ordering::Relaxed);
        self.snapshot().await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gs232b_parse_and_encode() {
        assert_eq!(parse_gs232b_position("AZ=180 EL=045\r\n"), Some((180.0, Some(45.0))));
        assert_eq!(parse_gs232b_position("AZ=359"), Some((359.0, None)));
        assert_eq!(parse_gs232b_position("+0120+0030"), Some((120.0, Some(30.0))));
        assert_eq!(gs232b_cmd_set_az(45.2), b"M045\r");
        assert_eq!(gs232b_cmd_set_az_el(270.0, 15.0), b"W270 015\r");
        assert_eq!(gs232b_cmd_speed(9), b"X4\r");
        assert_eq!(gs232b_cmd_stop(), b"S\r");
    }

    #[test]
    fn rotctld_commands_work() {
        let (r, close, _, _) = handle_rotctld_line("p", 123.5, 45.0);
        assert!(!close);
        assert_eq!(r, "123.50\n45.00\n");

        let (r_ext, _, _, _) = handle_rotctld_line("+p", 10.0, 20.0);
        assert!(r_ext.contains("Azimuth: 10.00"));
        assert!(r_ext.contains("RPRT 0"));

        let (r_set, _, cmd, tgt) = handle_rotctld_line("P 180 30", 0.0, 0.0);
        assert_eq!(r_set, "RPRT 0\n");
        assert_eq!(cmd, Some(b"W180 030\r".to_vec()));
        assert_eq!(tgt, Some((180.0, 30.0)));

        let (r_dump, _, _, _) = handle_rotctld_line("\\dump_state", 0.0, 0.0);
        assert!(r_dump.contains("360.0"));
    }

    #[test]
    fn grid_bearing_calculation_is_reasonable() {
        // Shanghai (PM01) -> Tokyo (PM95) is roughly ENE (~60-75 deg) and ~1700-1850 km
        let (brg, km) = grid_to_bearing_km("PM01", "PM95").expect("bearing");
        assert!((55.0..=85.0).contains(&brg), "brg={brg}");
        assert!((1600.0..=1950.0).contains(&km), "km={km}");
    }
}
