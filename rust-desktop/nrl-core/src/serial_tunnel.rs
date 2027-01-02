use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, watch, RwLock};

use crate::config::SerialTunnelConfig;
use crate::models::{Com0ComPair, SerialTunnelSnapshot};
use crate::nrl::{NRL_CTRL_CTS, NRL_CTRL_DCD, NRL_CTRL_DSR, NRL_CTRL_RI, NRL_CTRL_VALID};

pub type CtrlLinesCallback = Arc<dyn Fn(bool, bool) + Send + Sync>;

#[derive(Clone)]
pub struct SerialTunnel {
    running: Arc<AtomicBool>,
    write_tx: Arc<RwLock<Option<mpsc::UnboundedSender<Vec<u8>>>>>,
    modem_tx: Arc<RwLock<Option<mpsc::UnboundedSender<u8>>>>,
    stop_tx: Arc<RwLock<Option<watch::Sender<bool>>>>,
    snapshot: Arc<RwLock<SerialTunnelSnapshot>>,
    rx_bytes: Arc<AtomicU64>,
    tx_bytes: Arc<AtomicU64>,
    client_count: Arc<AtomicU32>,
}

impl Default for SerialTunnel {
    fn default() -> Self {
        Self::new()
    }
}

impl SerialTunnel {
    pub fn new() -> Self {
        Self {
            running: Arc::new(AtomicBool::new(false)),
            write_tx: Arc::new(RwLock::new(None)),
            modem_tx: Arc::new(RwLock::new(None)),
            stop_tx: Arc::new(RwLock::new(None)),
            snapshot: Arc::new(RwLock::new(SerialTunnelSnapshot {
                running: false,
                supported: true,
                mode: "physical".into(),
                port_name: default_port_name(),
                status: "stopped".into(),
                rx_bytes: 0,
                tx_bytes: 0,
                last_error: String::new(),
                endpoint_hint: String::new(),
                client_count: 0,
            })),
            rx_bytes: Arc::new(AtomicU64::new(0)),
            tx_bytes: Arc::new(AtomicU64::new(0)),
            client_count: Arc::new(AtomicU32::new(0)),
        }
    }

    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::Relaxed)
    }

    pub async fn snapshot(&self) -> SerialTunnelSnapshot {
        let mut snapshot = self.snapshot.read().await.clone();
        snapshot.rx_bytes = self.rx_bytes.load(Ordering::Relaxed);
        snapshot.tx_bytes = self.tx_bytes.load(Ordering::Relaxed);
        snapshot.running = self.running.load(Ordering::Relaxed);
        snapshot.client_count = self.client_count.load(Ordering::Relaxed);
        snapshot
    }

    pub async fn start(
        &self,
        config: SerialTunnelConfig,
        read_tx: mpsc::UnboundedSender<Vec<u8>>,
    ) -> Result<SerialTunnelSnapshot, String> {
        self.start_with_ptt(config, read_tx, None).await
    }

    pub async fn start_with_ptt(
        &self,
        config: SerialTunnelConfig,
        read_tx: mpsc::UnboundedSender<Vec<u8>>,
        ptt_tx: Option<mpsc::UnboundedSender<bool>>,
    ) -> Result<SerialTunnelSnapshot, String> {
        self.start_with_callbacks(config, read_tx, ptt_tx, None)
            .await
    }

    pub async fn start_with_callbacks(
        &self,
        config: SerialTunnelConfig,
        read_tx: mpsc::UnboundedSender<Vec<u8>>,
        ptt_tx: Option<mpsc::UnboundedSender<bool>>,
        on_ctrl_lines: Option<CtrlLinesCallback>,
    ) -> Result<SerialTunnelSnapshot, String> {
        self.stop().await;

        if config.mode == "physical" {
            validate_physical_serial(&config)?;
        }

        let (stop_tx, stop_rx) = watch::channel(false);
        let (write_tx, write_rx) = mpsc::unbounded_channel();
        let (modem_tx, modem_rx) = mpsc::unbounded_channel();

        // Pre-bind TCP listener so bind errors are returned synchronously to caller
        let tcp_listener = if config.mode == "tcp" {
            let bind_ip = if config.tcp_bind.trim().is_empty() {
                "127.0.0.1"
            } else {
                config.tcp_bind.trim()
            };
            let port = if config.tcp_port == 0 {
                6012
            } else {
                config.tcp_port
            };
            let addr = format!("{bind_ip}:{port}");
            Some(
                TcpListener::bind(&addr)
                    .await
                    .map_err(|e| format!("绑定 TCP 透传端口 {addr} 失败: {e}"))?,
            )
        } else {
            None
        };

        self.rx_bytes.store(0, Ordering::Relaxed);
        self.tx_bytes.store(0, Ordering::Relaxed);
        self.client_count.store(0, Ordering::Relaxed);
        self.running.store(true, Ordering::Relaxed);
        {
            let mut guard = self.write_tx.write().await;
            *guard = Some(write_tx);
        }
        {
            let mut guard = self.modem_tx.write().await;
            *guard = Some(modem_tx);
        }
        {
            let mut guard = self.stop_tx.write().await;
            *guard = Some(stop_tx);
        }
        {
            let mut snapshot = self.snapshot.write().await;
            snapshot.supported = true;
            snapshot.running = true;
            snapshot.mode = config.mode.clone();
            snapshot.port_name = if config.mode == "tcp" {
                format!("{}:{}", config.tcp_bind, config.tcp_port)
            } else if config.mode == "virtual" && cfg!(unix) {
                if config.virtual_symlink.trim().is_empty() {
                    "/tmp/nrl-com0".into()
                } else {
                    config.virtual_symlink.clone()
                }
            } else {
                config.port_name.clone()
            };
            snapshot.status = "starting".into();
            snapshot.last_error.clear();
            snapshot.endpoint_hint.clear();
            snapshot.rx_bytes = 0;
            snapshot.tx_bytes = 0;
            snapshot.client_count = 0;
        }

        if let Some(listener) = tcp_listener {
            self.spawn_tcp_worker(
                config,
                listener,
                read_tx,
                write_rx,
                modem_rx,
                ptt_tx,
                on_ctrl_lines,
                stop_rx,
            );
        } else {
            self.spawn_serial_worker(config, read_tx, write_rx);
        }
        Ok(self.snapshot().await)
    }

    /// Push downlink modem state (`ctrl_bits` from NRL Type 12 `packet[33]`)
    /// to connected RFC 2217 TCP clients via `NOTIFY-MODEMSTATE`.
    pub async fn push_modem_state(&self, ctrl_bits: u8) {
        if (ctrl_bits & NRL_CTRL_VALID) == 0 {
            return;
        }
        let guard = self.modem_tx.read().await;
        if let Some(tx) = guard.as_ref() {
            let _ = tx.send(ctrl_bits);
        }
    }

    pub async fn stop(&self) -> SerialTunnelSnapshot {
        self.running.store(false, Ordering::Relaxed);
        {
            let mut guard = self.write_tx.write().await;
            *guard = None;
        }
        if let Some(tx) = self.stop_tx.write().await.take() {
            let _ = tx.send(true);
        }
        self.client_count.store(0, Ordering::Relaxed);
        {
            let mut snapshot = self.snapshot.write().await;
            snapshot.running = false;
            snapshot.client_count = 0;
            if snapshot.status != "unsupported" {
                snapshot.status = "stopped".into();
            }
        }
        self.snapshot().await
    }

    pub async fn write(&self, data: &[u8]) -> Result<(), String> {
        let tx = self.write_tx.read().await.clone();
        let Some(tx) = tx else {
            return Err("串口透传未启动".into());
        };
        let size = data.len();
        tx.send(data.to_vec())
            .map_err(|_| "串口透传写入通道已关闭".to_string())?;
        self.tx_bytes.fetch_add(size as u64, Ordering::Relaxed);
        Ok(())
    }

    fn spawn_serial_worker(
        &self,
        config: SerialTunnelConfig,
        read_tx: mpsc::UnboundedSender<Vec<u8>>,
        write_rx: mpsc::UnboundedReceiver<Vec<u8>>,
    ) {
        let running = self.running.clone();
        let snapshot = self.snapshot.clone();
        let rx_bytes = self.rx_bytes.clone();
        let tx_bytes = self.tx_bytes.clone();
        let rt = tokio::runtime::Handle::current();
        tokio::task::spawn_blocking(move || {
            if config.mode == "virtual" {
                platform::run_virtual_serial(
                    rt, config, running, snapshot, rx_bytes, tx_bytes, read_tx, write_rx,
                );
            } else {
                run_physical_serial(
                    rt,
                    config,
                    running,
                    snapshot,
                    rx_bytes,
                    tx_bytes,
                    read_tx,
                    write_rx,
                    String::new(),
                );
            }
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn_tcp_worker(
        &self,
        config: SerialTunnelConfig,
        listener: TcpListener,
        read_tx: mpsc::UnboundedSender<Vec<u8>>,
        mut write_rx: mpsc::UnboundedReceiver<Vec<u8>>,
        mut modem_rx: mpsc::UnboundedReceiver<u8>,
        ptt_tx: Option<mpsc::UnboundedSender<bool>>,
        on_ctrl_lines: Option<CtrlLinesCallback>,
        mut stop_rx: watch::Receiver<bool>,
    ) {
        let running = self.running.clone();
        let snapshot = self.snapshot.clone();
        let rx_bytes = self.rx_bytes.clone();
        let client_count = self.client_count.clone();
        let clients: Arc<RwLock<Vec<mpsc::UnboundedSender<Vec<u8>>>>> =
            Arc::new(RwLock::new(Vec::new()));
        let rfc2217 = config.rfc2217;
        let rts_dtr_ptt = config.rts_dtr_ptt;
        let hint = format!(
            "{}:{} ({})",
            if config.tcp_bind.trim().is_empty() {
                "127.0.0.1"
            } else {
                config.tcp_bind.trim()
            },
            if config.tcp_port == 0 {
                6012
            } else {
                config.tcp_port
            },
            if rfc2217 { "RFC 2217" } else { "Raw TCP" }
        );

        tokio::spawn(async move {
            {
                let mut g = snapshot.write().await;
                g.running = true;
                g.status = "waiting".into();
                g.endpoint_hint = hint.clone();
                g.last_error.clear();
            }

            let clients_out = clients.clone();
            let mut stop_out = stop_rx.clone();
            tokio::spawn(async move {
                loop {
                    tokio::select! {
                        changed = stop_out.changed() => {
                            if changed.is_err() || *stop_out.borrow() {
                                break;
                            }
                        }
                        msg = write_rx.recv() => {
                            let Some(data) = msg else { break; };
                            if data.is_empty() {
                                continue;
                            }
                            let wire = if rfc2217 {
                                escape_iac_bytes(&data)
                            } else {
                                data
                            };
                            let mut list = clients_out.write().await;
                            list.retain(|tx| tx.send(wire.clone()).is_ok());
                        }
                        ctrl = modem_rx.recv() => {
                            let Some(bits) = ctrl else { continue; };
                            if !rfc2217 {
                                continue;
                            }
                            let frame = encode_rfc2217_modemstate(bits);
                            let mut list = clients_out.write().await;
                            list.retain(|tx| tx.send(frame.clone()).is_ok());
                        }
                    }
                }
            });

            loop {
                tokio::select! {
                    changed = stop_rx.changed() => {
                        if changed.is_err() || *stop_rx.borrow() {
                            break;
                        }
                    }
                    accept = listener.accept() => {
                        match accept {
                            Ok((stream, _peer)) => {
                                let (c_tx, c_rx) = mpsc::unbounded_channel();
                                clients.write().await.push(c_tx);
                                let cnt = client_count.fetch_add(1, Ordering::Relaxed) + 1;
                                {
                                    let mut g = snapshot.write().await;
                                    g.status = "connected".into();
                                    g.client_count = cnt;
                                }
                                let r_tx = read_tx.clone();
                                let p_tx = ptt_tx.clone();
                                let ctrl_cb = on_ctrl_lines.clone();
                                let rx_c = rx_bytes.clone();
                                let cnt_c = client_count.clone();
                                let snap_c = snapshot.clone();
                                let stop_c = stop_rx.clone();
                                tokio::spawn(async move {
                                    handle_tcp_client(
                                        stream, c_rx, r_tx, p_tx, ctrl_cb, rx_c, rfc2217, rts_dtr_ptt, stop_c,
                                    )
                                    .await;
                                    let left = cnt_c.fetch_sub(1, Ordering::Relaxed).saturating_sub(1);
                                    let mut g = snap_c.write().await;
                                    g.client_count = left;
                                    if g.running {
                                        g.status = if left > 0 { "connected".into() } else { "waiting".into() };
                                    }
                                });
                            }
                            Err(e) => {
                                let mut g = snapshot.write().await;
                                g.running = false;
                                g.status = "error".into();
                                g.last_error = format!("TCP accept 失败: {e}");
                                running.store(false, Ordering::Relaxed);
                                break;
                            }
                        }
                    }
                }
            }
            running.store(false, Ordering::Relaxed);
            client_count.store(0, Ordering::Relaxed);
            let mut g = snapshot.write().await;
            g.running = false;
            g.client_count = 0;
            if g.status != "error" {
                g.status = "stopped".into();
            }
        });
    }
}

#[allow(clippy::too_many_arguments)]
async fn handle_tcp_client(
    stream: TcpStream,
    mut out_rx: mpsc::UnboundedReceiver<Vec<u8>>,
    read_tx: mpsc::UnboundedSender<Vec<u8>>,
    ptt_tx: Option<mpsc::UnboundedSender<bool>>,
    on_ctrl_lines: Option<CtrlLinesCallback>,
    rx_bytes: Arc<AtomicU64>,
    rfc2217: bool,
    rts_dtr_ptt: bool,
    mut stop_rx: watch::Receiver<bool>,
) {
    let (mut reader, mut writer) = stream.into_split();
    if rfc2217 {
        // Advertise Telnet COM-PORT-OPTION (RFC 2217 = option 44)
        let handshake = [0xFF, 0xFB, 44, 0xFF, 0xFD, 44];
        if writer.write_all(&handshake).await.is_err() {
            return;
        }
    }
    let mut parser = Rfc2217Parser::new();
    let mut dtr_state = false;
    let mut rts_state = false;
    let mut buf = [0u8; 1024];
    loop {
        tokio::select! {
            changed = stop_rx.changed() => {
                if changed.is_err() || *stop_rx.borrow() {
                    break;
                }
            }
            outbound = out_rx.recv() => {
                let Some(data) = outbound else { break; };
                if writer.write_all(&data).await.is_err() {
                    break;
                }
            }
            read_res = reader.read(&mut buf) => {
                match read_res {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        let raw = &buf[..n];
                        if rfc2217 {
                            let parsed = parser.feed(raw);
                            if !parsed.reply.is_empty()
                                && writer.write_all(&parsed.reply).await.is_err()
                            {
                                break;
                            }
                            let mut line_changed = false;
                            if let Some(dtr) = parsed.dtr {
                                if dtr != dtr_state {
                                    dtr_state = dtr;
                                    line_changed = true;
                                }
                            }
                            if let Some(rts) = parsed.rts {
                                if rts != rts_state {
                                    rts_state = rts;
                                    line_changed = true;
                                }
                            }
                            if line_changed {
                                if let Some(cb) = &on_ctrl_lines {
                                    cb(dtr_state, rts_state);
                                }
                            }
                            if rts_dtr_ptt {
                                if let Some(ptt_on) = parsed.ptt_change {
                                    if let Some(tx) = &ptt_tx {
                                        let _ = tx.send(ptt_on);
                                    }
                                }
                            }
                            if !parsed.payload.is_empty() {
                                rx_bytes.fetch_add(parsed.payload.len() as u64, Ordering::Relaxed);
                                let _ = read_tx.send(parsed.payload);
                            }
                        } else {
                            rx_bytes.fetch_add(n as u64, Ordering::Relaxed);
                            let _ = read_tx.send(raw.to_vec());
                        }
                    }
                }
            }
        }
    }
    if dtr_state || rts_state {
        if let Some(cb) = &on_ctrl_lines {
            cb(false, false);
        }
    }
}

/// Encode RFC 2217 `NOTIFY-MODEMSTATE` (option 44, sub-option 107) from NRL Type 12 `ctrl_bits`.
pub fn encode_rfc2217_modemstate(ctrl_bits: u8) -> Vec<u8> {
    let mut ms: u8 = 0;
    if (ctrl_bits & NRL_CTRL_CTS) != 0 {
        ms |= 0x10;
    }
    if (ctrl_bits & NRL_CTRL_DSR) != 0 {
        ms |= 0x20;
    }
    if (ctrl_bits & NRL_CTRL_RI) != 0 {
        ms |= 0x40;
    }
    if (ctrl_bits & NRL_CTRL_DCD) != 0 {
        ms |= 0x80;
    }
    let mut out = Vec::with_capacity(8);
    out.extend_from_slice(&[0xFF, 250, 44, 107]);
    out.push(ms);
    if ms == 0xFF {
        out.push(0xFF);
    }
    out.extend_from_slice(&[0xFF, 240]);
    out
}

pub fn escape_iac_bytes(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + 8);
    for &b in data {
        out.push(b);
        if b == 0xFF {
            out.push(0xFF);
        }
    }
    out
}

