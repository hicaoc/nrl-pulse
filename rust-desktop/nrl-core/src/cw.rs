//! Complete CW (Morse Code) toolkit for `nrl-core`:
//! - ITU Morse table (`encode_morse` / `decode_morse`)
//! - Raised-cosine 8 kHz local sidetone PCM synthesizer
//! - Real-time Goertzel-based CW RX automatic decoder (`CwRxDecoder`)
//! - K1EL WinKeyer (WK2/WK3) TCP emulation server (`WinKeyerServer`, default `:4534`)
//!   for contest loggers like N1MM+, Log4OM, Win-Test, and DXLog.

use std::f32::consts::PI;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{watch, RwLock};

// ─────────────────────────────────────────────────────────────────────────────
// ITU Morse Codec
// ─────────────────────────────────────────────────────────────────────────────

pub fn encode_morse(ch: char) -> Option<&'static str> {
    match ch.to_ascii_uppercase() {
        'A' => Some(".-"),
        'B' => Some("-..."),
        'C' => Some("-.-."),
        'D' => Some("-.."),
        'E' => Some("."),
        'F' => Some("..-."),
        'G' => Some("--."),
        'H' => Some("...."),
        'I' => Some(".."),
        'J' => Some(".---"),
        'K' => Some("-.-"),
        'L' => Some(".-.."),
        'M' => Some("--"),
        'N' => Some("-."),
        'O' => Some("---"),
        'P' => Some(".--."),
        'Q' => Some("--.-"),
        'R' => Some(".-."),
        'S' => Some("..."),
        'T' => Some("-"),
        'U' => Some("..-"),
        'V' => Some("...-"),
        'W' => Some(".--"),
        'X' => Some("-..-"),
        'Y' => Some("-.--"),
        'Z' => Some("--.."),
        '0' => Some("-----"),
        '1' => Some(".----"),
        '2' => Some("..---"),
        '3' => Some("...--"),
        '4' => Some("....-"),
        '5' => Some("....."),
        '6' => Some("-...."),
        '7' => Some("--..."),
        '8' => Some("---.."),
        '9' => Some("----."),
        '/' => Some("-..-."),
        '?' => Some("..--.."),
        '.' => Some(".-.-.-"),
        ',' => Some("--..--"),
        '=' => Some("-...-"),
        '+' => Some(".-.-."),
        '-' => Some("-....-"),
        '@' => Some(".--.-."),
        _ => None,
    }
}

pub fn decode_morse(pattern: &str) -> Option<char> {
    match pattern {
        ".-" => Some('A'),
        "-..." => Some('B'),
        "-.-." => Some('C'),
        "-.." => Some('D'),
        "." => Some('E'),
        "..-." => Some('F'),
        "--." => Some('G'),
        "...." => Some('H'),
        ".." => Some('I'),
        ".---" => Some('J'),
        "-.-" => Some('K'),
        ".-.." => Some('L'),
        "--" => Some('M'),
        "-." => Some('N'),
        "---" => Some('O'),
        ".--." => Some('P'),
        "--.-" => Some('Q'),
        ".-." => Some('R'),
        "..." => Some('S'),
        "-" => Some('T'),
        "..-" => Some('U'),
        "...-" => Some('V'),
        ".--" => Some('W'),
        "-..-" => Some('X'),
        "-.--" => Some('Y'),
        "--.." => Some('Z'),
        "-----" => Some('0'),
        ".----" => Some('1'),
        "..---" => Some('2'),
        "...--" => Some('3'),
        "....-" => Some('4'),
        "....." => Some('5'),
        "-...." => Some('6'),
        "--..." => Some('7'),
        "---.." => Some('8'),
        "----." => Some('9'),
        "-..-." => Some('/'),
        "..--.." => Some('?'),
        ".-.-.-" => Some('.'),
        "--..--" => Some(','),
        "-...-" => Some('='),
        ".-.-." => Some('+'),
        "-....-" => Some('-'),
        ".--.-." => Some('@'),
        _ => None,
    }
}

