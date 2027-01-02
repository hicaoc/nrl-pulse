//! APRS-IS TCP 客户端 + FMO-V4 广播解析 + 服务器表。

use crate::fmo::protocol;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, Mutex};

pub const DEFAULT_PORT: u16 = 10152;
/// 上行（发送）专用连接：10152 全馈端口只读，发送需 verified 登录 14580。
/// 上行主机跟随主连接配置（settings 可改），端口固定 14580（APRS-IS 标准用户端口）。
pub const TX_PORT: u16 = 14580;

pub type EmitFn = Arc<dyn Fn(serde_json::Value) + Send + Sync>;
/// 信令消息回调（kind = message/ack 的解析结果），由 QSO 引擎安装
pub type MsgCallback = Arc<std::sync::Mutex<Option<Arc<dyn Fn(serde_json::Value) + Send + Sync>>>>;
/// 通用 APRS 多 SSID 设备更新回调（FmoState 安装，用于实时推送当前说话人/本机关联设备）
pub type AprsDeviceCallback =
    Arc<std::sync::Mutex<Option<Arc<dyn Fn(&AprsDeviceInfo) + Send + Sync>>>>;

const V4_SUBTYPES: &[&[u8]] = &[
    b"STATION", b"ONLINE", b"BEACON", b"VOCAL", b"EVENT", b"JOINT",
];
const LEGACY_SUBTYPES: &[&[u8]] = &[b"OMCQ", b"VOCAL", b"ONLINE", b"BEACON"];
const FMO_MARKERS: &[&[u8]] = &[b"FMO-V4", b"FMO-CLIENT", b"FMO-STATION"];
const SIGNAL_VERBS: &[&[u8]] = &[
    b"QTHQRY",
    b"QTHANS",
    b"CALL",
    b"CALLANS",
    b"CALLCANCEL",
    b"ACCEPT",
    b"REJECT",
    b"BUSY",
    b"DND",
    b"TIMEOUT",
    b"RING",
    b"NOTFRIEND",
    b"NOSERVER",
    b"CONTROL",
    b"NORMAL",
    b"STANDBY",
    b"REBOOT",
];

fn gbk_decode(b: &[u8]) -> String {
    if let Ok(s) = std::str::from_utf8(b) {
        return s.to_string();
    }
    let (decoded, _enc, _had_errors) = encoding_rs::GBK.decode(b);
    decoded.into_owned()
}

fn is_host(s: &[u8]) -> bool {
    let s = String::from_utf8_lossy(s);
    let host_re =
        regex::Regex::new(r"^(?:[a-zA-Z0-9-]+\.)+[a-zA-Z]{2,}$|^\d{1,3}(?:\.\d{1,3}){3}$").unwrap();
    host_re.is_match(&s)
}

fn is_country(s: &[u8]) -> bool {
    s.len() == 2 && s.iter().all(|b| b.is_ascii_uppercase())
}

/// APRS 位置串 → 十进制度："3952.80N"→39.88，"11931.57E"→119.526166…；非法返回 None。
/// 纬度 DDMM.MM+N/S（2 位度），经度 DDDMM.MM+E/W（3 位度）。
pub fn aprs_to_deg(s: &str) -> Option<f64> {
    let s = s.trim();
    let hemi = s.chars().last()?;
    let deg_len = match hemi {
        'N' | 'S' => 2,
        'E' | 'W' => 3,
        _ => return None,
    };
    let body = &s[..s.len() - 1];
    if body.len() < deg_len + 1 || !body[..deg_len].bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let d: f64 = body[..deg_len].parse().ok()?;
    let m: f64 = body[deg_len..].parse().ok()?;
    if !(0.0..60.0).contains(&m) {
        return None;
    }
    let v = d + m / 60.0;
    Some(match hemi {
        'S' | 'W' => -v,
        _ => v,
    })
}

fn parse_position_comment(body: &[u8]) -> (serde_json::Value, usize) {
    let re =
        regex::Regex::new(r"^[=!](\d{2})(\d{2}\.\d+)([NS]).(\d{3})(\d{2}\.\d+)([EW]).").unwrap();
    let text = String::from_utf8_lossy(body);
    let mut pos = serde_json::Map::new();
    let mut comment_start = 0usize;
    if let Some(cap) = re.captures(&text) {
        let lat = format!("{}{}{}", &cap[1], &cap[2], &cap[3]);
        let lon = format!("{}{}{}", &cap[4], &cap[5], &cap[6]);
        pos.insert("lat".into(), json!(lat));
        pos.insert("lon".into(), json!(lon));
        comment_start = cap.get(0).unwrap().end();
    }
    (serde_json::Value::Object(pos), comment_start)
}

fn parse_v4(
    callsign: &str,
    dest: &str,
    comment: &[u8],
    raw: &[u8],
    pos: &serde_json::Value,
) -> serde_json::Value {
    let mut out = json!({
        "kind": "broadcast", "version": "FMO-V4",
        "callsign": callsign, "dest": dest,
        "raw": String::from_utf8_lossy(raw).into_owned(),
    });
    if let serde_json::Value::Object(ref m) = pos {
        for (k, v) in m {
            out[k] = v.clone();
        }
    }
    let after_prefix = comment
        .iter()
        .position(|&b| b == b',')
        .unwrap_or(comment.len())
        + 1;
    let rest = &comment[after_prefix.min(comment.len())..];
    let tokens: Vec<&[u8]> = rest.split(|&b| b == b',').collect();
    let mut tokens_iter = tokens.iter();
    let mut extra: Vec<Vec<u8>> = Vec::new();
    if let Some(first) = tokens_iter.next() {
        if V4_SUBTYPES.contains(first) {
            out["subtype"] = json!(String::from_utf8_lossy(first));
        } else {
            extra.push(first.to_vec());
        }
    }
    for tok in tokens_iter {
        let t = *tok;
        if let Some(cert_b64) = t.strip_prefix(b"CERT:") {
            let s = String::from_utf8_lossy(cert_b64).into_owned();
            if let Some(cert) = protocol::decode_fmo_cert(&s) {
                out["cert"] = cert.to_json();
                out["cert_raw"] = json!(hex::encode(&cert.raw));
                out["uid"] = json!(cert.uid);
            }
        } else if let Some(sig) = t.strip_prefix(b"SIG:") {
            out["sig"] = json!(String::from_utf8_lossy(sig));
        } else if let Some(f) = t.strip_prefix(b"FREQ:") {
            if let Ok(v) = String::from_utf8_lossy(f).parse::<f64>() {
                out["freq"] = json!(v);
            }
        } else if let Some(h) = t.strip_prefix(b"HEIGHT:") {
            if let Ok(v) = String::from_utf8_lossy(h).parse::<i64>() {
                out["height"] = json!(v);
            }
        } else if let Some(r) = t.strip_prefix(b"RIG:") {
            out["rig"] = json!(gbk_decode(r));
        } else if let Some(a) = t.strip_prefix(b"ANT:") {
            out["ant"] = json!(gbk_decode(a));
        } else if let Some(sh) = t.strip_prefix(b"SH:") {
            out["host"] = json!(String::from_utf8_lossy(sh));
        } else if t.len() > 1 && t[0] == b'P' {
            let p = &t[1..];
            if p.len() >= 2 && p.len() <= 5 && p.iter().all(|b| b.is_ascii_digit()) {
                if let Ok(v) = String::from_utf8_lossy(p).parse::<i64>() {
                    out["port"] = json!(v);
                }
            }
        } else if t.len() > 3
            && t[0] == b'F'
            && t.ends_with(b"KM")
            && t[1..t.len() - 2].iter().all(|b| b.is_ascii_digit())
        {
            if let Ok(v) = String::from_utf8_lossy(&t[1..t.len() - 2]).parse::<i64>() {
                out["cover_km"] = json!(v);
            }
        } else if t.len() > 1 && t[0] == b'U' {
            let inner = &t[1..];
            if let Some(slash) = inner.iter().position(|&b| b == b'/') {
                let a = &inner[..slash];
                let b = &inner[slash + 1..];
                if let (Ok(online), Ok(total)) = (
                    String::from_utf8_lossy(a).parse::<i64>(),
                    String::from_utf8_lossy(b).parse::<i64>(),
                ) {
                    out["online"] = json!(online);
                    out["total"] = json!(total);
                }
            }
        } else if t.len() > 1 && t[0] == b'S' && t[1..].iter().all(|b| b.is_ascii_digit()) {
            if let Ok(v) = String::from_utf8_lossy(&t[1..]).parse::<i64>() {
                out["s_code"] = json!(v);
            }
        } else {
            extra.push(t.to_vec());
        }
    }
    if out["subtype"] == "STATION" && !extra.is_empty() {
        if is_country(&extra[0]) {
            out["country"] = json!(String::from_utf8_lossy(&extra[0]));
            extra.remove(0);
        }
        if !extra.is_empty() && !is_host(&extra[0]) {
            out["name"] = json!(gbk_decode(&extra[0]));
            extra.remove(0);
        }
        if !extra.is_empty() && is_host(&extra[0]) {
            out["host"] = json!(String::from_utf8_lossy(&extra[0]));
            extra.remove(0);
        }
    } else if !extra.is_empty() {
        for tok in extra {
            if is_host(&tok) {
                out["host"] = json!(String::from_utf8_lossy(&tok));
                break;
            }
        }
    }
    out
}

fn parse_legacy(
    callsign: &str,
    dest: &str,
    marker: &[u8],
    comment: &[u8],
    raw: &[u8],
    pos: &serde_json::Value,
) -> serde_json::Value {
    let mut out = json!({
        "kind": "broadcast", "version": "legacy",
        "callsign": callsign, "dest": dest,
        "legacy_type": String::from_utf8_lossy(marker),
        "raw": String::from_utf8_lossy(raw).into_owned(),
    });
    if let serde_json::Value::Object(ref m) = pos {
        for (k, v) in m {
            out[k] = v.clone();
        }
    }
    let after_prefix = comment
        .iter()
        .position(|&b| b == b',')
        .unwrap_or(comment.len())
        + 1;
    let rest = &comment[after_prefix.min(comment.len())..];
    for tok in rest.split(|&b| b == b',') {
        if LEGACY_SUBTYPES.contains(&tok) {
            out["subtype"] = json!(String::from_utf8_lossy(tok));
        } else if let Some(sh) = tok.strip_prefix(b"SH:") {
            out["host"] = json!(String::from_utf8_lossy(sh));
        } else if tok.len() > 1 && tok[0] == b'P' {
            let p = &tok[1..];
            if p.len() >= 2 && p.len() <= 5 && p.iter().all(|b| b.is_ascii_digit()) {
                if let Ok(v) = String::from_utf8_lossy(p).parse::<i64>() {
                    out["port"] = json!(v);
                }
            }
        } else if let Some(f) = tok.strip_prefix(b"FREQ:") {
            if let Ok(v) = String::from_utf8_lossy(f).parse::<f64>() {
                out["freq"] = json!(v);
            }
        } else if let Some(h) = tok.strip_prefix(b"HEIGHT:") {
            if let Ok(v) = String::from_utf8_lossy(h).parse::<i64>() {
                out["height"] = json!(v);
            }
        } else if let Some(r) = tok.strip_prefix(b"RIG:") {
            out["rig"] = json!(gbk_decode(r));
        } else if let Some(a) = tok.strip_prefix(b"ANT:") {
            out["ant"] = json!(gbk_decode(a));
        } else if let Some(pass) = tok.strip_prefix(b"PASS:") {
            out["pass"] = json!(String::from_utf8_lossy(pass));
        } else if let Some(sign) = tok.strip_prefix(b"SIGN:") {
            out["sign"] = json!(String::from_utf8_lossy(sign));
        } else if !tok.is_empty() && tok.len() <= 6 && tok.iter().all(|b| b.is_ascii_digit()) {
            if out.get("seq").is_none() {
                if let Ok(v) = String::from_utf8_lossy(tok).parse::<i64>() {
                    out["seq"] = json!(v);
                }
            }
        }
    }
    out
}