#[derive(Default, Debug)]
pub struct Rfc2217ParseResult {
    pub payload: Vec<u8>,
    pub reply: Vec<u8>,
    pub ptt_change: Option<bool>,
    pub dtr: Option<bool>,
    pub rts: Option<bool>,
}

enum IacState {
    Normal,
    Iac,
    CmdSkip,
    SubNegotiate(Vec<u8>),
    SubIac(Vec<u8>),
}

pub struct Rfc2217Parser {
    state: IacState,
}

impl Default for Rfc2217Parser {
    fn default() -> Self {
        Self::new()
    }
}

impl Rfc2217Parser {
    pub fn new() -> Self {
        Self {
            state: IacState::Normal,
        }
    }

    pub fn feed(&mut self, input: &[u8]) -> Rfc2217ParseResult {
        let mut res = Rfc2217ParseResult::default();
        for &b in input {
            let state = std::mem::replace(&mut self.state, IacState::Normal);
            match state {
                IacState::Normal => {
                    if b == 0xFF {
                        self.state = IacState::Iac;
                    } else {
                        res.payload.push(b);
                    }
                }
                IacState::Iac => match b {
                    0xFF => res.payload.push(0xFF),
                    250 => self.state = IacState::SubNegotiate(Vec::new()), // SB
                    251..=254 => self.state = IacState::CmdSkip, // WILL/WONT/DO/DONT
                    _ => {}
                },
                IacState::CmdSkip => {
                    // ignore option code byte
                }
                IacState::SubNegotiate(mut buf) => {
                    if b == 0xFF {
                        self.state = IacState::SubIac(buf);
                    } else if buf.len() < 128 {
                        buf.push(b);
                        self.state = IacState::SubNegotiate(buf);
                    } else {
                        self.state = IacState::SubNegotiate(buf);
                    }
                }
                IacState::SubIac(mut buf) => {
                    if b == 0xFF {
                        if buf.len() < 128 {
                            buf.push(0xFF);
                        }
                        self.state = IacState::SubNegotiate(buf);
                    } else if b == 240 {
                        // SE: process subnegotiation
                        if buf.len() >= 2 && buf[0] == 44 {
                            let sub_opt = buf[1];
                            let data = &buf[2..];
                            // RFC 2217 SET-CONTROL (5): 8=DTR ON, 9=DTR OFF, 11=RTS ON, 12=RTS OFF
                            if sub_opt == 5 && !data.is_empty() {
                                match data[0] {
                                    8 => {
                                        res.dtr = Some(true);
                                        res.ptt_change = Some(true);
                                    }
                                    9 => {
                                        res.dtr = Some(false);
                                        res.ptt_change = Some(false);
                                    }
                                    11 => {
                                        res.rts = Some(true);
                                        res.ptt_change = Some(true);
                                    }
                                    12 => {
                                        res.rts = Some(false);
                                        res.ptt_change = Some(false);
                                    }
                                    _ => {}
                                }
                            }
                            if matches!(sub_opt, 1..=5) {
                                res.reply.extend_from_slice(&[0xFF, 250, 44, sub_opt + 100]);
                                res.reply.extend_from_slice(data);
                                res.reply.extend_from_slice(&[0xFF, 240]);
                            }
                        }
                    } else {
                        self.state = IacState::SubNegotiate(buf);
                    }
                }
            }
        }
        res
    }
}

