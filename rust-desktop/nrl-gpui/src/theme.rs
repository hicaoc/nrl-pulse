use std::cell::Cell;

use gpui_kit::{Hsla, rgb, rgba};
use serde::{Deserialize, Serialize};

use crate::state::AppMode;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ThemePreset {
    // 深色系 (Dark)
    ObsidianAmber,
    EmeraldRadar,
    OceanSapphire,
    AuroraTeal,
    GraphiteSteel,
    NebulaIndigo,
    // 浅色系 (Soft Light)
    PorcelainLight,
    WarmParchment,
    MintBreeze,
    // 亮色系 (Bright Vivid)
    SkyDaylight,
    SunriseCoral,
    LavenderGlow,
}

impl ThemePreset {
    pub fn default_for_mode(mode: AppMode) -> Self {
        match mode {
            AppMode::Nrl => Self::ObsidianAmber,
            AppMode::Monitor => Self::EmeraldRadar,
            AppMode::Fmo => Self::OceanSapphire,
            AppMode::Dmr => Self::AuroraTeal,
            AppMode::Rig => Self::GraphiteSteel,
            AppMode::Serial => Self::NebulaIndigo,
        }
    }

    pub fn all_dark() -> &'static [ThemePreset] {
        &[
            Self::ObsidianAmber,
            Self::EmeraldRadar,
            Self::OceanSapphire,
            Self::AuroraTeal,
            Self::GraphiteSteel,
            Self::NebulaIndigo,
        ]
    }

    pub fn all_light() -> &'static [ThemePreset] {
        &[Self::PorcelainLight, Self::WarmParchment, Self::MintBreeze]
    }

    pub fn all_bright() -> &'static [ThemePreset] {
        &[Self::SkyDaylight, Self::SunriseCoral, Self::LavenderGlow]
    }

    pub fn is_light(self) -> bool {
        matches!(
            self,
            Self::PorcelainLight
                | Self::WarmParchment
                | Self::MintBreeze
                | Self::SkyDaylight
                | Self::SunriseCoral
                | Self::LavenderGlow
        )
    }

    pub fn label(self, zh: bool) -> &'static str {
        match self {
            Self::ObsidianAmber => if zh { "暖黑曜琥珀" } else { "Obsidian Amber" },
            Self::EmeraldRadar => if zh { "深林翡翠墨" } else { "Emerald Radar" },
            Self::OceanSapphire => if zh { "深海星蓝" } else { "Ocean Sapphire" },
            Self::AuroraTeal => if zh { "极光青黛" } else { "Aurora Teal" },
            Self::GraphiteSteel => if zh { "钨钢暖炭" } else { "Graphite Steel" },
            Self::NebulaIndigo => if zh { "星云靛紫" } else { "Nebula Indigo" },
            Self::PorcelainLight => if zh { "晨雾瓷白" } else { "Porcelain Light" },
            Self::WarmParchment => if zh { "暖米宣纸" } else { "Warm Parchment" },
            Self::MintBreeze => if zh { "薄荷浅青" } else { "Mint Breeze" },
            Self::SkyDaylight => if zh { "晴空亮蓝" } else { "Sky Daylight" },
            Self::SunriseCoral => if zh { "朝阳亮橙" } else { "Sunrise Coral" },
            Self::LavenderGlow => if zh { "薰衣草亮紫" } else { "Lavender Glow" },
        }
    }

    /// `(canvas_hex, card_hex, accent_hex)` for swatch previews.
    pub fn preview_colors(self) -> (u32, u32, u32) {
        match self {
            Self::ObsidianAmber => (0x140f0b, 0x1d1611, 0xff9157),
            Self::EmeraldRadar => (0x081310, 0x0e1e19, 0x34e88a),
            Self::OceanSapphire => (0x09111d, 0x0f1a2a, 0x5bc0ff),
            Self::AuroraTeal => (0x071316, 0x0c1d22, 0x2dd4bf),
            Self::GraphiteSteel => (0x12110e, 0x1b1914, 0xffbc1a),
            Self::NebulaIndigo => (0x0f0c19, 0x171226, 0xa78bfa),
            Self::PorcelainLight => (0xeef2f6, 0xffffff, 0x0284c7),
            Self::WarmParchment => (0xf5f0e6, 0xfffdf8, 0xd95b14),
            Self::MintBreeze => (0xe9f5f0, 0xf8fffc, 0x059669),
            Self::SkyDaylight => (0xe0f0ff, 0xf7fbff, 0x0284c7),
            Self::SunriseCoral => (0xfff0e3, 0xfffaf5, 0xea580c),
            Self::LavenderGlow => (0xefe8ff, 0xfaf7ff, 0x7c3aed),
        }
    }
}