fn parse_message(callsign: &str, dest: &str, body: &[u8], raw: &[u8]) -> Option<serde_json::Value> {
    if body.len() < 12 {
        return None;
    }
    let to = String::from_utf8_lossy(&body[1..10]).trim().to_string();
    let mut text = body[11..].to_vec();
    let mut msg_id = None;
    if let Some(i) = text.iter().rposition(|&b| b == b'{') {
        let mid: Vec<u8> = text.drain(i..).skip(1).collect();
        msg_id = Some(String::from_utf8_lossy(&mid).into_owned());
    }
    let tokens: Vec<Vec<u8>> = text.split(|&b| b == b',').map(|t| t.to_vec()).collect();
    let verb = tokens[0].clone();
    if SIGNAL_VERBS.contains(&verb.as_slice()) {
        let mut out = json!({
            "kind": "message", "callsign": callsign, "dest": dest,
            "to": to, "verb": String::from_utf8_lossy(&verb),
            "fields": tokens[1..].iter()
                .map(|t| json!(String::from_utf8_lossy(t))).collect::<Vec<_>>(),
            "raw": String::from_utf8_lossy(raw).into_owned(),
        });
        if let Some(id) = msg_id {
            out["msg_id"] = json!(id);
        }
        for t in &tokens[1..] {
            if t.len() > 1 && t[0] == b'U' && t[1..].iter().all(|b| b.is_ascii_digit()) {
                if let Ok(v) = String::from_utf8_lossy(&t[1..]).parse::<i64>() {
                    out["uid"] = json!(v);
                }
            }
        }
        return Some(out);
    }
    if let Some(stripped) = verb.strip_prefix(b"ack") {
        if stripped.is_empty() || stripped.iter().all(|b| b.is_ascii_digit()) {
            let mut out = json!({
                "kind": "ack", "callsign": callsign, "dest": dest,
                "to": to, "raw": String::from_utf8_lossy(raw).into_owned(),
            });
            if let Some(id) = msg_id {
                out["msg_id"] = json!(id);
            }
            return Some(out);
        }
    }
    if dest.starts_with("APFMO") {
        let mut out = json!({
            "kind": "message", "callsign": callsign, "dest": dest,
            "to": to, "verb": serde_json::Value::Null,
            "text": gbk_decode(&text),
            "raw": String::from_utf8_lossy(raw).into_owned(),
        });
        if let Some(id) = msg_id {
            out["msg_id"] = json!(id);
        }
        return Some(out);
    }
    None
}

/// 解析一行 APRS 文本，是 FMO 相关报文则返回 dict。
pub fn parse_fmo_line(line: &[u8]) -> Option<serde_json::Value> {
    let data = line
        .iter()
        .copied()
        .take_while(|b| *b != b'\n')
        .filter(|b| *b != b'\r')
        .collect::<Vec<u8>>();
    if data.is_empty() || data[0] == b'#' {
        return None;
    }
    let gt = data.iter().position(|&b| b == b'>')?;
    let colon = data.iter().position(|&b| b == b':')?;
    let callsign = String::from_utf8_lossy(&data[..gt]).into_owned();
    let dest_end = data[gt + 1..]
        .iter()
        .position(|&b| b == b',')
        .map(|i| gt + 1 + i)
        .unwrap_or(colon);
    let dest = String::from_utf8_lossy(&data[gt + 1..dest_end]).into_owned();
    let body = &data[colon + 1..];

    if body.starts_with(b">") && dest.starts_with("APFMO") {
        return Some(json!({
            "kind": "status", "callsign": callsign, "dest": dest,
            "status_text": gbk_decode(&body[1..]),
            "raw": String::from_utf8_lossy(&data).into_owned(),
        }));
    }
    if body.starts_with(b":") {
        return parse_message(&callsign, &dest, body, &data);
    }
    let (pos, comment_start) = parse_position_comment(body);
    if dest == "APFMO2" {
        let text = gbk_decode(&body[comment_start..]);
        let mut out = json!({
            "kind": "client_beacon", "callsign": callsign, "dest": dest,
            "comment": text,
            "raw": String::from_utf8_lossy(&data).into_owned(),
        });
        if let serde_json::Value::Object(ref m) = pos {
            for (k, v) in m {
                out[k] = v.clone();
            }
        }
        let re = regex::Regex::new(r"\.FMO\s+(\d+)").unwrap();
        if let Some(cap) = re.captures(&text) {
            if let Ok(uid) = cap[1].parse::<i64>() {
                out["uid"] = json!(uid);
            }
        }
        return Some(out);
    }
    let mut idx: Option<usize> = None;
    let mut marker: Option<&[u8]> = None;
    for mk in FMO_MARKERS {
        if let Some(i) = find_bytes(body, mk) {
            if idx.map(|cur| i < cur).unwrap_or(true) {
                idx = Some(i);
                marker = Some(*mk);
            }
        }
    }
    let Some(comment_start) = idx else {
        let re = regex::Regex::new(r"\.FMO\s+(\d+)").unwrap();
        let text = String::from_utf8_lossy(body);
        if let Some(cap) = re.captures(&text) {
            if let Ok(uid) = cap[1].parse::<i64>() {
                let mut out = json!({
                    "kind": "position", "version": "legacy",
                    "callsign": callsign, "dest": dest, "uid": uid,
                    "raw": String::from_utf8_lossy(&data).into_owned(),
                });
                if let serde_json::Value::Object(ref m) = pos {
                    for (k, v) in m {
                        out[k] = v.clone();
                    }
                }
                return Some(out);
            }
        }
        return None;
    };
    let comment = &body[comment_start..];
    let mk = marker.unwrap();
    if mk == b"FMO-V4" {
        Some(parse_v4(&callsign, &dest, comment, &data, &pos))
    } else {
        Some(parse_legacy(&callsign, &dest, mk, comment, &data, &pos))
    }
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

// ---------------------------------------------------------------- 通用 APRS 设备解析

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AprsDeviceInfo {
    pub callsign: String,
    pub base_call: String,
    pub dest: String,
    pub device_model: String,
    pub symbol: String,
    pub symbol_label: String,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub grid: String,
    pub rig: String,
    pub ant: String,
    pub freq: f64,
    pub comment: String,
    pub last_seen: i64,
}

pub fn base_callsign(callsign: &str) -> String {
    let s = callsign.trim().to_uppercase();
    s.split('-').next().unwrap_or(&s).trim().to_string()
}

pub fn decode_aprs_tocall(dest: &str) -> String {
    let d = dest.trim().to_uppercase();
    if d.starts_with("APFMO") {
        "FMO".to_string()
    } else if d.starts_with("APY05") {
        "Yaesu FT5D".to_string()
    } else if d.starts_with("APY03") {
        "Yaesu FT3D".to_string()
    } else if d.starts_with("APY02") {
        "Yaesu FT2D".to_string()
    } else if d.starts_with("APY01") {
        "Yaesu FT1D".to_string()
    } else if d == "APY300" {
        "Yaesu FTM-300D".to_string()
    } else if d == "APY400" {
        "Yaesu FTM-400D".to_string()
    } else if d == "APY500" {
        "Yaesu FTM-500D".to_string()
    } else if d == "APY200" {
        "Yaesu FTM-200D".to_string()
    } else if d == "APY100" {
        "Yaesu FTM-100D".to_string()
    } else if d.starts_with("APY") {
        "Yaesu".to_string()
    } else if d == "APK004" {
        "Kenwood TH-D74".to_string()
    } else if d == "APK005" {
        "Kenwood TH-D75".to_string()
    } else if d == "APK003" {
        "Kenwood TH-D72".to_string()
    } else if d == "APK102" {
        "Kenwood TM-D710".to_string()
    } else if d.starts_with("APK") {
        "Kenwood".to_string()
    } else if d.starts_with("APAT8") {
        "AnyTone AT-D878".to_string()
    } else if d.starts_with("APAT5") {
        "AnyTone AT-D578".to_string()
    } else if d.starts_with("APAT") {
        "AnyTone".to_string()
    } else if d.starts_with("APDR") {
        "APRSdroid".to_string()
    } else if d.starts_with("APBM") {
        "BrandMeister DMR".to_string()
    } else if d.starts_with("APVR") || d.starts_with("APMW") || d.starts_with("APPI") {
        "Pi-Star / MMDVM".to_string()
    } else if d.starts_with("APOS") {
        "OpenSpot".to_string()
    } else if d.starts_with("APIC") {
        "ICOM".to_string()
    } else if d.starts_with("APHG") {
        "HG-UV98".to_string()
    } else if d.starts_with("AP51") {
        "AP510".to_string()
    } else if d.starts_with("APDW") {
        "DireWolf".to_string()
    } else if d.starts_with("APOT") {
        "OpenTracker".to_string()
    } else if d.starts_with("APTT") {
        "TinyTrak".to_string()
    } else if d.starts_with("APMI") {
        "MicroSat".to_string()
    } else if d.starts_with("APFI") || d == "APRSFI" {
        "aprs.fi".to_string()
    } else if d.starts_with("APWW") {
        "APRSIS32".to_string()
    } else if d.starts_with("APU") {
        "UI-View".to_string()
    } else if d.starts_with("APX") {
        "Xastir".to_string()
    } else if d.starts_with("APDG") {
        "ircDDB / D-STAR".to_string()
    } else if d.starts_with("APJI") {
        "jAPRSi".to_string()
    } else {
        d
    }
}

pub fn decode_aprs_symbol(table: char, code: char) -> &'static str {
    match (table, code) {
        ('/', '>') | ('\\', '>') => "车载",
        ('/', '[') => "手持",
        ('/', '-') => "基地台",
        ('/', 'k') => "越野车",
        ('/', 'b') => "骑行",
        ('/', 'r') => "中继",
        ('/', '#') | ('\\', '#') => "数字中继",
        ('/', '&') | ('\\', '&') => "IGate",
        ('/', '$') => "手机",
        ('/', '_') => "气象站",
        ('/', 'Y') => "船艇",
        ('/', '^') => "航空",
        ('/', 'O') => "气球",
        _ => "",
    }
}

fn sanitize_aprs_comment(raw: &str) -> String {
    let mut out = String::new();
    let mut prev_ws = false;
    for ch in raw.chars() {
        if ch.is_control() || ch == '\u{007f}' {
            if !prev_ws && !out.is_empty() {
                out.push(' ');
                prev_ws = true;
            }
            continue;
        }
        if ch.is_whitespace() {
            if !prev_ws && !out.is_empty() {
                out.push(' ');
                prev_ws = true;
            }
            continue;
        }
        out.push(ch);
        prev_ws = false;
    }
    out.trim().chars().take(96).collect()
}

fn is_raw_fmo_protocol_text(s: &str) -> bool {
    let u = s.to_ascii_uppercase();
    [
        "FMO-V4",
        "FMO-CLIENT",
        "FMO-STATION",
        "CERT:",
        "SIG:",
        "PASS:",
        "SIGN:",
        "SH:",
    ]
    .iter()
    .any(|kw| u.contains(kw))
}

fn fmo_subtype_label(subtype: &str) -> Option<&'static str> {
    match subtype.trim().to_ascii_uppercase().as_str() {
        "BEACON" => Some("信标"),
        "ONLINE" => Some("在线"),
        "VOCAL" => Some("通话中"),
        "STATION" => Some("台站"),
        "OFFLINE" => Some("离线"),
        _ => None,
    }
}

fn push_unique_part(parts: &mut Vec<String>, s: String) {
    let t = s.trim();
    if t.is_empty() {
        return;
    }
    if !parts.iter().any(|p| p == t) {
        parts.push(t.to_string());
    }
}