pub fn available_port_names() -> Vec<String> {
    serialport::available_ports()
        .map(|ports| ports.into_iter().map(|port| port.port_name).collect())
        .unwrap_or_default()
}

pub fn detect_com0com_pairs() -> Vec<Com0ComPair> {
    #[cfg(target_os = "windows")]
    {
        use winreg::enums::HKEY_LOCAL_MACHINE;
        use winreg::RegKey;

        let mut pairs = Vec::new();
        let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
        if let Ok(params) = hklm.open_subkey(r"SYSTEM\CurrentControlSet\Services\com0com\Parameters")
        {
            for sub_name in params.enum_keys().flatten() {
                if !sub_name.to_ascii_lowercase().starts_with("cnc") {
                    continue;
                }
                let Ok(sub) = params.open_subkey(&sub_name) else {
                    continue;
                };
                let port_a: String = sub.get_value("PortName").unwrap_or_default();
                let _ = port_a;
            }
            // Group CNCA<n> / CNCB<n>
            let mut by_idx: BTreeMap<String, (Option<String>, Option<String>)> = BTreeMap::new();
            for sub_name in params.enum_keys().flatten() {
                let upper = sub_name.to_ascii_uppercase();
                let (is_a, idx) = if let Some(rest) = upper.strip_prefix("CNCA") {
                    (true, rest.to_string())
                } else if let Some(rest) = upper.strip_prefix("CNCB") {
                    (false, rest.to_string())
                } else {
                    continue;
                };
                let Ok(sub) = params.open_subkey(&sub_name) else {
                    continue;
                };
                let mut pname: String = sub.get_value("PortName").unwrap_or_default();
                if pname.trim().is_empty() || pname.eq_ignore_ascii_case("COM#") {
                    continue;
                }
                pname = pname.trim().to_ascii_uppercase();
                let entry = by_idx.entry(idx).or_insert((None, None));
                if is_a {
                    entry.0 = Some(pname);
                } else {
                    entry.1 = Some(pname);
                }
            }
            for (idx, (a, b)) in by_idx {
                if let (Some(port_a), Some(port_b)) = (a, b) {
                    pairs.push(Com0ComPair {
                        pair_id: format!("CNC{idx}"),
                        port_a,
                        port_b,
                    });
                }
            }
        }
        // Fallback: detect raw CNCA*/CNCB* port names if exposed directly
        if pairs.is_empty() {
            let names = available_port_names();
            let mut by_idx: BTreeMap<String, (Option<String>, Option<String>)> = BTreeMap::new();
            for n in names {
                let up = n.to_ascii_uppercase();
                if let Some(rest) = up.strip_prefix("CNCA") {
                    by_idx.entry(rest.to_string()).or_default().0 = Some(n);
                } else if let Some(rest) = up.strip_prefix("CNCB") {
                    by_idx.entry(rest.to_string()).or_default().1 = Some(n);
                }
            }
            for (idx, (a, b)) in by_idx {
                if let (Some(port_a), Some(port_b)) = (a, b) {
                    pairs.push(Com0ComPair {
                        pair_id: format!("CNC{idx}"),
                        port_a,
                        port_b,
                    });
                }
            }
        }
        pairs
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = BTreeMap::<String, String>::new();
        Vec::new()
    }
}

