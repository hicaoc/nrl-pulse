use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DmrTalkgroup {
    pub id: u32,
    #[serde(default)]
    pub name: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DmrNetworkPreset {
    pub id: String,
    pub display_name: String,
    pub default_server: String,
    pub default_port: u16,
    pub hint: String,
}

pub fn network_presets() -> Vec<DmrNetworkPreset> {
    vec![
        DmrNetworkPreset {
            id: "nrl-dmr".into(),
            display_name: "NRL-DMR".into(),
            default_server: "dmr.nrlptt.com".into(),
            default_port: 62031,
            hint: "NRL DMR 爱好者网络".into(),
        },
        DmrNetworkPreset {
            id: "brandmeister".into(),
            display_name: "BrandMeister".into(),
            default_server: "4602.master.brandmeister.network".into(),
            default_port: 62031,
            hint: "全球最大 DMR 网络（需在 selfcare.brandmeister.network 注册热点密码）".into(),
        },
        DmrNetworkPreset {
            id: "freedmr".into(),
            display_name: "FreeDMR".into(),
            default_server: "freedmr.cn".into(),
            default_port: 62031,
            hint: "BrandMeister 中国镜像，协议兼容".into(),
        },
        DmrNetworkPreset {
            id: "tgif".into(),
            display_name: "TGIF".into(),
            default_server: "tgif.network".into(),
            default_port: 62031,
            hint: "TGIF 北美爱好者网络".into(),
        },
        DmrNetworkPreset {
            id: "hblink".into(),
            display_name: "HBLink (自建)".into(),
            default_server: String::new(),
            default_port: 62031,
            hint: "自建 HBLink 服务器，端口/密码自行约定".into(),
        },
        DmrNetworkPreset {
            id: "8601".into(),
            display_name: "8601 国服".into(),
            default_server: String::new(),
            default_port: 62035,
            hint: "国内 8601 私网（DMRD 55 字节）".into(),
        },
        DmrNetworkPreset {
            id: "xlx".into(),
            display_name: "XLX 反射器".into(),
            default_server: String::new(),
            default_port: 62030,
            hint: "XLX 反射器，需要选择模块字母（A-Z）".into(),
        },
    ]
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct DmrConfig {
    pub callsign: String,
    pub dmr_id: u32,
    pub password: String,
    pub server: String,
    pub port: u16,
    pub network_type: String,
    pub color_code: u8,
    pub slot: u8,
    pub slot1_talkgroup: u32,
    pub slot2_talkgroup: u32,
    pub slot1_name: String,
    pub slot2_name: String,
    pub dual_slot_monitor: bool,
    pub essid: u8,
    pub module: String,
    pub bm_options: String,
    pub favorite_talkgroups: Vec<DmrTalkgroup>,
    pub rx_play: bool,
    pub radio_id_source_url: String,
}

impl Default for DmrConfig {
    fn default() -> Self {
        Self {
            callsign: "N0CALL".into(),
            dmr_id: 0,
            password: "mmdvm".into(),
            server: "dmr.nrlptt.com".into(),
            port: 62031,
            network_type: "nrl-dmr".into(),
            color_code: 1,
            slot: 2,
            slot1_talkgroup: 4601,
            slot2_talkgroup: 46001,
            slot1_name: String::new(),
            slot2_name: String::new(),
            dual_slot_monitor: true,
            essid: 0,
            module: String::new(),
            bm_options: String::new(),
            favorite_talkgroups: vec![
                DmrTalkgroup { id: 46001, name: String::new() },
                DmrTalkgroup { id: 4601, name: String::new() },
                DmrTalkgroup { id: 46025, name: String::new() },
            ],
            rx_play: true,
            radio_id_source_url: "https://radioid.net/static/user.csv".into(),
        }
    }
}

impl DmrConfig {
    pub fn normalize(&mut self) {
        self.callsign = self.callsign.trim().to_uppercase();
        if self.callsign.is_empty() {
            self.callsign = "N0CALL".into();
        }
        self.server = self.server.trim().to_string();
        if self.port == 0 {
            self.port = 62031;
        }
        if self.color_code > 15 {
            self.color_code = 1;
        }
        self.slot = if self.slot == 1 { 1 } else { 2 };
        if self.essid > 100 {
            self.essid = 100;
        }
        self.dmr_id = self.dmr_id.min(0x00ff_ffff);
        self.slot1_talkgroup = self.slot1_talkgroup.clamp(1, 0x00ff_ffff);
        self.slot2_talkgroup = self.slot2_talkgroup.clamp(1, 0x00ff_ffff);
        self.module = self.module.trim().to_uppercase();
        if self.radio_id_source_url.trim().is_empty() {
            self.radio_id_source_url = "https://radioid.net/static/user.csv".into();
        }
        let mut cleaned: Vec<DmrTalkgroup> = Vec::new();
        for tg in self.favorite_talkgroups.drain(..) {
            if (1..=0x00ff_ffff).contains(&tg.id) && !cleaned.iter().any(|x| x.id == tg.id) {
                cleaned.push(DmrTalkgroup {
                    id: tg.id,
                    name: tg.name.trim().to_string(),
                });
            }
        }
        self.favorite_talkgroups = cleaned;
    }

    pub fn current_talkgroup(&self) -> u32 {
        if self.slot == 1 {
            self.slot1_talkgroup
        } else {
            self.slot2_talkgroup
        }
    }

    pub fn talkgroup_name(&self, tg_id: u32) -> String {
        if let Some(fav) = self.favorite_talkgroups.iter().find(|t| t.id == tg_id) {
            if !fav.name.trim().is_empty() {
                return fav.name.trim().to_string();
            }
        }
        if tg_id == self.slot1_talkgroup && !self.slot1_name.trim().is_empty() {
            return self.slot1_name.trim().to_string();
        }
        if tg_id == self.slot2_talkgroup && !self.slot2_name.trim().is_empty() {
            return self.slot2_name.trim().to_string();
        }
        String::new()
    }

    pub fn requires_reconnect(&self, next: &DmrConfig) -> bool {
        self.callsign != next.callsign
            || self.dmr_id != next.dmr_id
            || self.password != next.password
            || self.network_type != next.network_type
            || self.server != next.server
            || self.port != next.port
            || self.color_code != next.color_code
            || self.essid != next.essid
            || self.module != next.module
            || self.bm_options != next.bm_options
    }
}

pub fn load_config(data_dir: &Path) -> DmrConfig {
    let path = data_dir.join("config.json");
    let mut cfg = std::fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str::<DmrConfig>(&raw).ok())
        .unwrap_or_default();
    cfg.normalize();
    cfg
}

pub fn save_config(data_dir: &Path, cfg: &DmrConfig) -> Result<DmrConfig, String> {
    std::fs::create_dir_all(data_dir).map_err(|e| format!("创建 DMR 配置目录失败: {e}"))?;
    let mut normalized = cfg.clone();
    normalized.normalize();
    let json = serde_json::to_string_pretty(&normalized).map_err(|e| e.to_string())?;
    std::fs::write(data_dir.join("config.json"), json)
        .map_err(|e| format!("保存 DMR 配置失败: {e}"))?;
    Ok(normalized)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_and_normalize() {
        let mut cfg = DmrConfig::default();
        assert_eq!(cfg.server, "dmr.nrlptt.com");
        assert_eq!(cfg.port, 62031);
        assert_eq!(cfg.slot, 2);
        assert_eq!(cfg.current_talkgroup(), 46001);
        cfg.callsign = " bg4xxx ".into();
        cfg.slot = 9;
        cfg.essid = 150;
        cfg.favorite_talkgroups.push(DmrTalkgroup { id: 46001, name: "dup".into() });
        cfg.favorite_talkgroups.push(DmrTalkgroup { id: 0, name: "invalid".into() });
        cfg.normalize();
        assert_eq!(cfg.callsign, "BG4XXX");
        assert_eq!(cfg.slot, 2);
        assert_eq!(cfg.essid, 100);
        assert_eq!(cfg.favorite_talkgroups.len(), 3);
    }

    #[test]
    fn requires_reconnect_detects_server_and_ignores_tg_switch() {
        let a = DmrConfig::default();
        let mut b = a.clone();
        b.slot = 1;
        b.slot1_talkgroup = 46025;
        b.rx_play = false;
        assert!(!a.requires_reconnect(&b));

        b.essid = 1;
        assert!(a.requires_reconnect(&b));
    }
}