thread_local! {
    static ACTIVE_PRESET: Cell<ThemePreset> = const { Cell::new(ThemePreset::ObsidianAmber) };
}

pub fn set_active_preset(preset: ThemePreset) {
    ACTIVE_PRESET.with(|p| p.set(preset));
}

#[allow(dead_code)]
pub fn set_active_mode(mode: AppMode) {
    set_active_preset(ThemePreset::default_for_mode(mode));
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub is_light: bool,
    pub canvas: Hsla,
    pub rail: Hsla,
    pub card: Hsla,
    pub elevated: Hsla,
    pub input_bg: Hsla,
    pub border: Hsla,
    pub border_soft: Hsla,
    pub text: Hsla,
    pub text_dim: Hsla,
    pub text_muted: Hsla,
    pub nrl: Hsla,
    pub nrl_soft: Hsla,
    pub wall: Hsla,
    pub wall_soft: Hsla,
    pub fmo: Hsla,
    pub fmo_soft: Hsla,
    pub dmr: Hsla,
    pub dmr_soft: Hsla,
    pub rig: Hsla,
    pub rig_soft: Hsla,
    pub serial: Hsla,
    pub serial_soft: Hsla,
    pub rx_nrl: Hsla,
    pub rx_nrl_soft: Hsla,
    pub rx_wall: Hsla,
    pub rx_wall_soft: Hsla,
    pub rx_fmo: Hsla,
    pub rx_fmo_soft: Hsla,
    pub rx_dmr: Hsla,
    pub rx_dmr_soft: Hsla,
    pub tx: Hsla,
    pub tx_soft: Hsla,
    pub ok: Hsla,
    pub ok_soft: Hsla,
    pub warn: Hsla,
    pub warn_soft: Hsla,
    pub offline: Hsla,
}