fn format_fmo_summary_from_json(v: &serde_json::Value) -> String {
    let mut parts: Vec<String> = Vec::new();
    let subtype = v.get("subtype").and_then(|x| x.as_str()).unwrap_or("");
    if let Some(lbl) = fmo_subtype_label(subtype) {
        push_unique_part(&mut parts, lbl.to_string());
    }
    if subtype.eq_ignore_ascii_case("STATION") {
        if let Some(name) = v.get("name").and_then(|x| x.as_str()).map(str::trim) {
            if !name.is_empty() {
                push_unique_part(&mut parts, name.to_string());
            }
        }
    }
    if let Some(h) = v.get("height").and_then(|x| x.as_i64()) {
        if h > 0 {
            push_unique_part(&mut parts, format!("海拔 {h}m"));
        }
    }
    if let (Some(online), Some(total)) = (
        v.get("online").and_then(|x| x.as_i64()),
        v.get("total").and_then(|x| x.as_i64()),
    ) {
        if total > 0 {
            push_unique_part(&mut parts, format!("在线 {online}/{total}"));
        }
    }
    if let Some(cover) = v.get("cover_km").and_then(|x| x.as_i64()) {
        if cover > 0 {
            push_unique_part(&mut parts, format!("覆盖 {cover}km"));
        }
    }
    parts.join(" · ")
}

fn parse_and_clean_fmo_comment(info: &mut AprsDeviceInfo) {
    if !is_raw_fmo_protocol_text(&info.comment) {
        return;
    }
    let raw = info.comment.clone();
    let mut parts: Vec<String> = Vec::new();
    for tok in raw.split(',') {
        let t = tok.trim();
        if t.is_empty() {
            continue;
        }
        let u = t.to_ascii_uppercase();
        if let Some(f) = u.strip_prefix("FREQ:") {
            if info.freq <= 0.0 {
                if let Ok(v) = f.trim().parse::<f64>() {
                    if v > 0.0 {
                        info.freq = v;
                    }
                }
            }
            continue;
        }
        if t.len() >= 4 && t[..4].eq_ignore_ascii_case("RIG:") {
            if info.rig.trim().is_empty() {
                let r = t[4..].trim();
                if !r.is_empty() {
                    info.rig = r.to_string();
                }
            }
            continue;
        }
        if t.len() >= 4 && t[..4].eq_ignore_ascii_case("ANT:") {
            if info.ant.trim().is_empty() {
                let a = t[4..].trim();
                if !a.is_empty() {
                    info.ant = a.to_string();
                }
            }
            continue;
        }
        if let Some(h) = u.strip_prefix("HEIGHT:") {
            if let Ok(hv) = h.trim().parse::<i64>() {
                if hv > 0 {
                    push_unique_part(&mut parts, format!("海拔 {hv}m"));
                }
            }
            continue;
        }
        if let Some(lbl) = fmo_subtype_label(&u) {
            push_unique_part(&mut parts, lbl.to_string());
            continue;
        }
        if let Some(inner) = u.strip_prefix('U') {
            if let Some((a, b)) = inner.split_once('/') {
                if !a.is_empty()
                    && !b.is_empty()
                    && a.bytes().all(|c| c.is_ascii_digit())
                    && b.bytes().all(|c| c.is_ascii_digit())
                {
                    push_unique_part(&mut parts, format!("在线 {a}/{b}"));
                    continue;
                }
            }
        }
        if let Some(inner) = u.strip_prefix('F').and_then(|s| s.strip_suffix("KM")) {
            if !inner.is_empty() && inner.bytes().all(|c| c.is_ascii_digit()) {
                push_unique_part(&mut parts, format!("覆盖 {inner}km"));
                continue;
            }
        }
        if u == "FMO-V4"
            || u == "FMO-CLIENT"
            || u == "FMO-STATION"
            || u.starts_with("CERT:")
            || u.starts_with("SIG:")
            || u.starts_with("PASS:")
            || u.starts_with("SIGN:")
            || u.starts_with("SH:")
        {
            continue;
        }
        if u.len() > 1
            && (u.starts_with('P') || u.starts_with('S'))
            && u.as_bytes()[1..].iter().all(|c| c.is_ascii_digit())
        {
            continue;
        }
        // Drop long/truncated base64-like tokens
        if t.len() >= 18
            && t.bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'/' | b'=' | b'_' | b'-'))
        {
            continue;
        }
    }
    info.comment = parts.join(" · ");
}

pub fn parse_general_aprs_line(line: &[u8]) -> Option<AprsDeviceInfo> {
    let data: Vec<u8> = line
        .iter()
        .copied()
        .take_while(|b| *b != b'\n')
        .filter(|b| *b != b'\r')
        .collect();
    if data.is_empty() || data[0] == b'#' {
        return None;
    }
    let gt = data.iter().position(|&b| b == b'>')?;
    let colon = data.iter().position(|&b| b == b':')?;
    if gt == 0 || colon <= gt + 1 || colon + 1 >= data.len() {
        return None;
    }
    let callsign = String::from_utf8_lossy(&data[..gt]).trim().to_uppercase();
    let dest_end = data[gt + 1..]
        .iter()
        .position(|&b| b == b',')
        .map(|i| gt + 1 + i)
        .unwrap_or(colon);
    let dest = String::from_utf8_lossy(&data[gt + 1..dest_end])
        .trim()
        .to_uppercase();
    let body = &data[colon + 1..];
    if callsign.is_empty() || dest.is_empty() || body.is_empty() || body.starts_with(b":") {
        return None;
    }

    let base_call = base_callsign(&callsign);
    if base_call.is_empty() {
        return None;
    }
    let device_model = decode_aprs_tocall(&dest);
    let now = chrono::Utc::now().timestamp();
    let mut info = AprsDeviceInfo {
        callsign,
        base_call,
        dest: dest.clone(),
        device_model,
        last_seen: now,
        ..Default::default()
    };

    match body[0] {
        b'!' | b'=' | b'/' | b'@' => {
            let pos_body = if matches!(body[0], b'/' | b'@') && body.len() > 8 {
                &body[8..]
            } else {
                &body[1..]
            };
            if pos_body.len() >= 19 {
                let s = String::from_utf8_lossy(&pos_body[..19]);
                let b = s.as_bytes();
                let hemi_lat = b[7] as char;
                let table = b[8] as char;
                let hemi_lon = b[17] as char;
                let code = b[18] as char;
                if matches!(hemi_lat, 'N' | 'S') && matches!(hemi_lon, 'E' | 'W') {
                    let lat_str = format!("{}{}", &s[..7], hemi_lat);
                    let lon_str = format!("{}{}", &s[9..17], hemi_lon);
                    if let (Some(la), Some(lo)) = (aprs_to_deg(&lat_str), aprs_to_deg(&lon_str)) {
                        info.lat = Some(la);
                        info.lon = Some(lo);
                        info.grid = crate::fmo::qso::maidenhead_grid(la, lo);
                    }
                    info.symbol = format!("{table}{code}");
                    info.symbol_label = decode_aprs_symbol(table, code).to_string();
                    if pos_body.len() > 19 {
                        let tail = gbk_decode(&pos_body[19..]);
                        info.comment = sanitize_aprs_comment(&tail);
                    }
                }
            }
        }
        b'>' => {
            info.comment = sanitize_aprs_comment(&gbk_decode(&body[1..]));
        }
        b'`' | b'\'' => {
            if body.len() >= 9 {
                let code = body[7] as char;
                let table = body[8] as char;
                info.symbol = format!("{table}{code}");
                info.symbol_label = decode_aprs_symbol(table, code).to_string();
                if body.len() > 9 {
                    let tail = gbk_decode(&body[9..]);
                    info.comment = sanitize_aprs_comment(&tail);
                }
            }
        }
        _ => {
            if !dest.starts_with("AP") {
                return None;
            }
        }
    }

    if info.dest.starts_with("APFMO") || is_raw_fmo_protocol_text(&info.comment) {
        if let Some(parsed) = parse_fmo_line(&data) {
            if info.freq <= 0.0 {
                if let Some(f) = parsed.get("freq").and_then(|x| x.as_f64()).filter(|n| *n > 0.0) {
                    info.freq = f;
                }
            }
            if info.rig.trim().is_empty() {
                if let Some(r) = parsed
                    .get("rig")
                    .and_then(|x| x.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    info.rig = r.to_string();
                }
            }
            if info.ant.trim().is_empty() {
                if let Some(a) = parsed
                    .get("ant")
                    .and_then(|x| x.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    info.ant = a.to_string();
                }
            }
            if parsed.get("kind").and_then(|v| v.as_str()) == Some("broadcast") {
                info.comment = format_fmo_summary_from_json(&parsed);
            } else if is_raw_fmo_protocol_text(&info.comment) {
                parse_and_clean_fmo_comment(&mut info);
            }
        } else {
            parse_and_clean_fmo_comment(&mut info);
        }
    }

    Some(info)
}

// ---------------------------------------------------------------- 服务器表

pub struct ServerTable {
    pub servers: Arc<Mutex<HashMap<String, serde_json::Value>>>,
    /// FMO 用户（客户端设备）表：key = 呼号大写，随信标实时更新；
    /// 持久化到 clients.json（对齐原厂固件 cache_4.db 的 APRS 消息缓存），
    /// 重启后说话人电台/频率/高度/坐标立即显示，不必等下一个 10 分钟 BEACON。
    pub clients: Arc<Mutex<HashMap<String, serde_json::Value>>>,
    /// 通用 APRS 全网多 SSID 设备缓存：base_call -> (full_callsign -> AprsDeviceInfo)
    pub aprs_devices: Arc<std::sync::Mutex<HashMap<String, HashMap<String, AprsDeviceInfo>>>>,
    /// FMO 说话人与本机呼号集合（落盘 aprs_devices.json 时优先保留）
    watched_calls: std::sync::Mutex<std::collections::HashSet<String>>,
    /// 通用 APRS 设备缓存落盘节流（60 秒）
    aprs_devices_last_save: std::sync::Mutex<Option<std::time::Instant>>,
    pub persist_path: Option<PathBuf>,
    /// 客户端缓存落盘节流（30 秒）
    clients_last_save: std::sync::Mutex<Option<std::time::Instant>>,
    /// STATION 广播 upsert 后的回调（FmoState 安装，用于选定服务器证书自愈刷新）
    pub on_upsert: Arc<std::sync::Mutex<Option<Arc<dyn Fn(serde_json::Value) + Send + Sync>>>>,
    /// 通用 APRS 设备更新后的回调（FmoState 安装，用于实时刷新界面）
    pub on_aprs_device: AprsDeviceCallback,
}

impl ServerTable {
    pub fn new(persist_path: Option<PathBuf>) -> Self {
        let mut servers = HashMap::new();
        let mut clients_map = HashMap::new();
        let mut aprs_devices_map: HashMap<String, HashMap<String, AprsDeviceInfo>> =
            HashMap::new();
        if let Some(p) = &persist_path {
            // 通用 APRS 设备缓存：与 servers.json 同目录的 aprs_devices.json，加载时丢弃 7 天未见的
            let adp = p.with_file_name("aprs_devices.json");
            if let Ok(text) = std::fs::read_to_string(&adp) {
                if let Ok(list) = serde_json::from_str::<Vec<AprsDeviceInfo>>(&text) {
                    let now = chrono::Utc::now().timestamp();
                    for mut dev in list {
                        if dev.base_call.is_empty() || dev.callsign.is_empty() {
                            continue;
                        }
                        if now - dev.last_seen > 7 * 24 * 3600 {
                            continue;
                        }
                        parse_and_clean_fmo_comment(&mut dev);
                        aprs_devices_map
                            .entry(dev.base_call.clone())
                            .or_default()
                            .insert(dev.callsign.to_uppercase(), dev);
                    }
                }
            }
            // 客户端缓存：与 servers.json 同目录的 clients.json，加载时丢弃 7 天未见的
            let cp = p.with_file_name("clients.json");
            if let Ok(text) = std::fs::read_to_string(&cp) {
                if let Ok(list) = serde_json::from_str::<Vec<serde_json::Value>>(&text) {
                    let now = chrono::Utc::now().timestamp();
                    for entry in list {
                        let cs = entry
                            .get("callsign")
                            .and_then(|c| c.as_str())
                            .unwrap_or("")
                            .to_string();
                        if cs.is_empty() {
                            continue;
                        }
                        let last = entry
                            .get("last_seen")
                            .and_then(|v| v.as_i64())
                            .unwrap_or(0);
                        if now - last > 7 * 24 * 3600 {
                            continue;
                        }
                        clients_map.insert(cs.to_uppercase(), entry);
                    }
                }
            }
            if let Ok(text) = std::fs::read_to_string(p) {
                if let Ok(list) = serde_json::from_str::<Vec<serde_json::Value>>(&text) {
                    for s in list {
                        // 旧格式 key = "host|callsign"，迁移为 "host:port"；跳过 host 为空条目
                        let mut entry = s;
                        let host = entry
                            .get("host")
                            .and_then(|h| h.as_str())
                            .unwrap_or("")
                            .to_string();
                        if host.is_empty() {
                            continue;
                        }
                        let port = entry.get("port").and_then(|p| p.as_u64()).unwrap_or(1883);
                        let key = format!("{host}:{port}");
                        entry["key"] = json!(key);
                        entry["port"] = json!(port);
                        servers.insert(key.to_string(), entry);
                    }
                }
            }
        }
        Self {
            servers: Arc::new(Mutex::new(servers)),
            clients: Arc::new(Mutex::new(clients_map)),
            aprs_devices: Arc::new(std::sync::Mutex::new(aprs_devices_map)),
            watched_calls: std::sync::Mutex::new(std::collections::HashSet::new()),
            aprs_devices_last_save: std::sync::Mutex::new(None),
            persist_path,
            clients_last_save: std::sync::Mutex::new(None),
            on_upsert: Arc::new(std::sync::Mutex::new(None)),
            on_aprs_device: Arc::new(std::sync::Mutex::new(None)),
        }
    }