#[allow(clippy::too_many_arguments)]
fn run_physical_serial(
    rt: tokio::runtime::Handle,
    config: SerialTunnelConfig,
    running: Arc<AtomicBool>,
    snapshot: Arc<RwLock<SerialTunnelSnapshot>>,
    rx_bytes: Arc<AtomicU64>,
    _tx_bytes: Arc<AtomicU64>,
    read_tx: mpsc::UnboundedSender<Vec<u8>>,
    mut write_rx: mpsc::UnboundedReceiver<Vec<u8>>,
    endpoint_hint: String,
) {
    let builder = serialport::new(&config.port_name, config.baud_rate)
        .timeout(Duration::from_millis(20))
        .data_bits(to_data_bits(config.data_bits))
        .parity(to_parity(&config.parity))
        .stop_bits(to_stop_bits(&config.stop_bits))
        .flow_control(to_flow_control(&config.flow_control));

    let mut port = match builder.open() {
        Ok(port) => port,
        Err(err) => {
            set_status(
                &rt,
                &snapshot,
                false,
                "error",
                format!("打开串口 {} 失败: {err}", config.port_name),
                endpoint_hint,
            );
            running.store(false, Ordering::Relaxed);
            return;
        }
    };

    set_status(&rt, &snapshot, true, "connected", String::new(), endpoint_hint.clone());
    let mut buf = [0_u8; 1024];
    while running.load(Ordering::Relaxed) {
        while let Ok(data) = write_rx.try_recv() {
            if data.is_empty() {
                continue;
            }
            if let Err(err) = port.write_all(&data) {
                set_status(
                    &rt,
                    &snapshot,
                    false,
                    "error",
                    format!("串口写入失败: {err}"),
                    endpoint_hint.clone(),
                );
                running.store(false, Ordering::Relaxed);
                break;
            }
        }

        match port.read(&mut buf) {
            Ok(size) if size > 0 => {
                rx_bytes.fetch_add(size as u64, Ordering::Relaxed);
                let _ = read_tx.send(buf[..size].to_vec());
            }
            Ok(_) => {}
            Err(err) if err.kind() == std::io::ErrorKind::TimedOut => {}
            Err(err) => {
                set_status(
                    &rt,
                    &snapshot,
                    false,
                    "error",
                    format!("串口读取失败: {err}"),
                    endpoint_hint.clone(),
                );
                running.store(false, Ordering::Relaxed);
                break;
            }
        }
    }
    set_status(&rt, &snapshot, false, "stopped", String::new(), endpoint_hint);
}