impl Palette {
    pub fn for_preset(preset: ThemePreset) -> Self {
        let is_light = preset.is_light();
        let (canvas, rail, card, elevated, input_bg, border, text, text_dim, text_muted) =
            match preset {
                // 暖黑曜琥珀
                ThemePreset::ObsidianAmber => (
                    0x140f0b, 0x0e0a07, 0x1d1611, 0x271e17, 0x120d0a, 0x3a2b20, 0xf3f6fb, 0xc8bbb0,
                    0x918173,
                ),
                // 深林翡翠墨
                ThemePreset::EmeraldRadar => (
                    0x081310, 0x060e0b, 0x0e1e19, 0x142922, 0x091511, 0x1e3d33, 0xf3f6fb, 0xaec8be,
                    0x6f9186,
                ),
                // 深海星蓝
                ThemePreset::OceanSapphire => (
                    0x09111d, 0x070d17, 0x0f1a2a, 0x142338, 0x0a1320, 0x1d2f45, 0xf3f6fb, 0xb0c0d4,
                    0x7489a3,
                ),
                // 极光青黛
                ThemePreset::AuroraTeal => (
                    0x071316, 0x050e10, 0x0c1d22, 0x122930, 0x081519, 0x1b3c46, 0xf3f6fb, 0xabc6ce,
                    0x6c8e99,
                ),
                // 钨钢暖炭
                ThemePreset::GraphiteSteel => (
                    0x12110e, 0x0d0c09, 0x1b1914, 0x25221b, 0x100f0c, 0x383226, 0xf3f6fb, 0xc5bfb2,
                    0x8d8678,
                ),
                // 星云靛紫
                ThemePreset::NebulaIndigo => (
                    0x0f0c19, 0x0a0812, 0x171226, 0x201934, 0x0d0a16, 0x31264f, 0xf3f6fb, 0xbdb6d4,
                    0x827aa1,
                ),
                // 晨雾瓷白 (Soft Light)
                ThemePreset::PorcelainLight => (
                    0xeef2f6, 0xe2e8f0, 0xffffff, 0xf5f7fa, 0xffffff, 0xcbd5e1, 0x0f172a, 0x334155,
                    0x64748b,
                ),
                // 暖米宣纸 (Soft Light)
                ThemePreset::WarmParchment => (
                    0xf5f0e6, 0xebe3d3, 0xfffdf8, 0xf7f2e8, 0xfffdf8, 0xd8ccb8, 0x1c1917, 0x44403c,
                    0x78716c,
                ),
                // 薄荷浅青 (Soft Light)
                ThemePreset::MintBreeze => (
                    0xe9f5f0, 0xdbf0e8, 0xf8fffc, 0xeef9f4, 0xf8fffc, 0xb8dfd0, 0x0b241d, 0x2b4c42,
                    0x587c71,
                ),
                // 晴空亮蓝 (Bright Vivid)
                ThemePreset::SkyDaylight => (
                    0xe0f0ff, 0xcfe6ff, 0xf7fbff, 0xeaf4ff, 0xf7fbff, 0x9bc8f5, 0x0c1f3a, 0x29486e,
                    0x527399,
                ),
                // 朝阳亮橙 (Bright Vivid)
                ThemePreset::SunriseCoral => (
                    0xfff0e3, 0xffe3cc, 0xfffaf5, 0xfff3e8, 0xfffaf5, 0xf2c099, 0x2a1408, 0x5c341d,
                    0x8c5c42,
                ),
                // 薰衣草亮紫 (Bright Vivid)
                ThemePreset::LavenderGlow => (
                    0xefe8ff, 0xe2d6ff, 0xfaf7ff, 0xf2ecff, 0xfaf7ff, 0xc5b0f5, 0x1a1033, 0x41316b,
                    0x6e5c99,
                ),
            };

        if is_light {
            Self {
                is_light: true,
                canvas: rgb(canvas).into(),
                rail: rgb(rail).into(),
                card: rgb(card).into(),
                elevated: rgb(elevated).into(),
                input_bg: rgb(input_bg).into(),
                border: rgb(border).into(),
                border_soft: rgba(0x0f172a1a).into(),
                text: rgb(text).into(),
                text_dim: rgb(text_dim).into(),
                text_muted: rgb(text_muted).into(),
                nrl: rgb(0xd95b14).into(),
                nrl_soft: rgba(0xd95b141f).into(),
                wall: rgb(0x059669).into(),
                wall_soft: rgba(0x0596691e).into(),
                fmo: rgb(0x0284c7).into(),
                fmo_soft: rgba(0x0284c71e).into(),
                dmr: rgb(0x0d9488).into(),
                dmr_soft: rgba(0x0d94881e).into(),
                rig: rgb(0xb45309).into(),
                rig_soft: rgba(0xb453091f).into(),
                serial: rgb(0x7c3aed).into(),
                serial_soft: rgba(0x7c3aed1e).into(),
                rx_nrl: rgb(0xc2570a).into(),
                rx_nrl_soft: rgba(0xc2570a1f).into(),
                rx_wall: rgb(0x059669).into(),
                rx_wall_soft: rgba(0x0596691e).into(),
                rx_fmo: rgb(0x0284c7).into(),
                rx_fmo_soft: rgba(0x0284c71e).into(),
                rx_dmr: rgb(0x0f766e).into(),
                rx_dmr_soft: rgba(0x0f766e1e).into(),
                tx: rgb(0xdc2626).into(),
                tx_soft: rgba(0xdc26261e).into(),
                ok: rgb(0x16a34a).into(),
                ok_soft: rgba(0x16a34a1e).into(),
                warn: rgb(0xb45309).into(),
                warn_soft: rgba(0xb453091f).into(),
                offline: rgb(0x94a3b8).into(),
            }
        } else {
            Self {
                is_light: false,
                canvas: rgb(canvas).into(),
                rail: rgb(rail).into(),
                card: rgb(card).into(),
                elevated: rgb(elevated).into(),
                input_bg: rgb(input_bg).into(),
                border: rgb(border).into(),
                border_soft: rgba(0xffffff16).into(),
                text: rgb(text).into(),
                text_dim: rgb(text_dim).into(),
                text_muted: rgb(text_muted).into(),
                nrl: rgb(0xff9157).into(),
                nrl_soft: rgba(0xff915729).into(),
                wall: rgb(0x34e88a).into(),
                wall_soft: rgba(0x34e88a24).into(),
                fmo: rgb(0x5bc0ff).into(),
                fmo_soft: rgba(0x5bc0ff29).into(),
                dmr: rgb(0x2dd4bf).into(),
                dmr_soft: rgba(0x2dd4bf29).into(),
                rig: rgb(0xffbc1a).into(),
                rig_soft: rgba(0xffbc1a29).into(),
                serial: rgb(0xa78bfa).into(),
                serial_soft: rgba(0xa78bfa26).into(),
                rx_nrl: rgb(0xffb347).into(),
                rx_nrl_soft: rgba(0xffb34726).into(),
                rx_wall: rgb(0x34e88a).into(),
                rx_wall_soft: rgba(0x34e88a24).into(),
                rx_fmo: rgb(0x5cc8ff).into(),
                rx_fmo_soft: rgba(0x5cc8ff26).into(),
                rx_dmr: rgb(0x2ee8c8).into(),
                rx_dmr_soft: rgba(0x2ee8c826).into(),
                tx: rgb(0xff453a).into(),
                tx_soft: rgba(0xff453a2e).into(),
                ok: rgb(0x32e67a).into(),
                ok_soft: rgba(0x32e67a26).into(),
                warn: rgb(0xffd36a).into(),
                warn_soft: rgba(0xffd36a26).into(),
                offline: rgb(0x4b5c73).into(),
            }
        }
    }
}