    /// 标记关注的呼号（基础呼号），落盘 `aprs_devices.json` 时优先保留。
    pub fn watch_callsign(&self, callsign: &str) {
        let base = base_callsign(callsign);
        if base.is_empty() {
            return;
        }
        let mut set = self.watched_calls.lock().unwrap();
        if set.len() < 512 {
            set.insert(base);
        }
    }

    fn collect_aprs_devices_for_save(
        &self,
        map: &HashMap<String, HashMap<String, AprsDeviceInfo>>,
    ) -> Vec<AprsDeviceInfo> {
        let watched = self.watched_calls.lock().unwrap().clone();
        let is_priority = |d: &AprsDeviceInfo| -> bool {
            watched.contains(&d.base_call)
                || d.device_model == "FMO"
                || d.base_call.starts_with('B')
                || d.base_call.starts_with("VR")
                || d.base_call.starts_with("XX")
                || d.base_call.starts_with("JA")
                || d.base_call.starts_with("JH")
                || d.base_call.starts_with("JR")
                || d.base_call.starts_with("HL")
                || d.base_call.starts_with("DS")
        };
        let mut priority: Vec<AprsDeviceInfo> = Vec::new();
        let mut others: Vec<AprsDeviceInfo> = Vec::new();
        for ssids in map.values() {
            for dev in ssids.values() {
                if is_priority(dev) {
                    priority.push(dev.clone());
                } else {
                    others.push(dev.clone());
                }
            }
        }
        priority.sort_by(|a, b| b.last_seen.cmp(&a.last_seen));
        let limit = 2500usize;
        if priority.len() >= limit {
            priority.truncate(limit);
            return priority;
        }
        others.sort_by(|a, b| b.last_seen.cmp(&a.last_seen));
        let remaining = limit - priority.len();
        priority.extend(others.into_iter().take(remaining));
        priority
    }

    fn write_aprs_devices_file(&self, list: Vec<AprsDeviceInfo>) {
        let Some(p) = &self.persist_path else { return };
        if let Some(parent) = p.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let adp = p.with_file_name("aprs_devices.json");
        if let Ok(text) = serde_json::to_string(&list) {
            let tmp = adp.with_extension("tmp");
            if std::fs::write(&tmp, text).is_ok() {
                let _ = std::fs::rename(&tmp, &adp);
            }
        }
    }

    pub fn save_aprs_devices_now(&self) {
        if self.persist_path.is_none() {
            return;
        }
        let list = {
            let map = self.aprs_devices.lock().unwrap();
            self.collect_aprs_devices_for_save(&map)
        };
        self.write_aprs_devices_file(list);
    }

    /// 记录通用 APRS 设备信息（按基础呼号分组，保留已有坐标/符号/注释等字段）。
    pub fn upsert_aprs_device(&self, mut dev: AprsDeviceInfo) {
        if dev.base_call.is_empty() || dev.callsign.is_empty() {
            return;
        }
        parse_and_clean_fmo_comment(&mut dev);
        let (merged_dev, to_save): (AprsDeviceInfo, Option<Vec<AprsDeviceInfo>>) = {
            let mut map = self.aprs_devices.lock().unwrap();
            let entry = map
                .entry(dev.base_call.clone())
                .or_default()
                .entry(dev.callsign.to_uppercase())
                .or_insert_with(|| dev.clone());
            if dev.last_seen >= entry.last_seen {
                entry.last_seen = dev.last_seen;
            }
            if !dev.dest.is_empty() {
                entry.dest = dev.dest;
            }
            if !dev.device_model.is_empty() {
                entry.device_model = dev.device_model;
            }
            if !dev.symbol.is_empty() {
                entry.symbol = dev.symbol;
            }
            if !dev.symbol_label.is_empty() {
                entry.symbol_label = dev.symbol_label;
            }
            if dev.lat.is_some() && dev.lon.is_some() {
                entry.lat = dev.lat;
                entry.lon = dev.lon;
            }
            if !dev.grid.is_empty() {
                entry.grid = dev.grid;
            }
            if !dev.rig.is_empty() {
                entry.rig = dev.rig;
            }
            if !dev.ant.is_empty() {
                entry.ant = dev.ant;
            }
            if dev.freq > 0.0 {
                entry.freq = dev.freq;
            }
            if !dev.comment.is_empty() {
                entry.comment = dev.comment;
            }
            parse_and_clean_fmo_comment(entry);
            let merged_clone = entry.clone();

            if map.len() > 8000 {
                let cutoff = chrono::Utc::now().timestamp() - 6 * 3600;
                map.retain(|_, ssids| ssids.values().any(|d| d.last_seen >= cutoff));
                if map.len() > 8000 {
                    let mut ages: Vec<(String, i64)> = map
                        .iter()
                        .map(|(k, ssids)| {
                            let newest = ssids.values().map(|d| d.last_seen).max().unwrap_or(0);
                            (k.clone(), newest)
                        })
                        .collect();
                    ages.sort_by_key(|(_, ts)| *ts);
                    for (k, _) in ages.into_iter().take(1000) {
                        map.remove(&k);
                    }
                }
            }

            let save_snapshot = if self.persist_path.is_some() {
                let mut last = self.aprs_devices_last_save.lock().unwrap();
                let should_save = last
                    .map(|t| t.elapsed() >= std::time::Duration::from_secs(60))
                    .unwrap_or(true);
                if should_save {
                    *last = Some(std::time::Instant::now());
                    Some(self.collect_aprs_devices_for_save(&map))
                } else {
                    None
                }
            } else {
                None
            };
            (merged_clone, save_snapshot)
        };

        if let Some(list) = to_save {
            self.write_aprs_devices_file(list);
        }
        if let Some(cb) = self.on_aprs_device.lock().unwrap().clone() {
            cb(&merged_dev);
        }
    }

    /// 汇总某基础呼号在全网 APRS-IS 与 FMO 客户端表中的所有 SSID 设备。
    pub async fn find_aprs_devices(&self, callsign: &str) -> Vec<AprsDeviceInfo> {
        let base = base_callsign(callsign);
        if base.is_empty() {
            return Vec::new();
        }
        let mut merged: HashMap<String, AprsDeviceInfo> = {
            let map = self.aprs_devices.lock().unwrap();
            map.get(&base).cloned().unwrap_or_default()
        };
        {
            let clients = self.clients.lock().await;
            for (k, v) in clients.iter() {
                let cs = v
                    .get("callsign")
                    .and_then(|x| x.as_str())
                    .unwrap_or(k.as_str())
                    .trim()
                    .to_uppercase();
                if base_callsign(&cs) != base {
                    continue;
                }
                let entry = merged.entry(cs.clone()).or_insert_with(|| AprsDeviceInfo {
                    callsign: cs.clone(),
                    base_call: base.clone(),
                    device_model: "FMO".to_string(),
                    ..Default::default()
                });
                if entry.device_model.is_empty() {
                    entry.device_model = "FMO".to_string();
                }
                if let Some(r) = v.get("rig").and_then(|x| x.as_str()).filter(|s| !s.is_empty()) {
                    entry.rig = r.to_string();
                }
                if let Some(a) = v.get("ant").and_then(|x| x.as_str()).filter(|s| !s.is_empty()) {
                    entry.ant = a.to_string();
                }
                if let Some(f) = v.get("freq").and_then(|x| x.as_f64()).filter(|n| *n > 0.0) {
                    entry.freq = f;
                }
                if entry.lat.is_none() || entry.lon.is_none() {
                    let la = v.get("lat").and_then(|x| x.as_str()).and_then(aprs_to_deg);
                    let lo = v.get("lon").and_then(|x| x.as_str()).and_then(aprs_to_deg);
                    if let (Some(la), Some(lo)) = (la, lo) {
                        entry.lat = Some(la);
                        entry.lon = Some(lo);
                        if entry.grid.is_empty() {
                            entry.grid = crate::fmo::qso::maidenhead_grid(la, lo);
                        }
                    }
                }
                if is_raw_fmo_protocol_text(&entry.comment) {
                    parse_and_clean_fmo_comment(entry);
                }
                if entry.comment.is_empty() {
                    let summary = format_fmo_summary_from_json(v);
                    if !summary.is_empty() {
                        entry.comment = summary;
                    } else if let Some(c) = v
                        .get("comment")
                        .or_else(|| v.get("status_text"))
                        .and_then(|x| x.as_str())
                        .filter(|s| !s.trim().is_empty())
                    {
                        let sanitized = sanitize_aprs_comment(c);
                        if !is_raw_fmo_protocol_text(&sanitized) {
                            entry.comment = sanitized;
                        }
                    }
                }
                if let Some(ls) = v.get("last_seen").and_then(|x| x.as_i64()) {
                    entry.last_seen = entry.last_seen.max(ls);
                }
            }
        }
        let mut out: Vec<AprsDeviceInfo> = merged.into_values().collect();
        for d in &mut out {
            parse_and_clean_fmo_comment(d);
        }
        out.sort_by(|a, b| {
            b.last_seen
                .cmp(&a.last_seen)
                .then_with(|| a.callsign.cmp(&b.callsign))
        });
        out.truncate(8);
        out
    }

    /// 客户端缓存限频落盘（30 秒一次）：信标周期性重复，节流丢数据会在下次补写。
    fn save_clients_throttled(&self, clients: &HashMap<String, serde_json::Value>) {
        let Some(p) = &self.persist_path else { return };
        {
            let mut last = self.clients_last_save.lock().unwrap();
            if last
                .map(|t| t.elapsed() < std::time::Duration::from_secs(30))
                .unwrap_or(false)
            {
                return;
            }
            *last = Some(std::time::Instant::now());
        }
        let cp = p.with_file_name("clients.json");
        let list: Vec<&serde_json::Value> = clients.values().collect();
        if let Ok(text) = serde_json::to_string(&list) {
            std::fs::write(cp.with_extension("tmp"), text).ok();
            let _ = std::fs::rename(cp.with_extension("tmp"), &cp);
        }
    }