pub fn dit_ms(wpm: u8) -> f32 {
    let w = wpm.clamp(5, 45) as f32;
    1200.0 / w
}

// ─────────────────────────────────────────────────────────────────────────────
// 8 kHz Raised-Cosine Sidetone PCM Synthesizer
// ─────────────────────────────────────────────────────────────────────────────

pub fn synthesize_cw_sidetone_8k(text: &str, wpm: u8, tone_hz: u16) -> Vec<i16> {
    const SR: f32 = 8000.0;
    let dit_samples = ((dit_ms(wpm) / 1000.0) * SR).round() as usize;
    let ramp = ((0.005 * SR) as usize).min(dit_samples / 3).max(4);
    let freq = tone_hz.clamp(350, 1200) as f32;
    let amp = 14000.0_f32;
    let mut out = Vec::with_capacity(dit_samples * text.len() * 6);
    let mut phase = 0.0_f32;
    let dphase = 2.0 * PI * freq / SR;

    let push_tone = |buf: &mut Vec<i16>, len: usize, ph: &mut f32| {
        for i in 0..len {
            let env = if i < ramp {
                0.5 * (1.0 - (PI * i as f32 / ramp as f32).cos())
            } else if i + ramp >= len {
                let k = len.saturating_sub(1 + i);
                0.5 * (1.0 - (PI * k as f32 / ramp as f32).cos())
            } else {
                1.0
            };
            let s = (*ph).sin() * env * amp;
            *ph = (*ph + dphase) % (2.0 * PI);
            buf.push(s.clamp(i16::MIN as f32, i16::MAX as f32) as i16);
        }
    };
    let push_silence = |buf: &mut Vec<i16>, len: usize| {
        buf.resize(buf.len() + len, 0);
    };

    let mut need_char_gap = false;
    for ch in text.chars() {
        if ch == ' ' {
            if need_char_gap {
                push_silence(&mut out, dit_samples * 6);
                need_char_gap = false;
            } else {
                push_silence(&mut out, dit_samples * 7);
            }
            continue;
        }
        let Some(pat) = encode_morse(ch) else {
            continue;
        };
        if need_char_gap {
            push_silence(&mut out, dit_samples * 2); // +1 from previous element = 3 dits
        }
        for sym in pat.bytes() {
            let len = if sym == b'-' {
                dit_samples * 3
            } else {
                dit_samples
            };
            push_tone(&mut out, len, &mut phase);
            push_silence(&mut out, dit_samples);
        }
        need_char_gap = true;
    }
    // Small trailing silence helps RX decoder flush the last character cleanly.
    push_silence(&mut out, dit_samples * 4);
    out
}

// ─────────────────────────────────────────────────────────────────────────────
// Goertzel-Based CW RX Automatic Decoder (8 kHz mono PCM)
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Clone, Debug)]
pub struct CwRxDecoder {
    sample_rate: f32,
    block_size: usize,
    tone_hz: f32,
    block: Vec<f32>,
    noise_floor: f32,
    raw_tone: bool,
    tone: bool,
    debounce: u8,
    state_ms: f32,
    dit_ms: f32,
    pattern: String,
    char_emitted: bool,
    word_space_emitted: bool,
    pub decoded_text: String,
    pub estimated_wpm: u8,
    pub tone_active: bool,
}

impl Default for CwRxDecoder {
    fn default() -> Self {
        Self::new(8000.0, 700.0)
    }
}

impl CwRxDecoder {
    pub fn new(sample_rate: f32, tone_hz: f32) -> Self {
        let block_size = ((sample_rate * 0.010).round() as usize).max(40);
        Self {
            sample_rate,
            block_size,
            tone_hz: tone_hz.clamp(350.0, 1200.0),
            block: Vec::with_capacity(block_size),
            noise_floor: 0.002,
            raw_tone: false,
            tone: false,
            debounce: 0,
            state_ms: 0.0,
            dit_ms: 60.0,
            pattern: String::with_capacity(8),
            char_emitted: true,
            word_space_emitted: true,
            decoded_text: String::new(),
            estimated_wpm: 20,
            tone_active: false,
        }
    }