pub fn palette() -> Palette {
    ACTIVE_PRESET.with(|p| Palette::for_preset(p.get()))
}

/// Distinct incoming-call (RX) accent colors per communication mode.
/// Returns `(foreground, soft_background)`.
pub fn mode_rx_colors(mode: AppMode) -> (Hsla, Hsla) {
    let p = palette();
    match mode {
        AppMode::Nrl => (p.rx_nrl, p.rx_nrl_soft),
        AppMode::Monitor => (p.rx_wall, p.rx_wall_soft),
        AppMode::Fmo => (p.rx_fmo, p.rx_fmo_soft),
        AppMode::Dmr => (p.rx_dmr, p.rx_dmr_soft),
        AppMode::Rig | AppMode::Serial => (p.ok, p.ok_soft),
    }
}

/// Distinct semantic pill colors per audio codec / format (adapts to light/dark themes).
/// Returns `(foreground, soft_background, border)`.
pub fn codec_colors(codec: &str) -> (Hsla, Hsla, Hsla) {
    let c = codec.trim().to_uppercase();
    if palette().is_light {
        if c.contains("OPUS") {
            (rgb(0x0284c7).into(), rgba(0x0284c71e).into(), rgba(0x0284c755).into())
        } else if c.contains("711") || c.contains("ALAW") || c.contains("PCMA") || c.contains("ULAW") {
            (rgb(0xb45309).into(), rgba(0xb453091f).into(), rgba(0xb4530955).into())
        } else if c.contains("ADPCM") {
            (rgb(0xc2410c).into(), rgba(0xc2410c1e).into(), rgba(0xc2410c55).into())
        } else if c.contains("AMBE") {
            (rgb(0x7c3aed).into(), rgba(0x7c3aed1e).into(), rgba(0x7c3aed55).into())
        } else if c.contains("PCM") || c.contains("RAW") {
            (rgb(0x15803d).into(), rgba(0x15803d1e).into(), rgba(0x15803d55).into())
        } else {
            (rgb(0x475569).into(), rgba(0x4755691a).into(), rgba(0x47556944).into())
        }
    } else if c.contains("OPUS") {
        (rgb(0x38bdf8).into(), rgba(0x38bdf824).into(), rgba(0x38bdf866).into())
    } else if c.contains("711") || c.contains("ALAW") || c.contains("PCMA") || c.contains("ULAW") {
        (rgb(0xfbbf24).into(), rgba(0xfbbf2424).into(), rgba(0xfbbf2466).into())
    } else if c.contains("ADPCM") {
        (rgb(0xfb923c).into(), rgba(0xfb923c24).into(), rgba(0xfb923c66).into())
    } else if c.contains("AMBE") {
        (rgb(0xc084fc).into(), rgba(0xc084fc26).into(), rgba(0xc084fc66).into())
    } else if c.contains("PCM") || c.contains("RAW") {
        (rgb(0x4ade80).into(), rgba(0x4ade8024).into(), rgba(0x4ade8066).into())
    } else {
        (rgb(0x94a3b8).into(), rgba(0x94a3b820).into(), rgba(0x94a3b855).into())
    }
}