    fn save_locked(&self, servers: &HashMap<String, serde_json::Value>) {
        let Some(p) = &self.persist_path else { return };
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent).ok();
        }
        let list: Vec<&serde_json::Value> = servers.values().collect();
        if let Ok(text) = serde_json::to_string_pretty(&list) {
            std::fs::write(p.with_extension("tmp"), text).ok();
            let _ = std::fs::rename(p.with_extension("tmp"), p);
        }
    }

    pub async fn upsert(
        &self,
        parsed: &serde_json::Value,
        source: &str,
    ) -> Option<serde_json::Value> {
        let host = parsed
            .get("host")
            .and_then(|h| h.as_str())
            .unwrap_or("")
            .to_string();
        let callsign = parsed
            .get("callsign")
            .and_then(|c| c.as_str())
            .unwrap_or("")
            .to_string();
        // 只记录可连接的服务器（host 非空），ONLINE/BEACON/VOCAL/status 等无 host 广播不建条目
        if host.is_empty() {
            return None;
        }
        let now = chrono::Utc::now().timestamp();
        let raw = parsed
            .get("raw")
            .and_then(|r| r.as_str())
            .unwrap_or("")
            .to_string();
        // 以 host:port 为唯一键，避免同一服务器被多个中继重复广播产生多条
        let port = parsed.get("port").and_then(|p| p.as_u64()).unwrap_or(1883);
        let key = format!("{host}:{port}");
        let mut servers = self.servers.lock().await;
        let existing = servers.get(&key).cloned();
        let mut entry = if let Some(mut e) = existing {
            e["last_seen"] = json!(now);
            e["raw"] = json!(raw);
            if !host.is_empty() {
                e["host"] = json!(host);
                e["port"] = json!(port);
            }
            e
        } else {
            json!({
                "key": key, "host": host, "port": parsed.get("port").cloned().unwrap_or(json!(1883)),
                "callsign": callsign, "name": parsed.get("name").unwrap_or(&json!("")),
                "source": source, "first_seen": now, "last_seen": now,
                "raw": raw,
            })
        };
        for f in [
            "port",
            "online",
            "total",
            "cover_km",
            "freq",
            "height",
            "uid",
            "subtype",
            "version",
            "name",
            "s_code",
            "country",
            "status_text",
            "cert",
            "lat",
            "lon",
            "rig",
            "ant",
        ] {
            if let Some(v) = parsed.get(f) {
                if !v.is_null() {
                    entry[f] = v.clone();
                }
            }
        }
        // 若已有该服务器条目，更新中继呼号信息（保留最近一次广播的呼号）
        if let Some(cs) = parsed.get("callsign") {
            if !cs.is_null() {
                entry["callsign"] = cs.clone();
            }
        }
        servers.insert(key.clone(), entry.clone());
        self.save_locked(&servers);
        drop(servers);
        // Notify after releasing the table lock: the callback may lock
        // selected_server / reconnect MQTT and must not run under this lock.
        if let Some(cb) = self.on_upsert.lock().unwrap().clone() {
            cb(entry.clone());
        }
        Some(entry)
    }

    pub async fn remove(&self, key: &str) -> bool {
        let mut servers = self.servers.lock().await;
        let before = servers.len();
        servers.remove(key);
        servers.retain(|k, entry| {
            if k == key {
                return false;
            }
            let ek = entry.get("key").and_then(|v| v.as_str()).unwrap_or("");
            if !ek.is_empty() && ek == key {
                return false;
            }
            let h = entry.get("host").and_then(|v| v.as_str()).unwrap_or("");
            let p = entry.get("port").and_then(|v| v.as_u64()).unwrap_or(1883);
            if !h.is_empty() && format!("{h}:{p}") == key {
                return false;
            }
            true
        });
        let removed = servers.len() < before;
        if removed {
            self.save_locked(&servers);
        }
        removed
    }

    pub async fn to_list(&self) -> Vec<serde_json::Value> {
        let servers = self.servers.lock().await;
        // 只保留可连接的服务器：host 非空
        let mut list: Vec<serde_json::Value> = servers
            .values()
            .filter(|s| {
                s.get("host")
                    .and_then(|h| h.as_str())
                    .map(|h| !h.is_empty())
                    .unwrap_or(false)
            })
            .cloned()
            .collect();
        list.sort_by_key(|s| {
            let last = s.get("last_seen").and_then(|v| v.as_i64()).unwrap_or(0);
            std::cmp::Reverse(last)
        });
        list
    }

    /// 记录 FMO 用户（客户端设备）信标：client_beacon / position / status 类，
    /// 以呼号（大写）为唯一键。返回更新后的条目；无呼号则忽略。
    pub async fn upsert_client(&self, parsed: &serde_json::Value) -> Option<serde_json::Value> {
        let callsign = parsed
            .get("callsign")
            .and_then(|c| c.as_str())
            .unwrap_or("")
            .to_string();
        if callsign.is_empty() {
            return None;
        }
        let key = callsign.to_uppercase();
        let now = chrono::Utc::now().timestamp();
        let mut clients = self.clients.lock().await;
        let mut entry = if let Some(e) = clients.get(&key).cloned() {
            e
        } else {
            json!({ "callsign": key, "first_seen": now })
        };
        entry["last_seen"] = json!(now);
        entry["kind"] = parsed.get("kind").cloned().unwrap_or(json!(""));
        // STATUS 消息：按时间倒序保留最近 2 条（供用户列表「最近消息」展示）
        if parsed.get("kind").and_then(|k| k.as_str()) == Some("status") {
            if let Some(text) = parsed.get("status_text").and_then(|s| s.as_str()) {
                if !text.is_empty() {
                    let mut recent = entry
                        .get("recent")
                        .and_then(|r| r.as_array())
                        .cloned()
                        .unwrap_or_default();
                    recent.insert(0, json!({ "ts": now, "text": text }));
                    recent.truncate(2);
                    entry["recent"] = json!(recent);
                }
            }
        }
        for f in [
            "uid",
            "subtype",
            "status_text",
            "comment",
            "freq",
            "rig",
            "version",
            "lat",
            "lon",
            "height",
            "ant",
        ] {
            if let Some(v) = parsed.get(f) {
                if !v.is_null() {
                    entry[f] = v.clone();
                }
            }
        }
        clients.insert(key, entry.clone());
        // 上限保护：超过 1000 个用户时淘汰最久未见的
        if clients.len() > 1000 {
            let oldest = clients
                .iter()
                .min_by_key(|(_, v)| v.get("last_seen").and_then(|t| t.as_i64()).unwrap_or(0))
                .map(|(k, _)| k.clone());
            if let Some(k) = oldest {
                clients.remove(&k);
            }
        }
        self.save_clients_throttled(&clients);
        Some(entry)
    }

    /// 按呼号查用户条目（忽略大小写，SSID 退化匹配），供说话人位置/详情展示用。
    pub async fn find_client(&self, callsign: &str) -> Option<serde_json::Value> {
        let key = callsign.to_uppercase();
        let base = key.split('-').next().unwrap_or(&key).to_string();
        let clients = self.clients.lock().await;
        if let Some(v) = clients.get(&key) {
            return Some(v.clone());
        }
        clients
            .iter()
            .find(|(k, _)| k.split('-').next().unwrap_or(k) == base)
            .map(|(_, v)| v.clone())
    }

    /// 按呼号（忽略 SSID/大小写）在用户表/服务器表查 uid（QSO 呼叫解析目标 uid 用）
    pub async fn lookup_uid_by_callsign(&self, callsign: &str) -> Option<u32> {
        let key = callsign
            .split('-')
            .next()
            .unwrap_or(callsign)
            .to_uppercase();
        {
            let clients = self.clients.lock().await;
            for (k, v) in clients.iter() {
                let base = k.split('-').next().unwrap_or(k);
                if base == key {
                    if let Some(u) = v.get("uid").and_then(|u| u.as_u64()) {
                        return Some(u as u32);
                    }
                }
            }
        }
        let servers = self.servers.lock().await;
        for v in servers.values() {
            let cs = v.get("callsign").and_then(|c| c.as_str()).unwrap_or("");
            if cs.split('-').next().unwrap_or(cs).to_uppercase() == key {
                if let Some(u) = v.get("uid").and_then(|u| u.as_u64()) {
                    return Some(u as u32);
                }
            }
        }
        None
    }

    /// 按 uid 查服务器条目（QSO 跳台：QTHANS 的 S<服务器uid> → host/port/证书）
    pub async fn find_server_by_uid(&self, uid: u32) -> Option<serde_json::Value> {
        let servers = self.servers.lock().await;
        servers
            .values()
            .find(|v| v.get("uid").and_then(|u| u.as_u64()) == Some(uid as u64))
            .cloned()
    }

    pub async fn client_list(&self) -> Vec<serde_json::Value> {
        // 服务器（STATION 广播带 host）也会发 STATUS/位置报文，按其广播源呼号把服务器
        // 自身条目从用户表中剔除。注意只能按完整呼号（含 SSID）剔除，不能按基础呼号——
        // 服务器台长的个人设备（如 BA4SOE 的台子 BA4SOE-2）基础呼号与服务器相同，
        // 按基础呼号剔除会把台长的个人信标一起误杀。
        let servers = self.servers.lock().await;
        let mut server_calls: std::collections::HashSet<String> = std::collections::HashSet::new();
        for s in servers.values() {
            if let Some(c) = s.get("callsign").and_then(|c| c.as_str()) {
                let up = c.to_uppercase();
                if !up.is_empty() {
                    server_calls.insert(up);
                }
            }
        }
        drop(servers);
        let clients = self.clients.lock().await;
        let mut list: Vec<serde_json::Value> = clients
            .values()
            .filter(|c| {
                let cs = c
                    .get("callsign")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_uppercase();
                !cs.is_empty() && !server_calls.contains(&cs)
            })
            .cloned()
            .collect();
        list.sort_by_key(|s| {
            let last = s.get("last_seen").and_then(|v| v.as_i64()).unwrap_or(0);
            std::cmp::Reverse(last)
        });
        list
    }
}

// ---------------------------------------------------------------- APRS-IS 客户端

pub struct AprsClient {
    pub emit: EmitFn,
    pub table: Arc<ServerTable>,
    pub state: Arc<Mutex<String>>,
    pub detail: Arc<Mutex<String>>,
    pub connect_req: Arc<Mutex<Option<serde_json::Value>>>,
    pub disconnect_signal: Arc<Mutex<bool>>,
    /// 信令消息回调（QSO 引擎安装），主连接与上行连接收到的都会投递
    pub on_message: MsgCallback,
    /// 上行（发送）专用连接
    pub tx: Arc<AprsTx>,
}
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct AprsParams {
    pub host: String,
    pub port: u16,
    pub callsign: String,
    pub passcode: String,
    pub lat: f64,
    pub lon: f64,
    pub dist: f64,
}

impl AprsClient {
    pub fn new(emit: EmitFn, table: Arc<ServerTable>) -> Self {
        let on_message: MsgCallback = Arc::new(std::sync::Mutex::new(None));
        Self {
            emit: emit.clone(),
            table,
            state: Arc::new(Mutex::new("disconnected".into())),
            detail: Arc::new(Mutex::new(String::new())),
            connect_req: Arc::new(Mutex::new(None)),
            disconnect_signal: Arc::new(Mutex::new(false)),
            on_message: on_message.clone(),
            tx: Arc::new(AprsTx::new(emit, on_message)),
        }
    }

    pub async fn connect_to(&self, params: AprsParams) {
        // 有有效 passcode 时同步设置上行登录（verified 才可发送）；上行主机跟随主连接地址
        self.tx
            .set_login(&params.host, &params.callsign, &params.passcode)
            .await;
        *self.connect_req.lock().await = Some(serde_json::to_value(params).unwrap());
        *self.disconnect_signal.lock().await = false;
    }

    pub async fn disconnect(&self) {
        *self.disconnect_signal.lock().await = true;
        self.tx.clear_login().await;
    }

    async fn set_state(&self, state: &str, detail: &str) {
        *self.state.lock().await = state.to_string();
        *self.detail.lock().await = detail.to_string();
        (self.emit)(json!({"type": "aprs_state", "state": state, "detail": detail}));
    }

    pub async fn run(&self) {
        let mut backoff = 1.0f64;
        loop {
            let want_connect =
                self.connect_req.lock().await.is_some() && !*self.disconnect_signal.lock().await;
            if !want_connect {
                tokio::time::sleep(std::time::Duration::from_millis(500)).await;
                continue;
            }
            let params: AprsParams = match &*self.connect_req.lock().await {
                Some(v) => serde_json::from_value(v.clone()).unwrap_or_default(),
                None => continue,
            };
            if let Err(e) = self.session(params.clone()).await {
                self.set_state("disconnected", &format!("{e}；{backoff:.0}s 后重连"))
                    .await;
            }
            if *self.disconnect_signal.lock().await {
                self.set_state("disconnected", "用户断开").await;
                continue;
            }
            tokio::time::sleep(std::time::Duration::from_secs_f64(backoff)).await;
            backoff = (backoff * 2.0).min(60.0);
        }
    }

