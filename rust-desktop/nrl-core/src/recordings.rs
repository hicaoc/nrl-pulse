use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordingItem {
    pub id: String,
    /// "NRL" | "WALL" | "FMO" | "DMR"
    pub protocol: String,
    /// "remote" | "self"
    pub side: String,
    pub callsign: String,
    pub date: String,
    pub time: String,
    pub duration_sec: f64,
    pub file_path: String,
    pub size_bytes: u64,
    #[serde(default)]
    pub waveform: Vec<f32>,
    #[serde(default)]
    pub channel: String,
    #[serde(default)]
    pub badge: String,
    #[serde(default)]
    pub codec: String,
    #[serde(default)]
    pub detail: String,
    #[serde(default)]
    pub jitter_ms: u32,
    #[serde(default)]
    pub packet_loss: f32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct RecordingMeta {
    #[serde(default)]
    channel: String,
    #[serde(default)]
    badge: String,
    #[serde(default)]
    codec: String,
    #[serde(default)]
    detail: String,
    #[serde(default)]
    jitter_ms: u32,
    #[serde(default)]
    packet_loss: f32,
}

fn meta_file_path(save_path: &str) -> PathBuf {
    recordings_root_dir(save_path).join("call_records_meta.json")
}

fn load_recording_meta_map(save_path: &str) -> std::collections::HashMap<String, RecordingMeta> {
    let path = meta_file_path(save_path);
    let Ok(text) = std::fs::read_to_string(&path) else {
        return std::collections::HashMap::new();
    };
    serde_json::from_str(&text).unwrap_or_default()
}

pub fn save_recording_meta(save_path: &str, item: &RecordingItem) {
    if item.file_path.trim().is_empty() {
        return;
    }
    if item.channel.trim().is_empty()
        && item.badge.trim().is_empty()
        && item.codec.trim().is_empty()
        && item.detail.trim().is_empty()
        && item.jitter_ms == 0
        && item.packet_loss <= 0.0
    {
        return;
    }
    let Some(fname) = Path::new(&item.file_path)
        .file_name()
        .and_then(|n| n.to_str())
    else {
        return;
    };
    let mut map = load_recording_meta_map(save_path);
    map.insert(
        fname.to_string(),
        RecordingMeta {
            channel: item.channel.clone(),
            badge: item.badge.clone(),
            codec: item.codec.clone(),
            detail: item.detail.clone(),
            jitter_ms: item.jitter_ms,
            packet_loss: item.packet_loss,
        },
    );
    if map.len() > 500 {
        let mut keys: Vec<String> = map.keys().cloned().collect();
        keys.sort();
        let excess = keys.len() - 500;
        for k in keys.into_iter().take(excess) {
            map.remove(&k);
        }
    }
    let root = recordings_root_dir(save_path);
    let _ = std::fs::create_dir_all(&root);
    let path = meta_file_path(save_path);
    let tmp = path.with_extension("tmp");
    if let Ok(text) = serde_json::to_string(&map) {
        if std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }
}

pub fn recordings_root_dir(save_path: &str) -> PathBuf {
    if save_path.trim().is_empty() {
        dirs::audio_dir().unwrap_or_else(|| PathBuf::from("."))
    } else {
        PathBuf::from(save_path.trim())
    }
}

pub fn sanitize_filename_part(s: &str) -> String {
    let cleaned: String = s
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches('_');
    if trimmed.is_empty() {
        "UNKNOWN".to_string()
    } else {
        trimmed.chars().take(32).collect()
    }
}

fn is_date_dir_name(name: &str) -> bool {
    let b = name.as_bytes();
    b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b.iter()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
}

fn format_hhmmss(raw: &str) -> String {
    if raw.len() == 6 && raw.bytes().all(|b| b.is_ascii_digit()) {
        format!("{}:{}:{}", &raw[0..2], &raw[2..4], &raw[4..6])
    } else {
        raw.to_string()
    }
}

fn parse_recording_filename(file_name: &str) -> Option<(String, String, String, String, f64)> {
    let stem = file_name
        .strip_suffix(".wav")
        .or_else(|| file_name.strip_suffix(".WAV"))?;
    let parts: Vec<&str> = stem.split('_').collect();
    if parts.len() < 3 {
        return None;
    }

    let dur_str = parts.last()?.trim_end_matches('s').trim_end_matches('S');
    let duration_sec = dur_str.parse::<f64>().unwrap_or(0.0).max(0.0);
    let time_raw = parts[parts.len() - 2];
    let time = format_hhmmss(time_raw);

    // New format: {PROTO}_{SIDE}_{CALL}-{SSID}_{HHMMSS}_{DUR}s.wav
    if parts.len() >= 5 {
        let p0 = parts[0].to_ascii_uppercase();
        let p1 = parts[1].to_ascii_uppercase();
        if matches!(p0.as_str(), "NRL" | "WALL" | "FMO" | "DMR")
            && matches!(p1.as_str(), "RX" | "TX")
        {
            let call = parts[2..parts.len() - 2].join("_");
            let side = if p1 == "TX" { "self" } else { "remote" }.to_string();
            let call_clean = call.strip_suffix("-0").unwrap_or(&call).to_string();
            return Some((p0, side, call_clean, time, duration_sec));
        }
    }

    // Legacy format: {CALL}-{SSID}_{HHMMSS}_{DUR}s.wav
    let call = parts[..parts.len() - 2].join("_");
    let call_clean = call.strip_suffix("-0").unwrap_or(&call).to_string();
    Some(("NRL".to_string(), "remote".to_string(), call_clean, time, duration_sec))
}

pub fn list_recordings(save_path: &str, max_items: usize) -> Vec<RecordingItem> {
    let root = recordings_root_dir(save_path);
    let Ok(entries) = std::fs::read_dir(&root) else {
        return Vec::new();
    };
    let meta_map = load_recording_meta_map(save_path);
    let mut out: Vec<RecordingItem> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let Some(date_name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !is_date_dir_name(date_name) {
            continue;
        }
        let Ok(files) = std::fs::read_dir(&path) else {
            continue;
        };
        for file in files.flatten() {
            let fpath = file.path();
            if !fpath.is_file() {
                continue;
            }
            let Some(fname) = fpath.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let Some((protocol, side, callsign, time, mut duration_sec)) =
                parse_recording_filename(fname)
            else {
                continue;
            };
            let size_bytes = file.metadata().map(|m| m.len()).unwrap_or(0);
            if duration_sec <= 0.0 && size_bytes > 44 {
                duration_sec = ((size_bytes - 44) as f64) / 16000.0;
            }
            let fp_str = fpath.to_string_lossy().to_string();
            let meta = meta_map.get(fname).cloned().unwrap_or_default();
            out.push(RecordingItem {
                id: fp_str.clone(),
                protocol,
                side,
                callsign,
                date: date_name.to_string(),
                time,
                duration_sec,
                file_path: fp_str,
                size_bytes,
                waveform: Vec::new(),
                channel: meta.channel,
                badge: meta.badge,
                codec: meta.codec,
                detail: meta.detail,
                jitter_ms: meta.jitter_ms,
                packet_loss: meta.packet_loss,
            });
        }
    }
    out.sort_by(|a, b| {
        b.date
            .cmp(&a.date)
            .then_with(|| b.time.cmp(&a.time))
            .then_with(|| b.file_path.cmp(&a.file_path))
    });
    if max_items > 0 && out.len() > max_items {
        out.truncate(max_items);
    }
    out
}

pub fn delete_recording_file(file_path: &str) -> Result<(), String> {
    let path = Path::new(file_path);
    if path.exists() {
        std::fs::remove_file(path).map_err(|e| format!("删除录音失败: {e}"))?;
    }
    if let Some(parent) = path.parent() {
        let _ = std::fs::remove_dir(parent); // only succeeds when empty
    }
    Ok(())
}

pub fn delete_all_recordings(
    save_path: &str,
    protocol_filter: Option<&str>,
) -> Result<usize, String> {
    let items = list_recordings(save_path, 0);
    let filter_upper = protocol_filter.map(|p| p.trim().to_ascii_uppercase());
    let mut deleted = 0usize;
    for item in items {
        if let Some(ref f) = filter_upper {
            if item.protocol != *f {
                continue;
            }
        }
        delete_recording_file(&item.file_path)?;
        deleted += 1;
    }
    Ok(deleted)
}

pub fn read_wav_pcm_8k(file_path: &str) -> Result<Vec<i16>, String> {
    let bytes = std::fs::read(file_path).map_err(|e| format!("读取录音失败: {e}"))?;
    if bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("无效的 WAV 文件格式".into());
    }
    let mut offset = 12usize;
    while offset + 8 <= bytes.len() {
        let chunk_id = &bytes[offset..offset + 4];
        let chunk_size = u32::from_le_bytes([
            bytes[offset + 4],
            bytes[offset + 5],
            bytes[offset + 6],
            bytes[offset + 7],
        ]) as usize;
        let data_start = offset + 8;
        if chunk_id == b"data" {
            let data_end = data_start.saturating_add(chunk_size).min(bytes.len());
            let slice = &bytes[data_start..data_end];
            let mut pcm = Vec::with_capacity(slice.len() / 2);
            for pair in slice.chunks_exact(2) {
                pcm.push(i16::from_le_bytes([pair[0], pair[1]]));
            }
            return Ok(pcm);
        }
        offset = data_start
            .saturating_add(chunk_size)
            .saturating_add(chunk_size % 2);
    }
    Err("WAV 文件缺少 data 块".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn write_test_wav(path: &Path, samples: &[i16]) {
        if let Some(p) = path.parent() {
            std::fs::create_dir_all(p).unwrap();
        }
        let mut f = std::fs::File::create(path).unwrap();
        let data_size = (samples.len() * 2) as u32;
        f.write_all(b"RIFF").unwrap();
        f.write_all(&(36 + data_size).to_le_bytes()).unwrap();
        f.write_all(b"WAVEfmt ").unwrap();
        f.write_all(&16u32.to_le_bytes()).unwrap();
        f.write_all(&1u16.to_le_bytes()).unwrap();
        f.write_all(&1u16.to_le_bytes()).unwrap();
        f.write_all(&8000u32.to_le_bytes()).unwrap();
        f.write_all(&16000u32.to_le_bytes()).unwrap();
        f.write_all(&2u16.to_le_bytes()).unwrap();
        f.write_all(&16u16.to_le_bytes()).unwrap();
        f.write_all(b"data").unwrap();
        f.write_all(&data_size.to_le_bytes()).unwrap();
        for s in samples {
            f.write_all(&s.to_le_bytes()).unwrap();
        }
    }

    #[test]
    fn parse_new_and_legacy_filenames() {
        let a = parse_recording_filename("FMO_RX_BG6XXX-0_190512_4.2s.wav").unwrap();
        assert_eq!(a.0, "FMO");
        assert_eq!(a.1, "remote");
        assert_eq!(a.2, "BG6XXX");
        assert_eq!(a.3, "19:05:12");
        assert!((a.4 - 4.2).abs() < 0.01);

        let b = parse_recording_filename("NRL_TX_BH4RPN-110_081230_2.5s.wav").unwrap();
        assert_eq!(b.0, "NRL");
        assert_eq!(b.1, "self");
        assert_eq!(b.2, "BH4RPN-110");

        let c = parse_recording_filename("BA4TMI-250_101112_6.0s.wav").unwrap();
        assert_eq!(c.0, "NRL");
        assert_eq!(c.1, "remote");
        assert_eq!(c.2, "BA4TMI-250");
        assert_eq!(c.3, "10:11:12");
    }

    #[test]
    fn list_read_and_delete_recordings_work() {
        let dir = std::env::temp_dir().join(format!("nrl-rec-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let root_str = dir.to_string_lossy().to_string();
        let f1 = dir.join("2027-01-02").join("NRL_RX_BG4AAA-10_120000_1.5s.wav");
        let f2 = dir.join("2027-01-02").join("FMO_TX_BH4RPN-110_120500_2.0s.wav");
        let pcm = vec![100i16, -200, 300, -400];
        write_test_wav(&f1, &pcm);
        write_test_wav(&f2, &pcm);

        let items = list_recordings(&root_str, 50);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].protocol, "FMO");
        assert_eq!(read_wav_pcm_8k(&items[0].file_path).unwrap(), pcm);

        // Protocol-filtered delete all
        let deleted_fmo = delete_all_recordings(&root_str, Some("FMO")).unwrap();
        assert_eq!(deleted_fmo, 1);
        assert_eq!(list_recordings(&root_str, 50).len(), 1);

        // Single delete removes last file and empty date folder
        delete_recording_file(&f1.to_string_lossy()).unwrap();
        assert_eq!(list_recordings(&root_str, 50).len(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