fn validate_physical_serial(config: &SerialTunnelConfig) -> Result<(), String> {
    if config.port_name.trim().is_empty() {
        return Err("请选择物理串口".into());
    }
    serialport::new(&config.port_name, config.baud_rate)
        .timeout(Duration::from_millis(20))
        .data_bits(to_data_bits(config.data_bits))
        .parity(to_parity(&config.parity))
        .stop_bits(to_stop_bits(&config.stop_bits))
        .flow_control(to_flow_control(&config.flow_control))
        .open()
        .map(|_| ())
        .map_err(|err| format!("打开物理串口 {} 失败: {err}", config.port_name))
}

fn to_data_bits(value: u8) -> serialport::DataBits {
    match value {
        5 => serialport::DataBits::Five,
        6 => serialport::DataBits::Six,
        7 => serialport::DataBits::Seven,
        _ => serialport::DataBits::Eight,
    }
}

fn to_parity(value: &str) -> serialport::Parity {
    match value {
        "odd" => serialport::Parity::Odd,
        "even" => serialport::Parity::Even,
        _ => serialport::Parity::None,
    }
}

fn to_stop_bits(value: &str) -> serialport::StopBits {
    match value {
        "two" => serialport::StopBits::Two,
        _ => serialport::StopBits::One,
    }
}