    async fn session(&self, p: AprsParams) -> Result<(), String> {
        self.set_state("connecting", &format!("{}:{}", p.host, p.port))
            .await;
        let addr = format!("{}:{}", p.host, p.port);
        let mut stream = TcpStream::connect(&addr).await.map_err(|e| e.to_string())?;
        stream.set_nodelay(true).ok();
        let login = if p.port == 10152 {
            format!(
                "user {} pass {} vers FMO-SIM 1.0\r\n",
                p.callsign, p.passcode
            )
        } else {
            format!(
                "user {} pass {} vers APFMO4 filter r/{}/{}/{}\r\n",
                p.callsign, p.passcode, p.lat, p.lon, p.dist
            )
        };
        stream
            .write_all(login.as_bytes())
            .await
            .map_err(|e| e.to_string())?;
        let (read_half, _write_half) = stream.into_split();
        let mut reader = BufReader::new(read_half);
        let mut line: Vec<u8> = Vec::new();
        let mut n_lines = 0usize;
        let mut n_fmo = 0usize;
        let mut t_stats = chrono::Utc::now().timestamp_millis();
        loop {
            if *self.disconnect_signal.lock().await {
                return Ok(());
            }
            line.clear();
            let n = reader
                .read_until(b'\n', &mut line)
                .await
                .map_err(|e| e.to_string())?;
            if n == 0 {
                return Err("对端关闭连接".into());
            }
            n_lines += 1;
            let bytes: Vec<u8> = line
                .iter()
                .copied()
                .filter(|b| *b != b'\r' && *b != b'\n')
                .collect();
            let raw = String::from_utf8_lossy(&bytes);
            let raw_bytes: Vec<u8> = bytes.clone();
            if raw.starts_with("# logresp") {
                let detail = raw.to_string();
                (self.emit)(
                    json!({"type": "log", "level": "info", "msg": format!("APRS-IS: {detail}")}),
                );
                if raw.contains("unverified") {
                    self.set_state("listen-only", &detail).await;
                } else if raw.contains("verified") {
                    self.set_state("verified", &detail).await;
                } else {
                    self.set_state("logged-in", &detail).await;
                }
                continue;
            }
            if raw.starts_with('#') {
                continue;
            }
            if let Some(dev) = parse_general_aprs_line(&raw_bytes) {
                self.table.upsert_aprs_device(dev);
            }
            let is_fmoish = raw.contains("FMO");
            if let Some(parsed) = parse_fmo_line(&raw_bytes) {
                n_fmo += 1;
                let source = parsed
                    .get("callsign")
                    .and_then(|c| c.as_str())
                    .unwrap_or("aprs");
                let entry = self.table.upsert(&parsed, source).await;
                let kind = parsed.get("kind").and_then(|k| k.as_str()).unwrap_or("");
                // 信令/ACK 投递给 QSO 引擎（去重由引擎负责，上行连接也会收到同一消息）
                if matches!(kind, "message" | "ack") {
                    let cb = self.on_message.lock().unwrap().clone();
                    if let Some(cb) = cb {
                        cb(parsed.clone());
                    }
                }
                match kind {
                    "status" => {
                        (self.emit)(json!({"type": "log", "level": "info",
                            "msg": format!("FMO 状态 {}: {}",
                                           parsed.get("callsign").unwrap(),
                                           parsed.get("status_text").and_then(|s| s.as_str()).unwrap_or(""))}));
                    }
                    _ if parsed.get("subtype").and_then(|s| s.as_str()) == Some("STATION") => {
                        (self.emit)(json!({"type": "log", "level": "info",
                            "msg": format!("服务器广播 {}: {} {}:{} 在线{}/{} uid={}",
                                           parsed.get("callsign").unwrap(),
                                           parsed.get("name").unwrap_or(&json!("")),
                                           parsed.get("host").unwrap_or(&json!("")),
                                           parsed.get("port").unwrap_or(&json!("")),
                                           parsed.get("online").unwrap_or(&json!("?")),
                                           parsed.get("total").unwrap_or(&json!("?")),
                                           parsed.get("uid").unwrap_or(&json!("")))}));
                    }
                    "message" => {
                        let verb = parsed.get("verb").and_then(|v| v.as_str()).unwrap_or("");
                        if verb.is_empty() {
                            // 自由文本消息（无 verb）：打 text，按字符截断 60 避免截断 UTF-8
                            let text: String = parsed
                                .get("text")
                                .and_then(|t| t.as_str())
                                .unwrap_or("")
                                .chars()
                                .take(60)
                                .collect();
                            (self.emit)(json!({"type": "log", "level": "info",
                                "msg": format!("客户端消息 {}→{}: {}",
                                               parsed.get("callsign").unwrap(),
                                               parsed.get("to").unwrap_or(&json!("")),
                                               text)}));
                        } else {
                            let fields: Vec<String> = parsed
                                .get("fields")
                                .map(|f| {
                                    f.as_array()
                                        .unwrap_or(&vec![])
                                        .iter()
                                        .filter_map(|v| v.as_str().map(|s| s.to_string()))
                                        .collect()
                                })
                                .unwrap_or_default();
                            (self.emit)(json!({"type": "log", "level": "info",
                                "msg": format!("FMO 信令 {}→{}: {} {}",
                                               parsed.get("callsign").unwrap(),
                                               parsed.get("to").unwrap_or(&json!("")),
                                               verb, fields.join(" "))}));
                        }
                    }
                    "ack" => {
                        (self.emit)(json!({"type": "log", "level": "info",
                            "msg": format!("FMO ACK {}→{} #{}",
                                           parsed.get("callsign").unwrap(),
                                           parsed.get("to").unwrap_or(&json!("")),
                                           parsed.get("msg_id").unwrap_or(&json!("")))}));
                    }
                    "client_beacon" => {
                        let comment: String = parsed
                            .get("comment")
                            .and_then(|c| c.as_str())
                            .unwrap_or("")
                            .chars()
                            .take(60)
                            .collect();
                        (self.emit)(json!({"type": "log", "level": "info",
                            "msg": format!("客户端备注 {}: {}",
                                           parsed.get("callsign").unwrap(),
                                           comment)}));
                    }
                    "broadcast" => {
                        // 客户端信标（V4 BEACON/ONLINE/VOCAL、legacy FMO-CLIENT 等）：
                        // 此类报文本就不含 host/port/U 字段，按信标格式打
                        let mut info: Vec<String> = Vec::new();
                        if let Some(uid) = parsed.get("uid").filter(|v| !v.is_null()) {
                            info.push(format!("uid={uid}"));
                        } else if let Some(s) = parsed.get("s_code").filter(|v| !v.is_null()) {
                            info.push(format!("S{s}"));
                        }
                        if let Some(f) = parsed.get("freq").filter(|v| !v.is_null()) {
                            info.push(format!("{f}MHz"));
                        }
                        if let Some(h) = parsed.get("height").filter(|v| !v.is_null()) {
                            info.push(format!("高度{h}m"));
                        }
                        if let Some(rig) = parsed.get("rig").and_then(|r| r.as_str()) {
                            if !rig.is_empty() {
                                info.push(rig.to_string());
                            }
                        }
                        let label = parsed
                            .get("subtype")
                            .and_then(|s| s.as_str())
                            .or_else(|| parsed.get("version").and_then(|v| v.as_str()))
                            .unwrap_or("");
                        let mut msg = format!(
                            "客户端信标 {} [{}]",
                            parsed.get("callsign").unwrap(),
                            label
                        );
                        if !info.is_empty() {
                            msg.push(' ');
                            msg.push_str(&info.join(" "));
                        }
                        (self.emit)(json!({"type": "log", "level": "info", "msg": msg}));
                    }
                    _ => {
                        // position（.FMO <uid>）等其余类型：按实际字段打，不假装有 host/port/U
                        (self.emit)(json!({"type": "log", "level": "info",
                            "msg": format!("FMO {} {}: uid={} {} {}",
                                           kind,
                                           parsed.get("callsign").unwrap(),
                                           parsed.get("uid").unwrap_or(&json!("")),
                                           parsed.get("lat").unwrap_or(&json!("")),
                                           parsed.get("lon").unwrap_or(&json!("")))}));
                    }
                }
                if entry.is_some() {
                    (self.emit)(json!({"type": "server_list",
                        "servers": self.table.to_list().await}));
                }
                // 用户（客户端设备）信标：client_beacon / position / status 更新用户表；
                // 另含无 host 的客户端广播（V4 BEACON、老版 FMO-CLIENT，携带 FREQ/HEIGHT/RIG/ANT）
                let no_host = parsed
                    .get("host")
                    .and_then(|h| h.as_str())
                    .map(|h| h.is_empty())
                    .unwrap_or(true);
                // 任何带位置的客户端广播（抓包证实 ONLINE/VOCAL/CQ 与 BEACON 一样带
                // =<lat><lon> 位置前缀）都刷新用户表坐标：VOCAL 是对方开口后最快到达的
                // 位置包（语音活跃事件触发），说话人距离/方位靠它秒级出现；
                // RIG/FREQ/HEIGHT 仅 BEACON（10 分钟周期）携带，属协议固有时延。
                let has_pos = parsed
                    .get("lat")
                    .and_then(|v| v.as_str())
                    .map(|s| !s.is_empty())
                    .unwrap_or(false)
                    && parsed
                        .get("lon")
                        .and_then(|v| v.as_str())
                        .map(|s| !s.is_empty())
                        .unwrap_or(false);
                let is_client_broadcast = kind == "broadcast"
                    && no_host
                    && (parsed.get("subtype").and_then(|s| s.as_str()) == Some("BEACON")
                        || parsed.get("legacy_type").and_then(|s| s.as_str())
                            == Some("FMO-CLIENT")
                        || has_pos);
                if (matches!(kind, "client_beacon" | "position" | "status") || is_client_broadcast)
                    && self.table.upsert_client(&parsed).await.is_some()
                {
                    (self.emit)(json!({"type": "client_list",
                        "clients": self.table.client_list().await}));
                }
            } else if is_fmoish {
                n_fmo += 1;
                let preview: String = raw.chars().take(150).collect();
                (self.emit)(json!({"type": "log", "level": "warn",
                    "msg": format!("FMO 未解析: {preview}")}));
            }
            let now = chrono::Utc::now().timestamp_millis();
            if now - t_stats >= 60_000 {
                t_stats = now;
                (self.emit)(json!({"type": "log", "level": "info",
                    "msg": format!("APRS 收包统计：共 {n_lines} 行，FMO 相关 {n_fmo} 条")}));
            }
        }
    }
}

// ---------------------------------------------------------------- APRS-IS 上行连接（发送专用）

/// 发送专用连接：登录 14580（不带 filter，只收发给本机呼号的消息，作为信令接收双保险）。
/// 主连接保持 10152 全馈用于全球服务器发现，两条连接互不影响。
pub struct AprsTx {
    emit: EmitFn,
    /// disconnected / connecting / verified / listen-only
    pub state: Arc<Mutex<String>>,
    /// (host, callsign, passcode)；host 跟随主连接的服务器地址配置
    login: Arc<Mutex<Option<(String, String, String)>>>,
    sender: Arc<Mutex<Option<mpsc::UnboundedSender<Vec<u8>>>>>,
    on_message: MsgCallback,
}

impl AprsTx {
    fn new(emit: EmitFn, on_message: MsgCallback) -> Self {
        Self {
            emit,
            state: Arc::new(Mutex::new("disconnected".into())),
            login: Arc::new(Mutex::new(None)),
            sender: Arc::new(Mutex::new(None)),
            on_message,
        }
    }

    pub async fn set_login(&self, host: &str, callsign: &str, passcode: &str) {
        let h = host.trim();
        let cs = callsign.trim();
        let pc = passcode.trim();
        if h.is_empty() || cs.is_empty() || pc.is_empty() || pc == "-1" {
            return;
        }
        *self.login.lock().await = Some((h.to_string(), cs.to_uppercase(), pc.to_string()));
    }

    pub async fn clear_login(&self) {
        *self.login.lock().await = None;
    }