    pub fn set_tone_hz(&mut self, tone_hz: f32) {
        self.tone_hz = tone_hz.clamp(350.0, 1200.0);
    }

    pub fn clear(&mut self) {
        self.decoded_text.clear();
        self.pattern.clear();
        self.char_emitted = true;
        self.word_space_emitted = true;
    }

    /// Feed 8 kHz PCM samples. Returns newly decoded characters/spaces.
    pub fn feed(&mut self, samples: &[i16]) -> String {
        let mut emitted = String::new();
        for &s in samples {
            self.block.push(s as f32 / 32768.0);
            if self.block.len() >= self.block_size {
                let mag = self.max_tone_mag();
                self.block.clear();
                let thresh_on = (self.noise_floor * 4.5).max(0.025);
                let thresh_off = (self.noise_floor * 2.8).max(0.015);
                let is_on = if self.raw_tone {
                    mag >= thresh_off
                } else {
                    mag >= thresh_on
                };
                if !is_on {
                    self.noise_floor = self.noise_floor * 0.96 + mag * 0.04;
                }
                if is_on != self.raw_tone {
                    self.raw_tone = is_on;
                    self.debounce = 1;
                } else {
                    self.debounce = self.debounce.saturating_add(1);
                }
                if self.debounce >= 2 && self.tone != self.raw_tone {
                    self.update_state(self.raw_tone, &mut emitted);
                } else {
                    self.state_ms += 10.0;
                    if !self.tone {
                        if !self.char_emitted && !self.pattern.is_empty() && self.state_ms >= self.dit_ms * 2.2 {
                            self.emit_char(&mut emitted);
                        } else if self.char_emitted && !self.word_space_emitted && self.state_ms >= self.dit_ms * 5.2 {
                            self.push_decoded(' ', &mut emitted);
                            self.word_space_emitted = true;
                        }
                    }
                }
                self.tone_active = self.tone;
            }
        }
        emitted
    }

    fn goertzel_mag(&self, freq: f32) -> f32 {
        let n = self.block.len() as f32;
        let omega = 2.0 * PI * freq / self.sample_rate;
        let coeff = 2.0 * omega.cos();
        let mut q1 = 0.0_f32;
        let mut q2 = 0.0_f32;
        for &x in &self.block {
            let q0 = coeff * q1 - q2 + x;
            q2 = q1;
            q1 = q0;
        }
        let power = q1 * q1 + q2 * q2 - coeff * q1 * q2;
        (power.max(0.0).sqrt() * 2.0) / n
    }

    fn max_tone_mag(&self) -> f32 {
        let m0 = self.goertzel_mag(self.tone_hz);
        let ml = self.goertzel_mag((self.tone_hz - 75.0).max(300.0));
        let mh = self.goertzel_mag(self.tone_hz + 75.0);
        m0.max(ml).max(mh)
    }

    fn update_state(&mut self, new_tone: bool, emitted: &mut String) {
        let dur = self.state_ms;
        if self.tone && !new_tone {
            // End of mark (tone ON) -> classify dit vs dah.
            if dur >= 20.0 {
                let is_dah = dur >= self.dit_ms * 2.0;
                if self.pattern.len() < 7 {
                    self.pattern.push(if is_dah { '-' } else { '.' });
                }
                let est = if is_dah { dur / 3.0 } else { dur };
                let clamped = est.clamp(26.0, 220.0);
                self.dit_ms = self.dit_ms * 0.8 + clamped * 0.2;
                self.estimated_wpm = (1200.0 / self.dit_ms).round().clamp(5.0, 45.0) as u8;
                self.char_emitted = false;
                self.word_space_emitted = false;
            }
        }
        self.tone = new_tone;
        self.state_ms = 10.0;
        if new_tone && !self.char_emitted && !self.pattern.is_empty() && dur >= self.dit_ms * 2.2 {
            self.emit_char(emitted);
        }
    }