fn to_flow_control(value: &str) -> serialport::FlowControl {
    match value {
        "software" => serialport::FlowControl::Software,
        "hardware" => serialport::FlowControl::Hardware,
        _ => serialport::FlowControl::None,
    }
}

fn default_port_name() -> String {
    #[cfg(target_os = "windows")]
    {
        "COM1".into()
    }
    #[cfg(target_os = "macos")]
    {
        "/dev/tty.usbserial".into()
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        "/dev/ttyUSB0".into()
    }
    #[cfg(not(any(target_os = "windows", unix)))]
    {
        "COM1".into()
    }
}

fn set_status(
    rt: &tokio::runtime::Handle,
    snapshot: &Arc<RwLock<SerialTunnelSnapshot>>,
    running: bool,
    status: &str,
    last_error: String,
    endpoint_hint: String,
) {
    let snapshot = snapshot.clone();
    rt.block_on(async move {
        let mut guard = snapshot.write().await;
        guard.running = running;
        guard.status = status.into();
        guard.last_error = last_error;
        if !endpoint_hint.is_empty() {
            guard.endpoint_hint = endpoint_hint;
        }
    });
}

#[cfg(unix)]
mod platform {
    use super::*;
    use std::ffi::{CStr, CString};
    use std::path::Path;
    use std::thread;

    #[allow(clippy::too_many_arguments)]
    pub fn run_virtual_serial(
        rt: tokio::runtime::Handle,
        config: SerialTunnelConfig,
        running: Arc<AtomicBool>,
        snapshot: Arc<RwLock<SerialTunnelSnapshot>>,
        rx_bytes: Arc<AtomicU64>,
        _tx_bytes: Arc<AtomicU64>,
        read_tx: mpsc::UnboundedSender<Vec<u8>>,
        mut write_rx: mpsc::UnboundedReceiver<Vec<u8>>,
    ) {
        let symlink_path = if config.virtual_symlink.trim().is_empty() {
            "/tmp/nrl-com0".to_string()
        } else {
            config.virtual_symlink.trim().to_string()
        };

        let master_fd = unsafe { libc::posix_openpt(libc::O_RDWR | libc::O_NOCTTY | libc::O_NONBLOCK) };
        if master_fd < 0 {
            set_status(
                &rt,
                &snapshot,
                false,
                "error",
                format!("创建 PTY 伪终端失败: {}", std::io::Error::last_os_error()),
                String::new(),
            );
            running.store(false, Ordering::Relaxed);
            return;
        }

        if unsafe { libc::grantpt(master_fd) } != 0 || unsafe { libc::unlockpt(master_fd) } != 0 {
            unsafe { libc::close(master_fd) };
            set_status(
                &rt,
                &snapshot,
                false,
                "error",
                format!("初始化 PTY 失败: {}", std::io::Error::last_os_error()),
                String::new(),
            );
            running.store(false, Ordering::Relaxed);
            return;
        }

        let slave_ptr = unsafe { libc::ptsname(master_fd) };
        if slave_ptr.is_null() {
            unsafe { libc::close(master_fd) };
            set_status(&rt, &snapshot, false, "error", "获取 PTY slave 路径失败".into(), String::new());
            running.store(false, Ordering::Relaxed);
            return;
        }
        let slave_path = unsafe { CStr::from_ptr(slave_ptr) }.to_string_lossy().to_string();

        // Configure slave termios as raw binary mode so CI-V/CAT bytes pass untouched
        if let Ok(c_slave) = CString::new(slave_path.as_str()) {
            let sfd = unsafe { libc::open(c_slave.as_ptr(), libc::O_RDWR | libc::O_NOCTTY | libc::O_NONBLOCK) };
            if sfd >= 0 {
                let mut tio: libc::termios = unsafe { std::mem::zeroed() };
                if unsafe { libc::tcgetattr(sfd, &mut tio) } == 0 {
                    unsafe { libc::cfmakeraw(&mut tio) };
                    unsafe { libc::tcsetattr(sfd, libc::TCSANOW, &tio) };
                }
                unsafe { libc::close(sfd) };
            }
        }

        let sym = Path::new(&symlink_path);
        let _ = std::fs::remove_file(sym);
        let hint = if std::os::unix::fs::symlink(&slave_path, sym).is_ok() {
            format!("{symlink_path} (→ {slave_path})")
        } else {
            slave_path.clone()
        };

        set_status(&rt, &snapshot, true, "waiting", String::new(), hint.clone());
        let mut buf = [0u8; 1024];
        let mut connected = false;

        while running.load(Ordering::Relaxed) {
            while let Ok(data) = write_rx.try_recv() {
                if data.is_empty() {
                    continue;
                }
                let _ = unsafe {
                    libc::write(master_fd, data.as_ptr() as *const libc::c_void, data.len())
                };
            }

            let n = unsafe {
                libc::read(master_fd, buf.as_mut_ptr() as *mut libc::c_void, buf.len())
            };
            if n > 0 {
                if !connected {
                    connected = true;
                    set_status(&rt, &snapshot, true, "connected", String::new(), hint.clone());
                }
                let len = n as usize;
                rx_bytes.fetch_add(len as u64, Ordering::Relaxed);
                let _ = read_tx.send(buf[..len].to_vec());
            } else if n < 0 {
                let err = std::io::Error::last_os_error();
                let raw = err.raw_os_error().unwrap_or(0);
                if raw == libc::EAGAIN || raw == libc::EWOULDBLOCK {
                    thread::sleep(Duration::from_millis(8));
                } else if raw == libc::EIO {
                    if connected {
                        connected = false;
                        set_status(&rt, &snapshot, true, "waiting", String::new(), hint.clone());
                    }
                    thread::sleep(Duration::from_millis(30));
                } else {
                    set_status(
                        &rt,
                        &snapshot,
                        false,
                        "error",
                        format!("PTY 读取错误: {err}"),
                        hint.clone(),
                    );
                    running.store(false, Ordering::Relaxed);
                    break;
                }
            } else {
                thread::sleep(Duration::from_millis(8));
            }
        }

        let _ = std::fs::remove_file(sym);
        unsafe { libc::close(master_fd) };
        set_status(&rt, &snapshot, false, "stopped", String::new(), hint);
    }
}