    /// 更新上行状态并通知前端（状态不变不重复发）。
    async fn set_state(&self, s: &str) {
        let mut guard = self.state.lock().await;
        if *guard == s {
            return;
        }
        *guard = s.to_string();
        drop(guard);
        (self.emit)(json!({"type": "aprs_tx_state", "state": s}));
    }

    /// 上行发送门控：verified 才放行，否则按当前状态给出可定位的原因。
    /// 主连接（10152 全馈）只读、能收信标不代表上行（14580）可用，
    /// 某些网络只放行 10152 而拦 14580，需要把两者状态区分开。
    pub async fn gate_verified(&self) -> Result<(), String> {
        let st = self.state.lock().await.clone();
        match st.as_str() {
            "verified" => Ok(()),
            "listen-only" => {
                Err("APRS 上行登录未验证（passcode 不对），不能发送".into())
            }
            "connecting" => Err(
                "APRS 上行连接中，稍后再试；若一直连接中，可能 14580 端口被防火墙/安全软件拦截"
                    .into(),
            ),
            _ => Err(
                "APRS 上行未连接（发送端口 14580），可能 14580 端口被防火墙/安全软件拦截，详见日志"
                    .into(),
            ),
        }
    }

    /// 排队发送一行 APRS 报文（不含换行）。上行未连接/未验证时返回错误。
    pub async fn send_packet(&self, line: Vec<u8>) -> Result<(), String> {
        if *self.state.lock().await != "verified" {
            return Err("APRS 上行未验证登录（需要正确的 passcode），暂不能发送".into());
        }
        let tx = self.sender.lock().await.clone();
        match tx {
            Some(tx) => tx.send(line).map_err(|_| "APRS 上行连接已断开".into()),
            None => Err("APRS 上行未连接".into()),
        }
    }

    pub async fn run(&self) {
        let mut backoff = 1.0f64;
        loop {
            let login = self.login.lock().await.clone();
            let Some((host, cs, pc)) = login else {
                tokio::time::sleep(std::time::Duration::from_millis(500)).await;
                continue;
            };
            match self.session(&host, &cs, &pc).await {
                Ok(()) => {
                    self.set_state("disconnected").await;
                }
                Err(e) => {
                    self.set_state("disconnected").await;
                    (self.emit)(json!({"type": "log", "level": "warn",
                        "msg": format!("APRS 上行断开：{e}；{backoff:.0}s 后重连")}));
                }
            }
            *self.sender.lock().await = None;
            // 登录信息被清除（用户断开 APRS）时不再重连
            if self.login.lock().await.is_none() {
                continue;
            }
            tokio::time::sleep(std::time::Duration::from_secs_f64(backoff)).await;
            backoff = (backoff * 2.0).min(60.0);
        }
    }