    fn emit_char(&mut self, emitted: &mut String) {
        if let Some(ch) = decode_morse(&self.pattern) {
            self.push_decoded(ch, emitted);
        } else {
            self.push_decoded('?', emitted);
        }
        self.pattern.clear();
        self.char_emitted = true;
    }

    fn push_decoded(&mut self, ch: char, emitted: &mut String) {
        if ch == ' ' && self.decoded_text.ends_with(' ') {
            return;
        }
        self.decoded_text.push(ch);
        emitted.push(ch);
        if self.decoded_text.len() > 200 {
            let trim = self.decoded_text.len() - 160;
            self.decoded_text.drain(..trim);
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// K1EL WinKeyer (WK2/WK3) Emulation Parser & TCP Server
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Debug, Default, PartialEq, Eq)]
pub struct WinKeyerParseOut {
    pub reply_bytes: Vec<u8>,
    pub text: String,
    pub speed_wpm: Option<u8>,
    pub abort: bool,
    pub direct_key: Option<bool>,
    pub lead_hang_ms: Option<(u16, u16)>,
}

enum WkState {
    Normal,
    Admin,
    AdminEcho,
    Speed,
    WaitOneSkip,
    PttLead,
    PttTail(u16),
    KeyImmediate,
    BufferedSpeed,
    MergeFirst,
    MergeSecond(char),
    Pause,
}

pub struct WinKeyerParser {
    state: WkState,
    pub wpm: u8,
    pub busy: bool,
}

impl Default for WinKeyerParser {
    fn default() -> Self {
        Self::new(20)
    }
}

impl WinKeyerParser {
    pub fn new(wpm: u8) -> Self {
        Self {
            state: WkState::Normal,
            wpm: wpm.clamp(5, 45),
            busy: false,
        }
    }