#[cfg(target_os = "windows")]
mod platform {
    use super::*;
    use std::ffi::OsStr;
    use std::iter::once;
    use std::os::windows::ffi::OsStrExt;
    use std::thread;

    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_PIPE_CONNECTED, ERROR_PIPE_LISTENING,
    };
    use windows::Win32::Storage::FileSystem::{
        DefineDosDeviceW, ReadFile, WriteFile, DDD_RAW_TARGET_PATH, DDD_REMOVE_DEFINITION,
        PIPE_ACCESS_DUPLEX,
    };
    use windows::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PeekNamedPipe, PIPE_NOWAIT,
        PIPE_READMODE_BYTE, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES,
    };

    #[allow(clippy::too_many_arguments)]
    pub fn run_virtual_serial(
        rt: tokio::runtime::Handle,
        config: SerialTunnelConfig,
        running: Arc<AtomicBool>,
        snapshot: Arc<RwLock<SerialTunnelSnapshot>>,
        rx_bytes: Arc<AtomicU64>,
        tx_bytes: Arc<AtomicU64>,
        read_tx: mpsc::UnboundedSender<Vec<u8>>,
        mut write_rx: mpsc::UnboundedReceiver<Vec<u8>>,
    ) {
        // Prefer real kernel virtual COM port from com0com when present
        let pairs = detect_com0com_pairs();
        let target_port = config.port_name.trim().to_ascii_uppercase();
        if let Some(pair) = pairs
            .iter()
            .find(|p| p.port_a.eq_ignore_ascii_case(&target_port) || p.port_b.eq_ignore_ascii_case(&target_port))
        {
            let peer = if pair.port_a.eq_ignore_ascii_case(&target_port) {
                &pair.port_b
            } else {
                &pair.port_a
            };
            let hint = format!("com0com: 本程序占用 {target_port} ⇄ 第三方软件请连接 {peer}");
            run_physical_serial(
                rt,
                config,
                running,
                snapshot,
                rx_bytes,
                tx_bytes,
                read_tx,
                write_rx,
                hint,
            );
            return;
        }
        // If user selected an existing COM port in virtual mode, open it directly
        let existing = available_port_names();
        if !target_port.is_empty() && existing.iter().any(|p| p.eq_ignore_ascii_case(&target_port)) {
            let hint = format!("已直连 {target_port}（如需虚拟配对请安装 com0com）");
            run_physical_serial(
                rt,
                config,
                running,
                snapshot,
                rx_bytes,
                tx_bytes,
                read_tx,
                write_rx,
                hint,
            );
            return;
        }

        // Fallback: lightweight NamedPipe alias (no IOCTL / baudrate support)
        let pipe_name = format!(r"\\.\pipe\nrl-pulse-{}", config.port_name);
        let device_target = format!(r"\Device\NamedPipe\nrl-pulse-{}", config.port_name);
        let hint = format!(
            "NamedPipe 轻量映射 {}（专业电台软件推荐安装 com0com）",
            config.port_name
        );
        let pipe_name_w = wide(&pipe_name);
        let port_name_w = wide(&config.port_name);
        let target_w = wide(&device_target);

        let mapped = unsafe {
            DefineDosDeviceW(
                DDD_RAW_TARGET_PATH,
                PCWSTR(port_name_w.as_ptr()),
                PCWSTR(target_w.as_ptr()),
            )
            .is_ok()
        };
        if !mapped {
            set_status(
                &rt,
                &snapshot,
                false,
                "error",
                format!("注册 {} 失败: {:?}", config.port_name, unsafe {
                    GetLastError()
                }),
                hint,
            );
            running.store(false, Ordering::Relaxed);
            return;
        }

        set_status(&rt, &snapshot, true, "waiting", String::new(), hint.clone());

        while running.load(Ordering::Relaxed) {
            let handle = unsafe {
                CreateNamedPipeW(
                    PCWSTR(pipe_name_w.as_ptr()),
                    PIPE_ACCESS_DUPLEX,
                    PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_NOWAIT,
                    PIPE_UNLIMITED_INSTANCES,
                    4096,
                    4096,
                    0,
                    None,
                )
            };
            if handle.is_invalid() {
                set_status(
                    &rt,
                    &snapshot,
                    false,
                    "error",
                    format!("创建虚拟串口管道失败: {:?}", unsafe {
                        GetLastError()
                    }),
                    hint.clone(),
                );
                running.store(false, Ordering::Relaxed);
                break;
            }

            let mut connected = false;
            while running.load(Ordering::Relaxed) {
                if unsafe { ConnectNamedPipe(handle, None).is_ok() } {
                    connected = true;
                    break;
                }
                let err = unsafe { GetLastError() };
                if err == ERROR_PIPE_CONNECTED {
                    connected = true;
                    break;
                }
                if err != ERROR_PIPE_LISTENING {
                    break;
                }
                thread::sleep(Duration::from_millis(50));
            }
            if !connected {
                unsafe {
                    let _ = CloseHandle(handle);
                }
                thread::sleep(Duration::from_millis(100));
                continue;
            }

            set_status(&rt, &snapshot, true, "connected", String::new(), hint.clone());
            while running.load(Ordering::Relaxed) {
                while let Ok(data) = write_rx.try_recv() {
                    if data.is_empty() {
                        continue;
                    }
                    let mut written = 0_u32;
                    let ok =
                        unsafe { WriteFile(handle, Some(&data), Some(&mut written), None).is_ok() };
                    if !ok {
                        break;
                    }
                }

                let mut available = 0_u32;
                let has_data = unsafe {
                    PeekNamedPipe(handle, None, 0, None, Some(&mut available), None).is_ok()
                };
                if !has_data || available == 0 {
                    thread::sleep(Duration::from_millis(10));
                    continue;
                }

                let mut buf = [0_u8; 1024];
                let mut read = 0_u32;
                let ok = unsafe { ReadFile(handle, Some(&mut buf), Some(&mut read), None).is_ok() };
                if ok && read > 0 {
                    let data = buf[..read as usize].to_vec();
                    rx_bytes.fetch_add(u64::from(read), Ordering::Relaxed);
                    let _ = read_tx.send(data);
                } else {
                    thread::sleep(Duration::from_millis(10));
                }
            }

            unsafe {
                let _ = DisconnectNamedPipe(handle);
                let _ = CloseHandle(handle);
            }
            if running.load(Ordering::Relaxed) {
                set_status(&rt, &snapshot, true, "waiting", String::new(), hint.clone());
            }
        }

        unsafe {
            let _ = DefineDosDeviceW(
                DDD_REMOVE_DEFINITION | DDD_RAW_TARGET_PATH,
                PCWSTR(port_name_w.as_ptr()),
                PCWSTR(target_w.as_ptr()),
            );
        }
        set_status(&rt, &snapshot, false, "stopped", String::new(), hint);
    }

    fn wide(value: &str) -> Vec<u16> {
        OsStr::new(value).encode_wide().chain(once(0)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc2217_strips_iac_and_extracts_rts_dtr_ptt() {
        let mut parser = Rfc2217Parser::new();
        // Mix raw payload + IAC SB 44 SET-CONTROL 11 (RTS ON) IAC SE + escaped FF + payload
        let raw = [
            0xFE, 0xFE, 0xFF, 250, 44, 5, 11, 0xFF, 240, 0xFF, 0xFF, 0xFD,
        ];
        let res = parser.feed(&raw);
        assert_eq!(res.payload, vec![0xFE, 0xFE, 0xFF, 0xFD]);
        assert_eq!(res.rts, Some(true));
        assert_eq!(res.dtr, None);
        assert_eq!(res.ptt_change, Some(true));
        assert_eq!(res.reply, vec![0xFF, 250, 44, 105, 11, 0xFF, 240]);

        let res2 = parser.feed(&[0xFF, 250, 44, 5, 12, 0xFF, 240]);
        assert_eq!(res2.rts, Some(false));
        assert_eq!(res2.ptt_change, Some(false));
        assert!(res2.payload.is_empty());

        let res3 = parser.feed(&[0xFF, 250, 44, 5, 8, 0xFF, 240]);
        assert_eq!(res3.dtr, Some(true));
    }

    #[test]
    fn rfc2217_encodes_modemstate_from_ctrl_bits() {
        let bits = NRL_CTRL_VALID | NRL_CTRL_CTS | NRL_CTRL_DSR | NRL_CTRL_DCD;
        let frame = encode_rfc2217_modemstate(bits);
        assert_eq!(frame, vec![0xFF, 250, 44, 107, 0x10 | 0x20 | 0x80, 0xFF, 240]);
    }

    #[test]
    fn rfc2217_escapes_ff_bytes() {
        assert_eq!(escape_iac_bytes(&[0x01, 0xFF, 0x02]), vec![0x01, 0xFF, 0xFF, 0x02]);
    }

    #[tokio::test]
    async fn tcp_tunnel_roundtrip_on_loopback() {
        let tunnel = SerialTunnel::new();
        let (read_tx, mut read_rx) = mpsc::unbounded_channel();
        let mut cfg = SerialTunnelConfig::default();
        cfg.mode = "tcp".into();
        cfg.tcp_bind = "127.0.0.1".into();
        cfg.tcp_port = 16012;

        let snap = tunnel.start(cfg, read_tx).await.unwrap();
        assert!(snap.running);

        let mut client = TcpStream::connect("127.0.0.1:16012").await.unwrap();
        client.write_all(b"CAT123").await.unwrap();
        let got = tokio::time::timeout(Duration::from_secs(2), read_rx.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(got, b"CAT123");

        tunnel.write(b"OK!").await.unwrap();
        let mut buf = [0u8; 16];
        let n = tokio::time::timeout(Duration::from_secs(2), client.read(&mut buf))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(&buf[..n], b"OK!");

        tunnel.stop().await;
    }
}
