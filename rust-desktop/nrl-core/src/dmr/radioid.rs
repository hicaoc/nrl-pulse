use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RadioIdRecord {
    pub dmr_id: u32,
    pub callsign: String,
    pub name: String,
    pub location: String,
}

#[derive(Default)]
struct RadioIdCache {
    records: HashMap<u32, RadioIdRecord>,
    by_callsign: HashMap<String, u32>,
    updated_at_ms: Option<u64>,
}

fn build_callsign_index(records: &HashMap<u32, RadioIdRecord>) -> HashMap<String, u32> {
    let mut idx = HashMap::with_capacity(records.len());
    for (id, rec) in records {
        let cs = rec.callsign.trim().to_ascii_uppercase();
        if !cs.is_empty() {
            idx.entry(cs).or_insert(*id);
        }
    }
    idx
}

pub struct RadioIdStore {
    csv_path: PathBuf,
    cache: RwLock<RadioIdCache>,
}

impl RadioIdStore {
    pub fn new(data_dir: &Path) -> Self {
        let store = Self {
            csv_path: data_dir.join("radioid.csv"),
            cache: RwLock::new(RadioIdCache::default()),
        };
        store.load_from_disk();
        store
    }

    pub fn load_from_disk(&self) {
        let Ok(content) = std::fs::read_to_string(&self.csv_path) else {
            return;
        };
        let records = parse_radioid_csv(&content);
        let updated_at_ms = std::fs::metadata(&self.csv_path)
            .ok()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as u64);
        let by_callsign = build_callsign_index(&records);
        if let Ok(mut guard) = self.cache.write() {
            guard.records = records;
            guard.by_callsign = by_callsign;
            guard.updated_at_ms = updated_at_ms;
        }
    }

    pub fn lookup(&self, dmr_id: u32) -> Option<RadioIdRecord> {
        self.cache.read().ok()?.records.get(&dmr_id).cloned()
    }

    pub fn lookup_callsign(&self, callsign: &str) -> Option<RadioIdRecord> {
        let up = callsign.trim().to_ascii_uppercase();
        if up.is_empty() {
            return None;
        }
        let guard = self.cache.read().ok()?;
        let id = guard
            .by_callsign
            .get(&up)
            .or_else(|| guard.by_callsign.get(up.split('-').next().unwrap_or("")))?;
        guard.records.get(id).cloned()
    }

    pub fn stats(&self) -> (usize, Option<u64>) {
        self.cache
            .read()
            .map(|g| (g.records.len(), g.updated_at_ms))
            .unwrap_or((0, None))
    }

    pub async fn download_and_save(&self, url: &str) -> Result<(usize, u64), String> {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(60))
            .build()
            .map_err(|e| format!("初始化 HTTP 客户端失败: {e}"))?;
        let resp = client
            .get(url.trim())
            .send()
            .await
            .map_err(|e| format!("下载 RadioID CSV 失败: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("下载 RadioID CSV 返回 HTTP {}", resp.status()));
        }
        let body = resp
            .text()
            .await
            .map_err(|e| format!("读取 RadioID CSV 内容失败: {e}"))?;
        let records = parse_radioid_csv(&body);
        if records.is_empty() {
            return Err("CSV 未解析到有效 DMR ID 记录".into());
        }
        if let Some(parent) = self.csv_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        std::fs::write(&self.csv_path, body.as_bytes())
            .map_err(|e| format!("保存 radioid.csv 失败: {e}"))?;
        let count = records.len();
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64;
        let by_callsign = build_callsign_index(&records);
        if let Ok(mut guard) = self.cache.write() {
            guard.records = records;
            guard.by_callsign = by_callsign;
            guard.updated_at_ms = Some(now_ms);
        }
        Ok((count, now_ms))
    }
}

fn parse_radioid_csv(content: &str) -> HashMap<u32, RadioIdRecord> {
    let mut map = HashMap::new();
    for (idx, line) in content.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || (idx == 0 && line.to_ascii_uppercase().starts_with("RADIO_ID")) {
            continue;
        }
        let fields = split_csv_line(line);
        if fields.len() < 2 {
            continue;
        }
        let Ok(dmr_id) = fields[0].trim().parse::<u32>() else {
            continue;
        };
        let callsign = fields[1].trim().to_uppercase();
        if dmr_id == 0 || callsign.is_empty() {
            continue;
        }
        let first = fields.get(2).map(|s| s.trim()).unwrap_or("");
        let last = fields.get(3).map(|s| s.trim()).unwrap_or("");
        let name = format!("{first} {last}").trim().to_string();
        let city = fields.get(4).map(|s| s.trim()).unwrap_or("");
        let state = fields.get(5).map(|s| s.trim()).unwrap_or("");
        let country = fields.get(6).map(|s| s.trim()).unwrap_or("");
        let loc_parts: Vec<&str> = [city, state, country]
            .into_iter()
            .filter(|p| !p.is_empty())
            .collect();
        map.insert(
            dmr_id,
            RadioIdRecord {
                dmr_id,
                callsign,
                name,
                location: loc_parts.join(", "),
            },
        );
    }
    map
}

fn split_csv_line(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                if in_quotes && chars.peek() == Some(&'"') {
                    cur.push('"');
                    chars.next();
                } else {
                    in_quotes = !in_quotes;
                }
            }
            ',' if !in_quotes => {
                out.push(std::mem::take(&mut cur));
            }
            _ => cur.push(c),
        }
    }
    out.push(cur);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_standard_radioid_csv() {
        let csv = "\
RADIO_ID,CALLSIGN,FIRST_NAME,LAST_NAME,CITY,STATE,COUNTRY
4600001,BG7XYZ,Wei,Zhang,Shenzhen,Guangdong,China
4600002,BA1ABC,\"Han\",,\"Beijing\",,China
";
        let map = parse_radioid_csv(csv);
        assert_eq!(map.len(), 2);
        let r1 = &map[&4_600_001];
        assert_eq!(r1.callsign, "BG7XYZ");
        assert_eq!(r1.name, "Wei Zhang");
        assert_eq!(r1.location, "Shenzhen, Guangdong, China");
        let r2 = &map[&4_600_002];
        assert_eq!(r2.callsign, "BA1ABC");
        assert_eq!(r2.location, "Beijing, China");
    }
}