    pub fn feed(&mut self, input: &[u8]) -> WinKeyerParseOut {
        let mut out = WinKeyerParseOut::default();
        for &b in input {
            let st = std::mem::replace(&mut self.state, WkState::Normal);
            match st {
                WkState::Normal => match b {
                    0x00 => self.state = WkState::Admin,
                    0x02 => self.state = WkState::Speed,
                    0x04 => self.state = WkState::PttLead,
                    0x06 => self.state = WkState::Pause,
                    0x0A => out.abort = true,
                    0x0B => self.state = WkState::KeyImmediate,
                    0x15 => out.reply_bytes.push(if self.busy { 0xC4 } else { 0xC0 }),
                    0x1B => self.state = WkState::MergeFirst,
                    0x1C => self.state = WkState::BufferedSpeed,
                    0x01 | 0x03 | 0x05 | 0x07 | 0x08 | 0x09 | 0x0C | 0x0E | 0x0F | 0x10 | 0x11
                    | 0x12 | 0x13 | 0x14 | 0x17 | 0x19 | 0x1D => {
                        self.state = WkState::WaitOneSkip;
                    }
                    0x20..=0x7E => {
                        out.text.push((b as char).to_ascii_uppercase());
                    }
                    _ => {}
                },
                WkState::Admin => match b {
                    0x02 => out.reply_bytes.push(0x17), // WK2 version 23
                    0x03 => {
                        // Host Close
                        out.abort = true;
                    }
                    0x04 => self.state = WkState::AdminEcho,
                    0x07 => out.reply_bytes.push(if self.busy { 0xC4 } else { 0xC0 }),
                    _ => {}
                },
                WkState::AdminEcho => out.reply_bytes.push(b),
                WkState::Speed => {
                    if b >= 5 {
                        self.wpm = b.clamp(5, 45);
                        out.speed_wpm = Some(self.wpm);
                    }
                }
                WkState::BufferedSpeed => {
                    if b >= 5 {
                        self.wpm = b.clamp(5, 45);
                        out.speed_wpm = Some(self.wpm);
                    }
                }
                WkState::PttLead => {
                    self.state = WkState::PttTail((b as u16) * 10);
                }
                WkState::PttTail(lead_ms) => {
                    let hang_ms = ((b as u16) * 10).min(3000);
                    out.lead_hang_ms = Some((lead_ms.min(500), hang_ms));
                }
                WkState::KeyImmediate => out.direct_key = Some(b != 0),
                WkState::MergeFirst => self.state = WkState::MergeSecond((b as char).to_ascii_uppercase()),
                WkState::MergeSecond(c1) => {
                    out.text.push(c1);
                    out.text.push((b as char).to_ascii_uppercase());
                }
                WkState::Pause => {
                    if b != 0 {
                        out.abort = true;
                    }
                }
                WkState::WaitOneSkip => {}
            }
        }
        out
    }
}

#[derive(Clone)]
pub struct WinKeyerCallbacks {
    pub on_text: Arc<dyn Fn(String, u8) + Send + Sync>,
    pub on_abort: Arc<dyn Fn() + Send + Sync>,
    pub on_direct_key: Arc<dyn Fn(bool) + Send + Sync>,
    pub on_config: Arc<dyn Fn(Option<u8>, Option<(u16, u16)>) + Send + Sync>,
    pub on_clients_changed: Arc<dyn Fn(bool, String, u16, u32) + Send + Sync>,
}

#[derive(Clone)]
pub struct WinKeyerServer {
    running: Arc<AtomicBool>,
    bind_addr: Arc<RwLock<String>>,
    port: Arc<AtomicU32>,
    clients: Arc<AtomicU32>,
    stop_tx: Arc<RwLock<Option<watch::Sender<bool>>>>,
}

impl Default for WinKeyerServer {
    fn default() -> Self {
        Self::new()
    }
}

impl WinKeyerServer {
    pub fn new() -> Self {
        Self {
            running: Arc::new(AtomicBool::new(false)),
            bind_addr: Arc::new(RwLock::new("127.0.0.1".into())),
            port: Arc::new(AtomicU32::new(4534)),
            clients: Arc::new(AtomicU32::new(0)),
            stop_tx: Arc::new(RwLock::new(None)),
        }
    }

    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::Relaxed)
    }

    pub fn client_count(&self) -> u32 {
        self.clients.load(Ordering::Relaxed)
    }

    pub async fn start(
        &self,
        bind_addr: String,
        port: u16,
        initial_wpm: u8,
        callbacks: WinKeyerCallbacks,
    ) -> Result<(String, u16), String> {
        self.stop().await;
        let bind_ip = if bind_addr.trim().is_empty() {
            "127.0.0.1".to_string()
        } else {
            bind_addr.trim().to_string()
        };
        let port = if port == 0 { 4534 } else { port };
        let addr = format!("{bind_ip}:{port}");
        let listener = TcpListener::bind(&addr)
            .await
            .map_err(|e| format!("绑定 WinKeyer 端口 {addr} 失败: {e}"))?;

        let (stop_tx, mut stop_rx) = watch::channel(false);
        *self.stop_tx.write().await = Some(stop_tx);
        *self.bind_addr.write().await = bind_ip.clone();
        self.port.store(port as u32, Ordering::Relaxed);
        self.clients.store(0, Ordering::Relaxed);
        self.running.store(true, Ordering::Relaxed);

        (callbacks.on_clients_changed)(true, bind_ip.clone(), port, 0);

        let running = self.running.clone();
        let clients = self.clients.clone();
        let bip = bind_ip.clone();
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    c = stop_rx.changed() => {
                        if c.is_err() || *stop_rx.borrow() { break; }
                    }
                    accept = listener.accept() => {
                        match accept {
                            Ok((stream, _)) => {
                                let cnt = clients.fetch_add(1, Ordering::Relaxed) + 1;
                                (callbacks.on_clients_changed)(true, bip.clone(), port, cnt);
                                let cb = callbacks.clone();
                                let c_cnt = clients.clone();
                                let c_bip = bip.clone();
                                let c_stop = stop_rx.clone();
                                tokio::spawn(async move {
                                    handle_winkeyer_client(stream, initial_wpm, cb.clone(), c_stop).await;
                                    let left = c_cnt.fetch_sub(1, Ordering::Relaxed).saturating_sub(1);
                                    (cb.on_clients_changed)(true, c_bip, port, left);
                                });
                            }
                            Err(_) => break,
                        }
                    }
                }
            }
            running.store(false, Ordering::Relaxed);
            clients.store(0, Ordering::Relaxed);
            (callbacks.on_clients_changed)(false, bip, port, 0);
        });

        Ok((bind_ip, port))
    }

    pub async fn stop(&self) {
        self.running.store(false, Ordering::Relaxed);
        if let Some(tx) = self.stop_tx.write().await.take() {
            let _ = tx.send(true);
        }
        self.clients.store(0, Ordering::Relaxed);
    }
}