    async fn session(&self, host: &str, callsign: &str, passcode: &str) -> Result<(), String> {
        self.set_state("connecting").await;
        let addr = format!("{host}:{TX_PORT}");
        let stream = TcpStream::connect(&addr).await.map_err(|e| e.to_string())?;
        stream.set_nodelay(true).ok();
        let login = format!("user {callsign} pass {passcode} vers NRL-PULSE 1.0\r\n");
        let (read_half, mut write_half) = stream.into_split();
        write_half
            .write_all(login.as_bytes())
            .await
            .map_err(|e| e.to_string())?;
        // 诊断用：记录实际上行登录的呼号/passcode 与服务器 logresp 原文，
        // 现场出现「unverified」时可直接对比身份区显示的 passcode
        (self.emit)(json!({"type": "log", "level": "info",
            "msg": format!("APRS 上行登录 {addr}：user={callsign} pass={passcode}")}));
        let (tx, mut rx) = mpsc::unbounded_channel::<Vec<u8>>();
        *self.sender.lock().await = Some(tx);
        let mut reader = BufReader::new(read_half);
        let mut line: Vec<u8> = Vec::new();
        loop {
            if self.login.lock().await.is_none() {
                return Ok(());
            }
            tokio::select! {
                n = reader.read_until(b'\n', &mut line) => {
                    let n = n.map_err(|e| e.to_string())?;
                    if n == 0 {
                        return Err("对端关闭连接".into());
                    }
                    let bytes: Vec<u8> = line.iter().copied()
                        .filter(|b| *b != b'\r' && *b != b'\n').collect();
                    line.clear();
                    let raw = String::from_utf8_lossy(&bytes);
                    if raw.starts_with("# logresp") {
                        if raw.contains("unverified") {
                            self.set_state("listen-only").await;
                            (self.emit)(json!({"type": "log", "level": "warn",
                                "msg": format!("APRS 上行登录被服务器拒绝（{raw}），QSO/广播发送不可用")}));
                        } else if raw.contains("verified") {
                            self.set_state("verified").await;
                            (self.emit)(json!({"type": "log", "level": "info",
                                "msg": "APRS 上行已验证，QSO 信令与服务器广播可发送"}));
                        }
                        continue;
                    }
                    if raw.starts_with('#') {
                        continue;
                    }
                    if let Some(parsed) = parse_fmo_line(&bytes) {
                        let kind = parsed.get("kind").and_then(|k| k.as_str()).unwrap_or("");
                        if matches!(kind, "message" | "ack") {
                            let cb = self.on_message.lock().unwrap().clone();
                            if let Some(cb) = cb {
                                cb(parsed);
                            }
                        }
                    }
                }
                pkt = rx.recv() => {
                    let Some(mut pkt) = pkt else {
                        return Ok(());
                    };
                    pkt.extend_from_slice(b"\r\n");
                    write_half.write_all(&pkt).await.map_err(|e| e.to_string())?;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {

    // 用实捕的 BA4SOE-2 ONLINE 行测解析器
    #[test]
    fn debug_ba4soe_online_parse() {
        let line = b"BA4SOE-2>APFMO4,TCPIP*,qAC,T2HK:=3346.12NF12018.20EiFMO-V4,ONLINE,CERT:imNGTU8EaHVzZXJDZXJ0GQPpZkJBNFNPRRkJRVggEzPF1bDRb04S6zGM47cWi0wUDOjEFXjRCEp-5QOsxlYaamRxwRpsRaVBWECcEamjN6XoK5X3fvf--fLQHK6rME13L1SHHlGw075WaMWoejzGrPeh3mPsx_6feyymT6moSaiMe8_HTOWFmKkI,S1121,SIG:UKwvnwaFiYqTXIGlREOThACEqJiQI7TiZGKPEk62-JIUFuyUvZ8_Q29veQ2TbPtLK6VrqEsnWUcJhXB-egM8Dw";
        let v = crate::fmo::aprs::parse_fmo_line(line);
        assert!(v.is_some(), "解析失败");
        let v = v.unwrap();
        assert_eq!(v["kind"], "broadcast");
        assert_eq!(v["subtype"], "ONLINE");
        assert_eq!(v["callsign"], "BA4SOE-2");
        assert_eq!(v["uid"], 2373);
        assert_eq!(v["lat"], "3346.12N");
        assert_eq!(v["lon"], "12018.20E");
    }

    #[tokio::test]
    async fn server_operator_personal_device_stays_in_client_list() {
        // 回归：台长 BA4SOE 的服务器（盐城FMO集群）广播不应把其个人设备 BA4SOE-2
        // 从用户列表剔除（client_list 曾按基础呼号剔除，误杀台长个人信标）
        let table = ServerTable::new(None);
        let station = parse_fmo_line(b"BA4SOE>APFMO4,TCPIP*,qAC,T2HK:=3346.12NF12018.20EiFMO-V4,STATION,CERT:eJzjYmBgYEowyMzMTAAxGQwAAf0D-g,CN,\xe7\x9b\x90\xe5\x9f\x8eFMO\xe9\x9b\x86\xe7\xbe\xa4,fmo.example.com,P1883,F100KM,U3/9,SIG:abc").unwrap();
        table.upsert(&station, "aprs").await.expect("STATION 入服务器表");
        // 服务器自己的登录公告 STATUS 会进入用户表（应被剔除）
        let status = parse_fmo_line("BA4SOE>APFMO1,TCPIP*:>盐城FMO集群,正常,在线/峰值:3/9".as_bytes()).unwrap();
        table.upsert_client(&status).await;
        // 台长个人设备的 ONLINE 信标（实捕行）
        let online = parse_fmo_line(b"BA4SOE-2>APFMO4,TCPIP*,qAC,T2HK:=3346.12NF12018.20EiFMO-V4,ONLINE,CERT:imNGTU8EaHVzZXJDZXJ0GQPpZkJBNFNPRRkJRVggEzPF1bDRb04S6zGM47cWi0wUDOjEFXjRCEp-5QOsxlYaamRxwRpsRaVBWECcEamjN6XoK5X3fvf--fLQHK6rME13L1SHHlGw075WaMWoejzGrPeh3mPsx_6feyymT6moSaiMe8_HTOWFmKkI,S1121,SIG:UKwvnwaFiYqTXIGlREOThACEqJiQI7TiZGKPEk62-JIUFuyUvZ8_Q29veQ2TbPtLK6VrqEsnWUcJhXB-egM8Dw").unwrap();
        table.upsert_client(&online).await.expect("ONLINE 入用户表");
        let list = table.client_list().await;
        assert!(
            list.iter().any(|c| c["callsign"] == "BA4SOE-2"),
            "台长个人设备 BA4SOE-2 应出现在用户列表"
        );
        assert!(
            !list.iter().any(|c| c["callsign"] == "BA4SOE"),
            "服务器自身条目 BA4SOE 不应出现在用户列表"
        );
    }
    use super::*;

    #[test]
    fn aprs_to_deg_works() {
        assert!((aprs_to_deg("3952.80N").unwrap() - 39.88).abs() < 1e-9);
        assert!((aprs_to_deg("11931.57E").unwrap() - (119.0 + 31.57 / 60.0)).abs() < 1e-9);
        assert!((aprs_to_deg("2946.37S").unwrap() + (29.0 + 46.37 / 60.0)).abs() < 1e-9);
        assert!((aprs_to_deg("07400.60W").unwrap() + 74.01).abs() < 1e-9);
        assert!(aprs_to_deg("3952.80").is_none());
        assert!(aprs_to_deg("").is_none());
        assert!(aprs_to_deg("3952.80X").is_none());
        assert!(aprs_to_deg("3961.00N").is_none(), "分 >= 60 非法");
    }

    #[test]
    fn parse_v4_station() {
        let line = b"BG9JYT>APFMO4,TCPIP*,qAC,T2FMO:=3952.80NF11931.57EiFMO-V4,STATION,CERT:eJzjYmBgYEowyMzMTAAxGQwAAf0D-g,BG9JYT,fmo.srv.ink,P1883,F500KM,U12/100,SIG:abc";
        let parsed = parse_fmo_line(line);
        assert!(parsed.is_some(), "should parse");
        let p = parsed.unwrap();
        assert_eq!(p["kind"], "broadcast");
        assert_eq!(p["version"], "FMO-V4");
        assert_eq!(p["callsign"], "BG9JYT");
    }

    #[test]
    fn parse_status() {
        let line = "BG9JYT>APFMO1,TCPIP*:>服务器在线".as_bytes();
        let parsed = parse_fmo_line(line);
        assert!(parsed.is_some());
        let p = parsed.unwrap();
        assert_eq!(p["kind"], "status");
    }

    #[test]
    fn parse_message() {
        let line = b"BG9JYT>APFMO2,TCPIP*::BG5ESN   :CALL,447{12345";
        let parsed = parse_fmo_line(line);
        assert!(parsed.is_some());
        let p = parsed.unwrap();
        assert_eq!(p["kind"], "message");
        assert_eq!(p["verb"], "CALL");
    }

    #[test]
    fn gbk_name_decode() {
        let name = gbk_decode(&[0xd7, 0xcd, 0xb2, 0xa9]);
        assert_eq!(name, "淄博");
    }

    #[test]
    fn parse_client_beacon_uid() {
        let line = b"BD4XGT>APFMO2,TCPIP*:=2946.37N10631.18E#.FMO 796 QTH\xc4\xe3\xba\xc3";
        let parsed = parse_fmo_line(line);
        assert!(parsed.is_some());
        let p = parsed.unwrap();
        assert_eq!(p["kind"], "client_beacon");
        assert_eq!(p["uid"], 796);
    }

    #[test]
    fn parse_v4_client_beacon_fields() {
        // V4 客户端信标：BEACON 子类型，携带 FREQ/HEIGHT/RIG/ANT（用户列表详情来源）
        let line = b"BI1SQH-15>APFMO4,TCPIP*,qAC,T2CS:=3953.80NF11633.56EiFMO-V4,BEACON,CERT:eJzjYmBgYEowyMzMTAAxGQwAAf0D-g,FREQ:433.2000,HEIGHT:72,RIG:TK-308,ANT:QTH,SIG:abc";
        let parsed = parse_fmo_line(line);
        assert!(parsed.is_some(), "should parse");
        let p = parsed.unwrap();
        assert_eq!(p["kind"], "broadcast");
        assert_eq!(p["subtype"], "BEACON");
        assert_eq!(p["callsign"], "BI1SQH-15");
        assert_eq!(p["freq"], 433.2);
        assert_eq!(p["height"], 72);
        assert_eq!(p["rig"], "TK-308");
        assert_eq!(p["ant"], "QTH");
        assert!(p.get("host").is_none(), "客户端信标不应有 host");
    }

    #[tokio::test]
    async fn client_beacon_broadcast_populates_user_table() {
        // 端到端：GBK 编码的 V4 BEACON 广播 → 解析 → 用户表，电台/天线等字段应完整保留
        let (rig_gbk, _, _) = encoding_rs::GBK.encode("海能达PDC580");
        let (ant_gbk, _, _) = encoding_rs::GBK.encode("北京朝阳");
        let mut line: Vec<u8> = b"BA4TCS-15>APFMO4,TCPIP*,qAC,T2CS:=3202.39NF12015.69EiFMO-V4,BEACON,CERT:eJzjYmBgYEowyMzMTAAxGQwAAf0D-g,FREQ:431.0000,HEIGHT:18,RIG:".to_vec();
        line.extend_from_slice(&rig_gbk);
        line.extend_from_slice(b",ANT:");
        line.extend_from_slice(&ant_gbk);
        line.extend_from_slice(b",SIG:abc");
        let parsed = parse_fmo_line(&line).expect("should parse");
        assert_eq!(parsed["subtype"], "BEACON");
        let table = ServerTable::new(None);
        let entry = table.upsert_client(&parsed).await.expect("应入用户表");
        assert_eq!(entry["callsign"], "BA4TCS-15");
        assert_eq!(entry["rig"], "海能达PDC580");
        assert_eq!(entry["ant"], "北京朝阳");
        assert_eq!(entry["freq"], 431.0);
        assert_eq!(entry["height"], 18);
        let list = table.client_list().await;
        assert_eq!(list.len(), 1);
        assert_eq!(list[0]["rig"], "海能达PDC580");
    }

    #[tokio::test]
    async fn clients_persist_across_restarts() {
        // 客户端缓存落盘 + 重启加载（对齐原厂 cache_4.db）：重启后 rig/freq 立即可用
        let dir = std::env::temp_dir().join(format!("fmo-clients-persist-{}", std::process::id()));
        std::fs::create_dir_all(&dir).ok();
        let path = dir.join("servers.json");
        {
            let table = ServerTable::new(Some(path.clone()));
            let beacon = parse_fmo_line(b"BI1SQH-15>APFMO4,TCPIP*,qAC,T2CS:=3953.80NF11633.56EiFMO-V4,BEACON,CERT:eJzjYmBgYEowyMzMTAAxGQwAAf0D-g,FREQ:433.2000,HEIGHT:72,RIG:TK-308,ANT:QTH,SIG:abc").unwrap();
            table.upsert_client(&beacon).await.expect("BEACON 入表");
        } // drop 后重建，模拟重启
        let table2 = ServerTable::new(Some(path));
        let e = table2.find_client("BI1SQH").await.expect("重启后条目应仍在");
        assert_eq!(e["rig"], "TK-308");
        assert_eq!(e["freq"], 433.2);
        assert_eq!(e["height"], 72);
    }

    #[tokio::test]
    async fn vocal_after_beacon_preserves_fields() {
        // BEACON 建立条目后，VOCAL/ONLINE（无 RIG/FREQ/HEIGHT）入表不得覆盖既有字段
        let table = ServerTable::new(None);
        let beacon = parse_fmo_line(b"BI1SQH-15>APFMO4,TCPIP*,qAC,T2CS:=3953.80NF11633.56EiFMO-V4,BEACON,CERT:eJzjYmBgYEowyMzMTAAxGQwAAf0D-g,FREQ:433.2000,HEIGHT:72,RIG:TK-308,ANT:QTH,SIG:abc").unwrap();
        table.upsert_client(&beacon).await.expect("BEACON 入表");
        let vocal = parse_fmo_line(b"BI1SQH-15>APFMO4,TCPIP*,qAC,T2CS:=3953.80NF11633.56EiFMO-V4,VOCAL,CERT:eJzjYmBgYEowyMzMTAAxGQwAAf0D-g,S2533,SIG:abc").unwrap();
        table.upsert_client(&vocal).await.expect("VOCAL 入表");
        let e = table.find_client("BI1SQH").await.expect("条目应在");
        assert_eq!(e["freq"], 433.2, "freq 不应丢失");
        assert_eq!(e["rig"], "TK-308", "rig 不应丢失");
        assert_eq!(e["height"], 72, "height 不应丢失");
        assert_eq!(e["ant"], "QTH", "ant 不应丢失");
        assert_eq!(e["subtype"], "VOCAL");
    }

    #[tokio::test]
    async fn server_table_dedup_by_host_port() {
        let dir = std::env::temp_dir().join(format!("fmo-table-{}", std::process::id()));
        let table = ServerTable::new(Some(dir.join("servers.json")));
        // 同一服务器（fmo.srv.ink:1883）被两个不同中继呼号广播
        let a = json!({
            "host": "fmo.srv.ink", "port": 1883, "callsign": "BG9JYT",
            "name": "测试服务器", "online": 12, "total": 100,
        });
        let b = json!({
            "host": "fmo.srv.ink", "port": 1883, "callsign": "BD4XGT",
            "name": "测试服务器", "online": 15, "total": 100,
        });
        table.upsert(&a, "aprs").await;
        table.upsert(&b, "aprs").await;
        let list = table.to_list().await;
        assert_eq!(
            list.len(),
            1,
            "同一 host:port 应去重，实际 {} 条",
            list.len()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn parse_general_aprs_positions_status_and_tocall() {
        assert_eq!(decode_aprs_tocall("APY05D"), "Yaesu FT5D");
        assert_eq!(decode_aprs_tocall("APDR16"), "APRSdroid");
        assert_eq!(decode_aprs_tocall("APAT81"), "AnyTone AT-D878");

        let pos = parse_general_aprs_line(
            b"BG6XXX-7>APY05D,TCPIP*,qAC,T2CHINA:=3113.80N/12128.20E[FT5D walking",
        )
        .expect("position packet should parse");
        assert_eq!(pos.base_call, "BG6XXX");
        assert_eq!(pos.device_model, "Yaesu FT5D");
        assert_eq!(pos.symbol_label, "手持");
        assert!(!pos.grid.is_empty());
        assert_eq!(pos.comment, "FT5D walking");

        let ts_pos = parse_general_aprs_line(
            b"BG6XXX-9>APDR16,TCPIP*:/092345z3954.00N/11624.00E>On the road",
        )
        .expect("timestamped position should parse");
        assert_eq!(ts_pos.device_model, "APRSdroid");
        assert_eq!(ts_pos.symbol_label, "车载");
        assert_eq!(ts_pos.comment, "On the road");

        let status = parse_general_aprs_line(b"BG6XXX-7>APY05D,TCPIP*:>QRV 438.500")
            .expect("status packet should parse");
        assert_eq!(status.comment, "QRV 438.500");
    }

    #[tokio::test]
    async fn find_aprs_devices_merges_multiple_ssids_and_fmo_client() {
        let table = ServerTable::new(None);
        let d1 = parse_general_aprs_line(
            b"BG6XXX-7>APY05D,TCPIP*:=3113.80N/12128.20E[Handheld",
        )
        .unwrap();
        let d2 = parse_general_aprs_line(
            b"BG6XXX-9>APDR16,TCPIP*:=3114.00N/12129.00E>Mobile",
        )
        .unwrap();
        table.upsert_aprs_device(d1);
        table.upsert_aprs_device(d2);
        let fmo_beacon = json!({
            "kind": "client_beacon",
            "callsign": "BG6XXX-1",
            "rig": "FT-7900",
            "ant": "X50",
            "freq": 438.5,
            "lat": "3113.80N",
            "lon": "12128.20E",
        });
        table.upsert_client(&fmo_beacon).await;

        let devs = table.find_aprs_devices("BG6XXX-1").await;
        assert_eq!(devs.len(), 3, "should merge 2 APRS SSIDs + 1 FMO client");
        let fmo_entry = devs.iter().find(|d| d.callsign == "BG6XXX-1").unwrap();
        assert_eq!(fmo_entry.device_model, "FMO");
        assert_eq!(fmo_entry.rig, "FT-7900");
        assert_eq!(fmo_entry.ant, "X50");
        assert_eq!(fmo_entry.freq, 438.5);
    }

    #[tokio::test]
    async fn aprs_devices_persist_across_restarts() {
        let dir = std::env::temp_dir().join(format!("fmo-aprs-persist-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let servers_path = dir.join("servers.json");
        {
            let table = ServerTable::new(Some(servers_path.clone()));
            table.watch_callsign("BG6TEST");
            let dev = parse_general_aprs_line(
                b"BG6TEST-7>APY05D,TCPIP*:=3113.80N/12128.20E[FT5D Test",
            )
            .unwrap();
            table.upsert_aprs_device(dev);
            table.save_aprs_devices_now();
        }
        {
            let reloaded = ServerTable::new(Some(servers_path));
            let devs = reloaded.find_aprs_devices("BG6TEST-1").await;
            assert_eq!(devs.len(), 1);
            assert_eq!(devs[0].callsign, "BG6TEST-7");
            assert_eq!(devs[0].device_model, "Yaesu FT5D");
            assert_eq!(devs[0].symbol_label, "手持");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn parse_general_aprs_cleans_fmo_v4_beacon_payload() {
        let line = b"BA8CLG>APFMO4,TCPIP*,qAC,T2CHINA:=3039.50N/10404.00E-FMO-V4,BEACON,CERT:imNGTU8EaHVzZXJDZXJ0GwAVKVCwTiPCZkJBOENMRxoACmCBWCC_3abc,FREQ:438.5000,HEIGHT:72,RIG:huawei 15,ANT:7,SIG:ABCDEF123456";
        let dev = parse_general_aprs_line(line).expect("FMO-V4 beacon should parse");
        assert_eq!(dev.freq, 438.5);
        assert_eq!(dev.rig, "huawei 15");
        assert_eq!(dev.ant, "7");
        assert!(!dev.comment.contains("CERT:"), "comment leaked CERT: {}", dev.comment);
        assert!(!dev.comment.contains("FMO-V4"), "comment leaked FMO-V4: {}", dev.comment);
        assert!(!dev.comment.contains("SIG:"), "comment leaked SIG: {}", dev.comment);
        assert!(dev.comment.contains("信标"), "missing subtype label: {}", dev.comment);
        assert!(dev.comment.contains("72m"), "missing height: {}", dev.comment);

        let mut legacy = AprsDeviceInfo {
            callsign: "BA8CLG".to_string(),
            base_call: "BA8CLG".to_string(),
            comment: "FMO-V4,BEACON,CERT:imNGTU8EaHVzZXJDZXJ0GwAVKVCwTiPCZkJBOENMRxoACmCBWCC_3".to_string(),
            ..Default::default()
        };
        parse_and_clean_fmo_comment(&mut legacy);
        assert!(!legacy.comment.contains("CERT:"));
        assert!(!legacy.comment.contains("FMO-V4"));
        assert!(legacy.comment.contains("信标"));
    }
}