async fn handle_winkeyer_client(
    stream: TcpStream,
    initial_wpm: u8,
    cb: WinKeyerCallbacks,
    mut stop_rx: watch::Receiver<bool>,
) {
    let (mut r, mut w) = stream.into_split();
    let mut parser = WinKeyerParser::new(initial_wpm);
    let mut buf = [0u8; 128];
    let mut pending_text = String::new();
    let mut flush_tick = tokio::time::interval(Duration::from_millis(40));

    loop {
        tokio::select! {
            c = stop_rx.changed() => {
                if c.is_err() || *stop_rx.borrow() { break; }
            }
            _ = flush_tick.tick() => {
                if !pending_text.is_empty() {
                    let txt = std::mem::take(&mut pending_text);
                    let echo = txt.as_bytes().to_vec();
                    (cb.on_text)(txt, parser.wpm);
                    let _ = w.write_all(&echo).await;
                }
            }
            got = r.read(&mut buf) => {
                match got {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        let out = parser.feed(&buf[..n]);
                        if !out.reply_bytes.is_empty() {
                            if w.write_all(&out.reply_bytes).await.is_err() { break; }
                        }
                        if out.speed_wpm.is_some() || out.lead_hang_ms.is_some() {
                            (cb.on_config)(out.speed_wpm, out.lead_hang_ms);
                        }
                        if out.abort {
                            pending_text.clear();
                            (cb.on_abort)();
                        }
                        if let Some(kd) = out.direct_key {
                            (cb.on_direct_key)(kd);
                        }
                        if !out.text.is_empty() {
                            pending_text.push_str(&out.text);
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn morse_roundtrip_works() {
        let msg = "CQ DE BH4RPN 5NN/K";
        for ch in msg.chars() {
            if ch == ' ' {
                continue;
            }
            let pat = encode_morse(ch).expect("encode");
            assert_eq!(decode_morse(pat), Some(ch));
        }
    }

    #[test]
    fn rx_decoder_decodes_synthesized_cw_audio() {
        let pcm = synthesize_cw_sidetone_8k("CQ DE BH4RPN", 20, 700);
        let mut dec = CwRxDecoder::new(8000.0, 700.0);
        let _ = dec.feed(&pcm);
        // Feed extra silence to flush final char.
        let pad = vec![0i16; 3200];
        let _ = dec.feed(&pad);
        let got = dec.decoded_text.trim().to_string();
        assert_eq!(got, "CQ DE BH4RPN", "decoded={got:?} wpm={}", dec.estimated_wpm);
    }

    #[test]
    fn winkeyer_parser_handles_open_echo_speed_text_and_abort() {
        let mut p = WinKeyerParser::new(18);
        let open = p.feed(&[0x00, 0x02]);
        assert_eq!(open.reply_bytes, vec![0x17]);

        let echo = p.feed(&[0x00, 0x04, 0x55]);
        assert_eq!(echo.reply_bytes, vec![0x55]);

        let spd = p.feed(&[0x02, 24]);
        assert_eq!(spd.speed_wpm, Some(24));
        assert_eq!(p.wpm, 24);

        let txt = p.feed(b"cq test");
        assert_eq!(txt.text, "CQ TEST");

        let abr = p.feed(&[0x0A]);
        assert!(abr.abort);

        let st = p.feed(&[0x15]);
        assert_eq!(st.reply_bytes, vec![0xC0]);
    }
}
