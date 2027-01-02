use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, Hsla, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement,
    Styled, div, px, rgb, rgba,
};

use crate::state::{AppMode, AppState, RIG_CATALOG, RIG_VFO_STEPS, RigPotKind, RigSkin, short_id};
use crate::theme::palette;
use crate::widgets::hybrid_ptt::render_ptt_dock;
use crate::widgets::rig_controls::{
    dot_matrix_frequency, led_bar_meter, rotary_pot_knob, vfo_flywheel_dial,
};
use crate::widgets::vu_meter::vu_meter;

pub fn render_rig_view(state: &AppState, cx: &mut Context<AppState>) -> impl IntoElement + use<> {
    match state.rig.skin {
        RigSkin::RealisticPanel => render_realistic_faceplate(state, cx).into_any_element(),
        RigSkin::ModernCard => render_modern_card(state, cx).into_any_element(),
    }
}

fn s_meter_label(s: f32) -> &'static str {
    if s >= 0.92 { "S9+40" }
    else if s >= 0.80 { "S9+20" }
    else if s >= 0.68 { "S9+10" }
    else if s >= 0.56 { "S9" }
    else if s >= 0.44 { "S7" }
    else if s >= 0.30 { "S5" }
    else if s >= 0.16 { "S3" }
    else { "S1" }
}

fn render_realistic_faceplate(state: &AppState, cx: &mut Context<AppState>) -> impl IntoElement + use<> {
    let p = palette();
    let zh = state.zh();
    let r = &state.rig;
    let profile = &RIG_CATALOG[r.profile_idx.min(RIG_CATALOG.len() - 1)];
    let is_tx = state.is_mode_tx(AppMode::Rig);

    let short_ptt_tag = if r.demo_mode {
        if zh { "模拟PTT" } else { "Demo PTT" }
    } else if profile.is_yaesu {
        if zh { "网关PTT" } else { "GW PTT" }
    } else if profile.supports_soft_ptt {
        if zh { "CI-V软PTT" } else { "CI-V PTT" }
    } else if zh {
        "硬件PTT"
    } else {
        "HW PTT"
    };

    let bands: &[(&str, u64, &str)] = &[
        ("160m", 1_840_000, "LSB"),
        ("80m", 3_850_000, "LSB"),
        ("40m", 7_050_000, "LSB"),
        ("30m", 10_136_000, "USB"),
        ("20m", 14_270_000, "USB"),
        ("17m", 18_130_000, "USB"),
        ("15m", 21_270_000, "USB"),
        ("12m", 24_950_000, "USB"),
        ("10m", 28_400_000, "USB"),
        ("6m", 50_150_000, "USB"),
        ("2m", 145_000_000, "FM"),
        ("70cm", 438_500_000, "FM"),
    ];
    let modes: &[&str] = &["LSB", "USB", "AM", "CW", "RTTY", "FM"];
    let step_lbl = RIG_VFO_STEPS[r.step_index.min(RIG_VFO_STEPS.len() - 1)].0;
    let watts = profile.max_watts * r.rf_power / 100;
    let tx_watts = profile.max_watts * r.tx_power_pct / 100;
    let swr_progress = ((r.swr - 1.0) / (r.swr + 1.0)).clamp(0.0, 1.0);

    div()
        .size_full()
        .p(px(12.0))
        .flex()
        .flex_col()
        .gap(px(10.0))
        // Brushed-metal chassis frame
        .child(
            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .p(px(12.0))
                .rounded(px(16.0))
                .bg(rgb(0x161a21))
                .border_1()
                .border_color(rgb(0x3e4654))
                .flex()
                .flex_col()
                .gap(px(10.0))
                // Top brushed nameplate & hardware tool strip
                .child(
                    div()
                        .w_full()
                        .px(px(12.0))
                        .py(px(8.0))
                        .rounded(px(10.0))
                        .bg(rgb(0x1e232c))
                        .border_1()
                        .border_color(rgb(0x3a4250))
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.0))
                                        .child(
                                            div()
                                                .text_size(px(11.0))
                                                .font_weight(gpui_kit::FontWeight::EXTRA_BOLD)
                                                .text_color(rgb(0xffbc1a))
                                                .child(profile.brand.to_uppercase()),
                                        )
                                        .child(
                                            div()
                                                .text_sm()
                                                .font_weight(gpui_kit::FontWeight::EXTRA_BOLD)
                                                .text_color(rgb(0xffffff))
                                                .child(profile.model),
                                        )
                                        .when(profile.civ_addr != 0, |el| {
                                            el.child(
                                                div()
                                                    .px(px(6.0))
                                                    .py(px(1.0))
                                                    .rounded(px(4.0))
                                                    .bg(rgba(0x38bdf828))
                                                    .text_size(px(10.0))
                                                    .text_color(rgb(0x38bdf8))
                                                    .child(format!("0x{:02X}", profile.civ_addr)),
                                            )
                                        }),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(10.0))
                                        .text_size(px(10.0))
                                        .child(led_pill("PWR", if r.rig_power_on { rgb(0x32e67a).into() } else { rgb(0x475060).into() }))
                                        .child(led_pill("LINK", if r.demo_mode || state.nrl_snapshot.connection == "connected" { rgb(0x32e67a).into() } else { rgb(0x475060).into() }))
                                        .child(led_pill(if is_tx { "TX" } else { "RX" }, if is_tx { rgb(0xff453a).into() } else { rgb(0x32e67a).into() }))
                                        .when(r.demo_mode, |el| el.child(led_pill("DEMO", rgb(0x38bdf8).into())))
                                        .child(
                                            div()
                                                .text_color(if is_tx { rgb(0xff453a) } else { rgb(0x8b95a5) })
                                                .child(if is_tx {
                                                    format!("发射中 · {short_ptt_tag}")
                                                } else {
                                                    short_ptt_tag.to_string()
                                                }),
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .child(fp_tool_btn(
                                    "rig-fp-pwr-on",
                                    if zh { "⏻ 开机" } else { "⏻ ON" },
                                    r.rig_power_on,
                                    rgb(0x32e67a).into(),
                                    cx,
                                    |this, cx| this.rig_toggle("PWR_ON", cx),
                                ))
                                .child(fp_tool_btn(
                                    "rig-fp-pwr-off",
                                    if zh { "⏻ 关机" } else { "⏻ OFF" },
                                    !r.rig_power_on,
                                    rgb(0xff453a).into(),
                                    cx,
                                    |this, cx| this.rig_toggle("PWR_OFF", cx),
                                ))
                                .child(fp_tool_btn("rig-fp-demo", if zh { "演示" } else { "DEMO" }, r.demo_mode, rgb(0x38bdf8).into(), cx, |this, cx| {
                                    this.rig.demo_mode = !this.rig.demo_mode;
                                    cx.notify();
                                }))
                                .child(fp_tool_btn("rig-fp-skin", if zh { "现代卡片" } else { "CARD" }, false, rgb(0xffbc1a).into(), cx, |this, cx| {
                                    this.rig.skin = RigSkin::ModernCard;
                                    cx.notify();
                                }))
                                .child(fp_tool_btn("rig-fp-hex", "HEX", r.show_hex_console, rgb(0x32e67a).into(), cx, |this, cx| {
                                    this.rig.show_hex_console = !this.rig.show_hex_console;
                                    cx.notify();
                                }))
                                .child(fp_tool_btn("rig-fp-sync", if zh { "同步" } else { "SYNC" }, false, rgb(0x32e67a).into(), cx, |this, cx| {
                                    this.rig_push_hex_log("RX", "FE FE E0 94 03 FD (已同步演示状态)".into());
                                    cx.notify();
                                }))
                                .child(fp_tool_btn(
                                    "rig-fp-model",
                                    if r.dropdown_open { "机型 ▴" } else { "机型 ▾" },
                                    r.dropdown_open,
                                    rgb(0xffbc1a).into(),
                                    cx,
                                    |this, cx| {
                                        this.rig.dropdown_open = !this.rig.dropdown_open;
                                        cx.notify();
                                    },
                                )),
                        ),
                )
                // Dropdown model picker (12 models)
                .when(r.dropdown_open, |el| {
                    el.child(
                        div()
                            .id("rig-model-menu")
                            .w_full()
                            .max_h(px(210.0))
                            .overflow_y_scroll()
                            .p(px(8.0))
                            .rounded(px(10.0))
                            .bg(rgb(0x0c1118))
                            .border_1()
                            .border_color(rgb(0xffbc1a))
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .children(RIG_CATALOG.iter().enumerate().map(|(i, item)| {
                                let active = i == r.profile_idx;
                                div()
                                    .id(short_id("rig-fp-opt", i))
                                    .px(px(10.0))
                                    .py(px(6.0))
                                    .rounded(px(7.0))
                                    .cursor_pointer()
                                    .flex()
                                    .justify_between()
                                    .items_center()
                                    .bg(if active { rgba(0xffbc1a24) } else { rgba(0xffffff08) })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.rig_select_profile(i, cx);
                                    }))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(8.0))
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .font_weight(gpui_kit::FontWeight::BOLD)
                                                    .text_color(if active { Hsla::from(rgb(0xffbc1a)) } else { p.text })
                                                    .child(format!("{} {}", item.brand, item.model)),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(10.0))
                                                    .text_color(p.text_muted)
                                                    .child(item.subtitle),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(8.0))
                                            .when(item.civ_addr != 0, |x| {
                                                x.child(
                                                    div()
                                                        .text_size(px(10.0))
                                                        .text_color(rgb(0x38bdf8))
                                                        .child(format!("0x{:02X}", item.civ_addr)),
                                                )
                                            })
                                            .when(active, |x| {
                                                x.child(div().text_xs().text_color(rgb(0xffbc1a)).child("✓"))
                                            }),
                                    )
                            })),
                    )
                })
                // Widescreen 2-column hardware faceplate body
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .flex()
                        .flex_row()
                        .gap(px(12.0))
                        // LEFT COLUMN: Bezel LCD + VFO Flywheel Deck + Rotator/Switch Card
                        .child(
                            div()
                                .id("rig-fp-left-scroll")
                                .flex_1()
                                .min_w(px(460.0))
                                .h_full()
                                .min_h_0()
                                .overflow_y_scroll()
                                .flex()
                                .flex_col()
                                .gap(px(10.0))
                                // LCD Bezel with 4 corner screws
                                .child(
                                    div()
                                        .flex_shrink_0()
                                        .relative()
                                        .p(px(10.0))
                                        .rounded(px(12.0))
                                        .bg(rgb(0x1b2029))
                                        .border_1()
                                        .border_color(rgb(0x3e4654))
                                        .child(screw(5.0, 5.0, false, false))
                                        .child(screw(5.0, 5.0, true, false))
                                        .child(screw(5.0, 5.0, false, true))
                                        .child(screw(5.0, 5.0, true, true))
                                        // Black OLED LCD interior
                                        .child(
                                            div()
                                                .p(px(12.0))
                                                .rounded(px(9.0))
                                                .bg(rgb(0x070b0e))
                                                .border_1()
                                                .border_color(rgb(0x2d3440))
                                                .flex()
                                                .flex_col()
                                                .gap(px(8.0))
                                                // Top LCD status flags
                                                .child(
                                                    div()
                                                        .flex()
                                                        .justify_between()
                                                        .items_center()
                                                        .child(
                                                            div()
                                                                .flex()
                                                                .gap(px(5.0))
                                                                .child(lcd_flag("VFO A", rgb(0x38bdf8).into()))
                                                                .child(lcd_flag(
                                                                    if r.data_mode { "DATA" } else { r.mode.as_str() },
                                                                    if is_tx { rgb(0xff453a).into() } else { rgb(0xffbc1a).into() },
                                                                ))
                                                                .when(profile.supports_filter, |el| el.child(lcd_flag("FIL1", rgb(0x32e67a).into())))
                                                                .when(r.split_on, |el| el.child(lcd_flag("SPLIT", rgb(0xff453a).into())))
                                                                .when(r.preamp > 0, |el| el.child(lcd_flag("PRE", rgb(0xffbc1a).into())))
                                                                .when(r.att > 0, |el| el.child(lcd_flag("ATT", rgb(0xffbc1a).into())))
                                                                .when(r.nr, |el| el.child(lcd_flag("NR", rgb(0x32e67a).into())))
                                                                .when(r.nb, |el| el.child(lcd_flag("NB", rgb(0x32e67a).into())))
                                                                .when(r.tuner, |el| el.child(lcd_flag("ATU", rgb(0x38bdf8).into()))),
                                                        )
                                                        .child(
                                                            div()
                                                                .flex()
                                                                .gap(px(6.0))
                                                                .child(
                                                                    div()
                                                                        .px(px(6.0))
                                                                        .py(px(1.5))
                                                                        .rounded(px(3.0))
                                                                        .bg(rgb(0x141b22))
                                                                        .text_size(px(9.0))
                                                                        .text_color(if r.sql_open { rgb(0x32e67a) } else { rgb(0x6b7688) })
                                                                        .child(if r.sql_open { "SQL" } else { "MUTE" }),
                                                                )
                                                                .child(
                                                                    div()
                                                                        .px(px(6.0))
                                                                        .py(px(1.5))
                                                                        .rounded(px(3.0))
                                                                        .bg(if is_tx { rgba(0xff453a28) } else { rgba(0xffbc1a24) })
                                                                        .text_size(px(10.0))
                                                                        .font_weight(gpui_kit::FontWeight::EXTRA_BOLD)
                                                                        .text_color(if is_tx { rgb(0xff453a) } else { rgb(0xffbc1a) })
                                                                        .child(if is_tx {
                                                                            format!("PO {tx_watts}W")
                                                                        } else {
                                                                            s_meter_label(r.s_meter).to_string()
                                                                        }),
                                                                ),
                                                        ),
                                                )
                                                // 5x7 Dot-Matrix Frequency Readout
                                                .child(dot_matrix_frequency(
                                                    r.frequency_hz,
                                                    if is_tx { rgb(0xff453a).into() } else { rgb(0xffbc1a).into() },
                                                    r.tuning_seg,
                                                    cx,
                                                ))
                                                // VFO B (right-aligned frequency) + micro keys
                                                .child(
                                                    div()
                                                        .flex()
                                                        .justify_between()
                                                        .items_center()
                                                        .child(
                                                            div()
                                                                .flex()
                                                                .gap(px(5.0))
                                                                .child(micro_btn("rig-ab", "A/B", false, cx, "SWAP"))
                                                                .child(micro_btn("rig-aeqb", "A=B", false, cx, "EQ"))
                                                                .child(micro_btn("rig-spl", "SPL", r.split_on, cx, "SPLIT")),
                                                        )
                                                        .child(
                                                            div()
                                                                .text_xs()
                                                                .text_color(rgba(0x32e67ad8))
                                                                .child(format!(
                                                                    "B {:>3}.{:03}.{:03} {}",
                                                                    r.vfo_b_hz / 1_000_000,
                                                                    (r.vfo_b_hz % 1_000_000) / 1_000,
                                                                    r.vfo_b_hz % 1_000,
                                                                    r.vfo_b_mode
                                                                )),
                                                        ),
                                                )
                                                .child(div().w_full().h(px(1.0)).bg(rgb(0x1f2730)))
                                                // 24-segment LED S-METER
                                                .child(
                                                    div()
                                                        .flex()
                                                        .items_center()
                                                        .gap(px(8.0))
                                                        .child(div().text_size(px(9.0)).font_weight(gpui_kit::FontWeight::BOLD).text_color(rgb(0x6b7688)).child("S-METER"))
                                                        .child(div().flex_1().child(led_bar_meter(24, r.s_meter, "S", 9.0)))
                                                        .child(div().w(px(42.0)).text_size(px(10.0)).font_weight(gpui_kit::FontWeight::EXTRA_BOLD).text_color(rgb(0xffbc1a)).child(s_meter_label(r.s_meter))),
                                                )
                                                // 3-col 12-segment TX LED meters
                                                .child(
                                                    div()
                                                        .flex()
                                                        .flex_row()
                                                        .gap(px(12.0))
                                                        .child(tx_led_col("PWR", format!("{tx_watts}W"), r.tx_power_pct as f32 / 100.0, "PWR", rgb(0xffbc1a).into()))
                                                        .child(tx_led_col("SWR", format!("{:.1}", r.swr), swr_progress, "SWR", if r.swr >= 2.0 { rgb(0xff453a).into() } else { rgb(0x38bdf8).into() }))
                                                        .child(tx_led_col("ALC", format!("{}%", r.alc_pct), r.alc_pct as f32 / 100.0, "ALC", rgb(0xc084fc).into())),
                                                ),
                                        ),
                                )
                                // VFO Flywheel Metal Dial Deck
                                .child(
                                    div()
                                        .flex_shrink_0()
                                        .px(px(12.0))
                                        .py(px(10.0))
                                        .rounded(px(12.0))
                                        .bg(rgb(0x181c23))
                                        .border_1()
                                        .border_color(rgb(0x3e4654))
                                        .flex()
                                        .flex_col()
                                        .gap(px(8.0))
                                        // STEP Strip
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(6.0))
                                                .flex_wrap()
                                                .child(div().text_size(px(9.0)).font_weight(gpui_kit::FontWeight::BOLD).text_color(rgb(0x6b7688)).child("STEP"))
                                                .children(RIG_VFO_STEPS.iter().enumerate().map(|(i, (lbl, _, seg))| {
                                                    let active = r.step_index == i;
                                                    let seg = *seg;
                                                    hw_key(short_id("rig-step", i), lbl, active, rgb(0xffbc1a).into(), cx, move |this, cx| {
                                                        this.rig.step_index = i;
                                                        this.rig.tuning_seg = seg;
                                                        cx.notify();
                                                    })
                                                })),
                                        )
                                        // Flywheel Dial + flanking hardware round keys
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .justify_evenly()
                                                .gap(px(14.0))
                                                .child(
                                                    div()
                                                        .flex()
                                                        .flex_col()
                                                        .gap(px(10.0))
                                                        .child(dial_side_btn("rig-d-step", "STEP", step_lbl, true, rgb(0x38bdf8).into(), cx, |this, cx| {
                                                            let next = (this.rig.step_index + 1) % RIG_VFO_STEPS.len();
                                                            this.rig.step_index = next;
                                                            this.rig.tuning_seg = RIG_VFO_STEPS[next].2;
                                                            cx.notify();
                                                        }))
                                                        .child(dial_side_btn("rig-d-minus", "FINE", "−", false, rgb(0x38bdf8).into(), cx, |this, cx| {
                                                            this.rig_step_freq(-1, cx);
                                                        })),
                                                )
                                                .child(vfo_flywheel_dial(r.dial_angle_deg, r.dial_locked, is_tx, cx))
                                                .child(
                                                    div()
                                                        .flex()
                                                        .flex_col()
                                                        .gap(px(10.0))
                                                        .child(dial_side_btn(
                                                            "rig-d-lock",
                                                            "DIAL",
                                                            if r.dial_locked { "LOCK" } else { "FREE" },
                                                            r.dial_locked,
                                                            rgb(0xffbc1a).into(),
                                                            cx,
                                                            |this, cx| {
                                                                this.rig.dial_locked = !this.rig.dial_locked;
                                                                cx.notify();
                                                            },
                                                        ))
                                                        .child(dial_side_btn("rig-d-plus", "FINE", "+", false, rgb(0x38bdf8).into(), cx, |this, cx| {
                                                            this.rig_step_freq(1, cx);
                                                        })),
                                                ),
                                        ),
                                )
                                // 3x2 Rotary Potentiometer Knobs Deck
                                .child(
                                    div()
                                        .flex_shrink_0()
                                        .p(px(12.0))
                                        .rounded(px(12.0))
                                        .bg(rgb(0x181c23))
                                        .border_1()
                                        .border_color(rgb(0x3e4654))
                                        .flex()
                                        .flex_col()
                                        .gap(px(8.0))
                                        .child(
                                            div()
                                                .flex()
                                                .justify_between()
                                                .child(div().text_size(px(9.0)).font_weight(gpui_kit::FontWeight::BOLD).text_color(rgb(0x6b7688)).child("LEVEL / GAIN CONTROLS · 上下拖动或滚轮调节")),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .justify_around()
                                                .child(rotary_pot_knob("pot-pwr", RigPotKind::RfPower, if zh { "功率 PWR" } else { "RF PWR" }, r.rf_power, format!("{}%·{watts}W", r.rf_power), rgb(0xffbc1a).into(), cx))
                                                .child(rotary_pot_knob("pot-af", RigPotKind::AfGain, if zh { "音量 AF" } else { "AF GAIN" }, r.af_gain, format!("{}%", r.af_gain), rgb(0x32e67a).into(), cx))
                                                .child(rotary_pot_knob("pot-rf", RigPotKind::RfGain, if zh { "增益 RF" } else { "RF GAIN" }, r.rf_gain, format!("{}%", r.rf_gain), rgb(0x38bdf8).into(), cx)),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .justify_around()
                                                .child(rotary_pot_knob("pot-sql", RigPotKind::Sql, if zh { "静噪 SQL" } else { "SQL" }, r.sql, format!("{}%", r.sql), rgb(0x60a5fa).into(), cx))
                                                .child(rotary_pot_knob("pot-mic", RigPotKind::MicGain, if zh { "话筒 MIC" } else { "MIC GAIN" }, r.mic_gain, format!("{}%", r.mic_gain), rgb(0xff453a).into(), cx))
                                                .child(rotary_pot_knob("pot-nr", RigPotKind::NrLevel, if zh { "降噪 NR" } else { "NR LVL" }, r.nr_level, format!("{}%", r.nr_level), rgb(0xc084fc).into(), cx)),
                                        ),
                                ),
                        )
                        // RIGHT COLUMN: LED Key Matrix + Rotator/Switch Card + CW Card (+ optional HEX)
                        .child(
                            div()
                                .id("rig-fp-right-scroll")
                                .flex_1()
                                .min_w(px(420.0))
                                .max_w(px(580.0))
                                .h_full()
                                .min_h_0()
                                .overflow_y_scroll()
                                .flex()
                                .flex_col()
                                .gap(px(10.0))
                                // Hardware LED Key Matrix Deck
                                .child(
                                    div()
                                        .flex_shrink_0()
                                        .p(px(12.0))
                                        .rounded(px(12.0))
                                        .bg(rgb(0x181c23))
                                        .border_1()
                                        .border_color(rgb(0x3e4654))
                                        .flex()
                                        .flex_col()
                                        .gap(px(8.0))
                                        .child(div().text_size(px(9.0)).font_weight(gpui_kit::FontWeight::BOLD).text_color(rgb(0x6b7688)).child("BAND"))
                                        .child(
                                            div()
                                                .flex()
                                                .flex_wrap()
                                                .gap(px(6.0))
                                                .children(bands.iter().enumerate().map(|(i, (lbl, fhz, def_m))| {
                                                    let active = r.frequency_hz.abs_diff(*fhz) < 500_000;
                                                    let fhz = *fhz;
                                                    let def_m = *def_m;
                                                    hw_key(short_id("rig-bnd", i), lbl, active, rgb(0x38bdf8).into(), cx, move |this, cx| {
                                                        this.rig_set_freq(fhz, cx);
                                                        this.rig_set_mode(def_m, cx);
                                                    })
                                                })),
                                        )
                                        .child(div().pt(px(4.0)).text_size(px(9.0)).font_weight(gpui_kit::FontWeight::BOLD).text_color(rgb(0x6b7688)).child("MODE"))
                                        .child(
                                            div()
                                                .flex()
                                                .flex_wrap()
                                                .gap(px(6.0))
                                                .children(modes.iter().enumerate().map(|(i, m)| {
                                                    let active = r.mode == *m;
                                                    let m = *m;
                                                    hw_key(short_id("rig-md", i), m, active, rgb(0xffbc1a).into(), cx, move |this, cx| {
                                                        this.rig_set_mode(m, cx);
                                                    })
                                                }))
                                                .child(hw_key("rig-data", "DATA", r.data_mode, rgb(0x32e67a).into(), cx, |this, cx| this.rig_toggle("DATA", cx))),
                                        )
                                        .child(
                                            div()
                                                .pt(px(4.0))
                                                .flex()
                                                .justify_between()
                                                .items_center()
                                                .child(div().text_size(px(9.0)).font_weight(gpui_kit::FontWeight::BOLD).text_color(rgb(0x6b7688)).child("FUNCTIONS"))
                                                .child(
                                                    div()
                                                        .flex()
                                                        .gap(px(6.0))
                                                        .child(hw_key("rig-pon", "PWR ON", r.rig_power_on, rgb(0x32e67a).into(), cx, |this, cx| this.rig_toggle("PWR_ON", cx)))
                                                        .child(hw_key("rig-poff", "OFF", !r.rig_power_on, rgb(0xff453a).into(), cx, |this, cx| this.rig_toggle("PWR_OFF", cx))),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .flex_wrap()
                                                .gap(px(6.0))
                                                .child(hw_key("rig-pre", match r.preamp { 0 => "PRE", 1 => "PRE1", _ => "PRE2" }, r.preamp > 0, rgb(0x32e67a).into(), cx, |this, cx| this.rig_toggle("PRE", cx)))
                                                .child(hw_key("rig-att", if r.att > 0 { "ATT 20" } else { "ATT" }, r.att > 0, rgb(0x32e67a).into(), cx, |this, cx| this.rig_toggle("ATT", cx)))
                                                .child(hw_key("rig-agc", match r.agc { 1 => "AGC F", 2 => "AGC M", _ => "AGC S" }, true, rgb(0x32e67a).into(), cx, |this, cx| this.rig_toggle("AGC", cx)))
                                                .child(hw_key("rig-nb", "NB", r.nb, rgb(0x32e67a).into(), cx, |this, cx| this.rig_toggle("NB", cx)))
                                                .child(hw_key("rig-nr", "NR", r.nr, rgb(0x32e67a).into(), cx, |this, cx| this.rig_toggle("NR", cx)))
                                                .child(hw_key("rig-anf", "ANF", r.anf, rgb(0x32e67a).into(), cx, |this, cx| this.rig_toggle("ANF", cx)))
                                                .child(hw_key("rig-cmp", "COMP", r.comp, rgb(0x32e67a).into(), cx, |this, cx| this.rig_toggle("COMP", cx)))
                                                .child(hw_key("rig-vox", "VOX", r.vox, rgb(0x32e67a).into(), cx, |this, cx| this.rig_toggle("VOX", cx)))
                                                .child(hw_key("rig-bkin", "BK-IN", r.bk_in, rgb(0x32e67a).into(), cx, |this, cx| this.rig_toggle("BK_IN", cx)))
                                                .when(profile.supports_tuner, |el| {
                                                    el.child(hw_key("rig-atu", if r.tuner { "ATU ON" } else { "ATU" }, r.tuner, rgb(0x32e67a).into(), cx, |this, cx| this.rig_toggle("ATU", cx)))
                                                        .child(hw_key("rig-tune", if r.tuning { "TUNING" } else { "TUNE" }, r.tuning, rgb(0xffbc1a).into(), cx, |this, cx| this.rig_toggle("TUNE", cx)))
                                                }),
                                        ),
                                )
                                .child(render_rig_rotator_switch_card(state, true, zh, cx))
                                .child(render_rig_cw_card(state, true, zh, cx))
                                // Optional collapsible HEX console
                                .when(r.show_hex_console, |el| {
                                    el.child(
                                        div()
                                            .flex_shrink_0()
                                            .h(px(120.0))
                                            .p(px(10.0))
                                            .rounded(px(10.0))
                                            .bg(rgb(0x070b0e))
                                            .border_1()
                                            .border_color(rgb(0x2d3440))
                                            .flex()
                                            .flex_col()
                                            .gap(px(4.0))
                                            .child(
                                                div()
                                                    .flex()
                                                    .justify_between()
                                                    .child(div().text_size(px(9.0)).font_weight(gpui_kit::FontWeight::BOLD).text_color(rgb(0x6b7688)).child("CI-V / CAT HEX MONITOR"))
                                                    .child(
                                                        div()
                                                            .id("rig-hex-clear")
                                                            .cursor_pointer()
                                                            .text_size(px(9.0))
                                                            .text_color(rgb(0x38bdf8))
                                                            .on_click(cx.listener(|this, _, _, cx| {
                                                                this.rig.hex_logs.clear();
                                                                cx.notify();
                                                            }))
                                                            .child("CLEAR"),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .id("rig-hex-scroll")
                                                    .flex_1()
                                                    .overflow_y_scroll()
                                                    .flex()
                                                    .flex_col()
                                                    .gap(px(2.0))
                                                    .children(r.hex_logs.iter().rev().take(30).map(|(t, d, txt)| {
                                                        let col: Hsla = match d.as_str() {
                                                            "TX" => rgb(0xffbc1a).into(),
                                                            "RX" => rgb(0x32e67a).into(),
                                                            _ => rgb(0x38bdf8).into(),
                                                        };
                                                        div()
                                                            .text_size(px(10.0))
                                                            .text_color(col)
                                                            .child(format!("{t} [{d}] {txt}"))
                                                    })),
                                            ),
                                    )
                                }),
                        ),
                ),
        )
        // Compact desktop metal PTT dock (never stretched full-width!)
        .child(render_ptt_dock(
            "rig-ptt-btn",
            "nrl",
            is_tx,
            true,
            p.rig,
            if is_tx {
                format!("{} · {short_ptt_tag}", if zh { "正在发射 (TX ON AIR)" } else { "TX ON AIR" })
            } else {
                format!("{} · {} {}", if zh { "待机守候 (RX)" } else { "STANDBY (RX)" }, profile.brand, profile.model)
            },
            format!(
                "{} · {}",
                short_ptt_tag,
                if zh { "按住发射松开停 / 轻按锁定发射" } else { "Hold to TX / Tap to Lock" }
            ),
            if is_tx { r.tx_power_pct as f32 / 100.0 } else { 0.0 },
            if zh { "按住 / 轻按 PTT".into() } else { "HOLD / TAP PTT".into() },
            if zh { "发射中 · 轻按结束".into() } else { "TX ON AIR · STOP".into() },
            cx,
        ))
}

fn render_modern_card(state: &AppState, cx: &mut Context<AppState>) -> impl IntoElement + use<> {
    let p = palette();
    let zh = state.zh();
    let r = &state.rig;
    let profile = &RIG_CATALOG[r.profile_idx.min(RIG_CATALOG.len() - 1)];
    let is_tx = state.is_mode_tx(AppMode::Rig);

    let short_ptt_tag = if r.demo_mode {
        if zh { "模拟PTT" } else { "Demo PTT" }
    } else if profile.is_yaesu {
        if zh { "网关PTT" } else { "GW PTT" }
    } else if profile.supports_soft_ptt {
        if zh { "CI-V软PTT" } else { "CI-V PTT" }
    } else if zh {
        "硬件PTT"
    } else {
        "HW PTT"
    };

    let bands: &[(&str, u64, &str)] = &[
        ("160m", 1_840_000, "LSB"),
        ("80m", 3_850_000, "LSB"),
        ("40m", 7_050_000, "LSB"),
        ("30m", 10_136_000, "USB"),
        ("20m", 14_270_000, "USB"),
        ("17m", 18_130_000, "USB"),
        ("15m", 21_270_000, "USB"),
        ("12m", 24_950_000, "USB"),
        ("10m", 28_400_000, "USB"),
        ("6m", 50_150_000, "USB"),
        ("2m", 145_000_000, "FM"),
        ("70cm", 438_500_000, "FM"),
    ];
    let modes: &[&str] = &["LSB", "USB", "AM", "CW", "RTTY", "FM"];
    let step_lbl = RIG_VFO_STEPS[r.step_index.min(RIG_VFO_STEPS.len() - 1)].0;
    let watts = profile.max_watts * r.rf_power / 100;
    let tx_watts = profile.max_watts * r.tx_power_pct / 100;
    let swr_progress = ((r.swr - 1.0) / (r.swr + 1.0)).clamp(0.0, 1.0);
    let link_on = r.demo_mode || state.nrl_snapshot.connection == "connected";

    div()
        .size_full()
        .p(px(12.0))
        .flex()
        .flex_col()
        .gap(px(10.0))
        // Header bar card
        .child(
            div()
                .w_full()
                .px(px(14.0))
                .py(px(9.0))
                .rounded(px(14.0))
                .bg(p.card)
                .border_1()
                .border_color(p.border)
                .flex()
                .items_center()
                .justify_between()
                .gap(px(10.0))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(3.0))
                        .min_w_0()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .px(px(6.0))
                                        .py(px(1.5))
                                        .rounded(px(5.0))
                                        .bg(p.rig_soft)
                                        .text_size(px(10.5))
                                        .font_weight(gpui_kit::FontWeight::EXTRA_BOLD)
                                        .text_color(p.rig)
                                        .child(profile.brand.to_uppercase()),
                                )
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(gpui_kit::FontWeight::EXTRA_BOLD)
                                        .text_color(p.text)
                                        .child(profile.model),
                                )
                                .when(profile.civ_addr != 0, |el| {
                                    el.child(
                                        div()
                                            .px(px(6.0))
                                            .py(px(1.0))
                                            .rounded(px(5.0))
                                            .bg(p.elevated)
                                            .border_1()
                                            .border_color(p.border_soft)
                                            .text_size(px(10.0))
                                            .text_color(p.fmo)
                                            .child(format!("0x{:02X}", profile.civ_addr)),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .text_size(px(10.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(4.0))
                                        .child(div().w(px(6.0)).h(px(6.0)).rounded_full().bg(if link_on { p.ok } else { p.offline }))
                                        .child(div().font_weight(gpui_kit::FontWeight::BOLD).text_color(p.text_dim).child("LINK")),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(4.0))
                                        .child(div().w(px(6.0)).h(px(6.0)).rounded_full().bg(if is_tx { p.tx } else { p.ok }))
                                        .child(div().font_weight(gpui_kit::FontWeight::BOLD).text_color(if is_tx { p.tx } else { p.text_dim }).child(if is_tx { "TX" } else { "RX" })),
                                )
                                .when(r.demo_mode, |el| {
                                    el.child(
                                        div()
                                            .px(px(5.0))
                                            .py(px(0.5))
                                            .rounded(px(4.0))
                                            .bg(p.fmo_soft)
                                            .text_size(px(9.5))
                                            .font_weight(gpui_kit::FontWeight::BOLD)
                                            .text_color(p.fmo)
                                            .child("DEMO"),
                                    )
                                })
                                .child(
                                    div()
                                        .text_color(if is_tx { p.tx } else { p.text_muted })
                                        .child(if is_tx {
                                            format!("发射中 · {short_ptt_tag}")
                                        } else {
                                            short_ptt_tag.to_string()
                                        }),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .flex_shrink_0()
                        .child(card_tool_btn(
                            "rig-card-top-pon",
                            if zh { "⏻ 开机" } else { "⏻ ON" },
                            r.rig_power_on,
                            p.ok,
                            cx,
                            |this, cx| this.rig_toggle("PWR_ON", cx),
                        ))
                        .child(card_tool_btn(
                            "rig-card-top-poff",
                            if zh { "⏻ 关机" } else { "⏻ OFF" },
                            !r.rig_power_on,
                            p.tx,
                            cx,
                            |this, cx| this.rig_toggle("PWR_OFF", cx),
                        ))
                        .child(card_tool_btn("rig-card-demo", if zh { "演示" } else { "DEMO" }, r.demo_mode, p.fmo, cx, |this, cx| {
                            this.rig.demo_mode = !this.rig.demo_mode;
                            cx.notify();
                        }))
                        .child(card_tool_btn("rig-card-skin", if zh { "仿真仪表" } else { "Realistic" }, true, p.rig, cx, |this, cx| {
                            this.rig.skin = RigSkin::RealisticPanel;
                            cx.notify();
                        }))
                        .child(card_tool_btn("rig-card-hex", "HEX", r.show_hex_console, p.ok, cx, |this, cx| {
                            this.rig.show_hex_console = !this.rig.show_hex_console;
                            cx.notify();
                        }))
                        .child(card_tool_btn("rig-card-sync", if zh { "同步" } else { "SYNC" }, false, p.ok, cx, |this, cx| {
                            this.rig_push_hex_log("RX", "FE FE E0 94 03 FD (已同步演示状态)".into());
                            cx.notify();
                        }))
                        .child(card_tool_btn(
                            "rig-card-model",
                            if r.dropdown_open {
                                if zh { "机型 ▴" } else { "Rig ▴" }
                            } else if zh {
                                "机型 ▾"
                            } else {
                                "Rig ▾"
                            },
                            r.dropdown_open,
                            p.rig,
                            cx,
                            |this, cx| {
                                this.rig.dropdown_open = !this.rig.dropdown_open;
                                cx.notify();
                            },
                        )),
                ),
        )
        // Collapsible 12-model selector menu
        .when(r.dropdown_open, |el| {
            el.child(
                div()
                    .id("rig-card-model-menu")
                    .w_full()
                    .max_h(px(210.0))
                    .overflow_y_scroll()
                    .p(px(8.0))
                    .rounded(px(12.0))
                    .bg(p.card)
                    .border_1()
                    .border_color(p.rig)
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .children(RIG_CATALOG.iter().enumerate().map(|(i, item)| {
                        let active = i == r.profile_idx;
                        div()
                            .id(short_id("rig-card-opt", i))
                            .px(px(10.0))
                            .py(px(6.0))
                            .rounded(px(8.0))
                            .cursor_pointer()
                            .flex()
                            .justify_between()
                            .items_center()
                            .bg(if active { p.rig_soft } else { p.elevated })
                            .border_1()
                            .border_color(if active { p.rig } else { p.border_soft })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.rig_select_profile(i, cx);
                            }))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(gpui_kit::FontWeight::BOLD)
                                            .text_color(if active { p.rig } else { p.text })
                                            .child(format!("{} {}", item.brand, item.model)),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(10.0))
                                            .text_color(p.text_muted)
                                            .child(item.subtitle),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .when(item.civ_addr != 0, |x| {
                                        x.child(
                                            div()
                                                .text_size(px(10.0))
                                                .text_color(p.fmo)
                                                .child(format!("0x{:02X}", item.civ_addr)),
                                        )
                                    })
                                    .when(active, |x| {
                                        x.child(div().text_xs().font_weight(gpui_kit::FontWeight::BOLD).text_color(p.rig).child("✓"))
                                    }),
                            )
                    })),
            )
        })
        // 2-column modern dashboard body
        .child(
            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .flex()
                .flex_row()
                .gap(px(12.0))
                // LEFT COLUMN: Frequency/Meters Card + VFO Tuning Card + Rotator/Switch Card
                .child(
                    div()
                        .id("rig-card-left-scroll")
                        .flex_1()
                        .min_w(px(450.0))
                        .h_full()
                        .min_h_0()
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap(px(10.0))
                        // Frequency & Meters Card
                        .child(
                            div()
                                .flex_shrink_0()
                                .rounded(px(14.0))
                                .bg(p.card)
                                .border_1()
                                .border_color(if is_tx { p.tx } else { p.border })
                                .p(px(14.0))
                                .flex()
                                .flex_col()
                                .gap(px(10.0))
                                // Status flags row
                                .child(
                                    div()
                                        .flex()
                                        .justify_between()
                                        .items_center()
                                        .gap(px(6.0))
                                        .child(
                                            div()
                                                .flex()
                                                .flex_wrap()
                                                .gap(px(5.0))
                                                .child(lcd_flag("VFO A", p.fmo))
                                                .child(lcd_flag(
                                                    if r.data_mode { "DATA" } else { r.mode.as_str() },
                                                    if is_tx { p.tx } else { p.rig },
                                                ))
                                                .when(profile.supports_filter, |el| el.child(lcd_flag("FIL1", p.ok)))
                                                .when(r.split_on, |el| el.child(lcd_flag("SPLIT", p.tx)))
                                                .when(r.preamp > 0, |el| el.child(lcd_flag("PRE", p.warn)))
                                                .when(r.att > 0, |el| el.child(lcd_flag("ATT", p.warn)))
                                                .when(r.nr, |el| el.child(lcd_flag("NR", p.ok)))
                                                .when(r.nb, |el| el.child(lcd_flag("NB", p.ok)))
                                                .when(r.tuner, |el| el.child(lcd_flag("ATU", p.fmo))),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(6.0))
                                                .flex_shrink_0()
                                                .child(
                                                    div()
                                                        .px(px(6.0))
                                                        .py(px(1.5))
                                                        .rounded(px(5.0))
                                                        .bg(p.elevated)
                                                        .text_size(px(9.5))
                                                        .font_weight(gpui_kit::FontWeight::BOLD)
                                                        .text_color(if r.sql_open { p.ok } else { p.text_muted })
                                                        .child(if r.sql_open { "SQL" } else { "MUTE" }),
                                                )
                                                .child(
                                                    div()
                                                        .px(px(7.0))
                                                        .py(px(1.5))
                                                        .rounded(px(5.0))
                                                        .bg(if is_tx { p.tx_soft } else { p.rig_soft })
                                                        .text_size(px(10.0))
                                                        .font_weight(gpui_kit::FontWeight::EXTRA_BOLD)
                                                        .text_color(if is_tx { p.tx } else { p.rig })
                                                        .child(if is_tx {
                                                            format!("PO {tx_watts}W")
                                                        } else {
                                                            s_meter_label(r.s_meter).to_string()
                                                        }),
                                                ),
                                        ),
                                )
                                // Right-aligned dot-matrix frequency
                                .child(dot_matrix_frequency(
                                    r.frequency_hz,
                                    if is_tx { p.tx } else { p.rig },
                                    r.tuning_seg,
                                    cx,
                                ))
                                // VFO B row: controls left, frequency right
                                .child(
                                    div()
                                        .flex()
                                        .justify_between()
                                        .items_center()
                                        .child(
                                            div()
                                                .flex()
                                                .gap(px(5.0))
                                                .child(card_micro_btn("rig-card-ab", "A/B", false, cx, "SWAP"))
                                                .child(card_micro_btn("rig-card-aeqb", "A=B", false, cx, "EQ"))
                                                .child(card_micro_btn("rig-card-spl", "SPL", r.split_on, cx, "SPLIT")),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_weight(gpui_kit::FontWeight::BOLD)
                                                .text_color(p.ok)
                                                .child(format!(
                                                    "B {:>3}.{:03}.{:03} {}",
                                                    r.vfo_b_hz / 1_000_000,
                                                    (r.vfo_b_hz % 1_000_000) / 1_000,
                                                    r.vfo_b_hz % 1_000,
                                                    r.vfo_b_mode
                                                )),
                                        ),
                                )
                                .child(div().w_full().h(px(1.0)).bg(p.border_soft))
                                // S-METER row
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(10.0))
                                        .child(div().text_size(px(10.0)).font_weight(gpui_kit::FontWeight::BOLD).text_color(p.text_muted).child("S-METER"))
                                        .child(div().flex_1().child(vu_meter(r.s_meter, r.s_meter, p.ok, 10.0)))
                                        .child(div().w(px(44.0)).text_xs().font_weight(gpui_kit::FontWeight::EXTRA_BOLD).text_color(p.ok).child(s_meter_label(r.s_meter))),
                                )
                                // 3-col TX meters row
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .gap(px(12.0))
                                        .child(card_tx_meter_col("PWR", format!("{tx_watts}W"), r.tx_power_pct as f32 / 100.0, p.warn))
                                        .child(card_tx_meter_col("SWR", format!("{:.1}", r.swr), swr_progress, if r.swr >= 2.0 { p.tx } else { p.fmo }))
                                        .child(card_tx_meter_col("ALC", format!("{}%", r.alc_pct), r.alc_pct as f32 / 100.0, p.dmr)),
                                ),
                        )
                        // VFO Tuning Card
                        .child(
                            div()
                                .flex_shrink_0()
                                .rounded(px(14.0))
                                .bg(p.card)
                                .border_1()
                                .border_color(p.border)
                                .px(px(12.0))
                                .py(px(10.0))
                                .flex()
                                .flex_col()
                                .gap(px(8.0))
                                // STEP strip
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(6.0))
                                        .flex_wrap()
                                        .child(div().text_size(px(9.5)).font_weight(gpui_kit::FontWeight::BOLD).text_color(p.text_muted).child("STEP"))
                                        .children(RIG_VFO_STEPS.iter().enumerate().map(|(i, (lbl, _, seg))| {
                                            let active = r.step_index == i;
                                            let seg = *seg;
                                            card_chip(short_id("rig-card-step", i), lbl, active, p.rig, p.rig_soft, cx, move |this, cx| {
                                                this.rig.step_index = i;
                                                this.rig.tuning_seg = seg;
                                                cx.notify();
                                            })
                                        })),
                                )
                                // Dial + side buttons
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_evenly()
                                        .gap(px(14.0))
                                        .child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .gap(px(10.0))
                                                .child(card_dial_btn("rig-card-d-step", "STEP", step_lbl, true, p.fmo, cx, |this, cx| {
                                                    let next = (this.rig.step_index + 1) % RIG_VFO_STEPS.len();
                                                    this.rig.step_index = next;
                                                    this.rig.tuning_seg = RIG_VFO_STEPS[next].2;
                                                    cx.notify();
                                                }))
                                                .child(card_dial_btn("rig-card-d-minus", "FINE", "−", false, p.fmo, cx, |this, cx| {
                                                    this.rig_step_freq(-1, cx);
                                                })),
                                        )
                                        .child(vfo_flywheel_dial(r.dial_angle_deg, r.dial_locked, is_tx, cx))
                                        .child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .gap(px(10.0))
                                                .child(card_dial_btn(
                                                    "rig-card-d-lock",
                                                    "DIAL",
                                                    if r.dial_locked { "LOCK" } else { "FREE" },
                                                    r.dial_locked,
                                                    p.warn,
                                                    cx,
                                                    |this, cx| {
                                                        this.rig.dial_locked = !this.rig.dial_locked;
                                                        cx.notify();
                                                    },
                                                ))
                                                .child(card_dial_btn("rig-card-d-plus", "FINE", "+", false, p.fmo, cx, |this, cx| {
                                                    this.rig_step_freq(1, cx);
                                                })),
                                        ),
                                ),
                        )
                        // 3x2 Rotary Potentiometer Knobs Card
                        .child(
                            div()
                                .flex_shrink_0()
                                .rounded(px(14.0))
                                .bg(p.card)
                                .border_1()
                                .border_color(p.border)
                                .p(px(12.0))
                                .flex()
                                .flex_col()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .text_size(px(10.0))
                                        .font_weight(gpui_kit::FontWeight::BOLD)
                                        .text_color(p.text_muted)
                                        .child(if zh {
                                            "增益与电平控制 · 上下拖动或滚轮调节"
                                        } else {
                                            "LEVEL / GAIN CONTROLS · Drag or Scroll"
                                        }),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .justify_around()
                                        .child(rotary_pot_knob("card-pot-pwr", RigPotKind::RfPower, if zh { "功率 PWR" } else { "RF PWR" }, r.rf_power, format!("{}%·{watts}W", r.rf_power), p.warn, cx))
                                        .child(rotary_pot_knob("card-pot-af", RigPotKind::AfGain, if zh { "音量 AF" } else { "AF GAIN" }, r.af_gain, format!("{}%", r.af_gain), p.ok, cx))
                                        .child(rotary_pot_knob("card-pot-rf", RigPotKind::RfGain, if zh { "增益 RF" } else { "RF GAIN" }, r.rf_gain, format!("{}%", r.rf_gain), p.fmo, cx)),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .justify_around()
                                        .child(rotary_pot_knob("card-pot-sql", RigPotKind::Sql, if zh { "静噪 SQL" } else { "SQL" }, r.sql, format!("{}%", r.sql), p.rig, cx))
                                        .child(rotary_pot_knob("card-pot-mic", RigPotKind::MicGain, if zh { "话筒 MIC" } else { "MIC GAIN" }, r.mic_gain, format!("{}%", r.mic_gain), p.tx, cx))
                                        .child(rotary_pot_knob("card-pot-nr", RigPotKind::NrLevel, if zh { "降噪 NR" } else { "NR LVL" }, r.nr_level, format!("{}%", r.nr_level), p.dmr, cx)),
                                ),
                        ),
                )
                // RIGHT COLUMN: Band/Mode/Functions Card + Rotator/Switch Card + CW Card (+ optional HEX)
                .child(
                    div()
                        .id("rig-card-right-scroll")
                        .flex_1()
                        .min_w(px(410.0))
                        .max_w(px(580.0))
                        .h_full()
                        .min_h_0()
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap(px(10.0))
                        // Band / Mode / Functions Card
                        .child(
                            div()
                                .flex_shrink_0()
                                .rounded(px(14.0))
                                .bg(p.card)
                                .border_1()
                                .border_color(p.border)
                                .p(px(12.0))
                                .flex()
                                .flex_col()
                                .gap(px(8.0))
                                .child(div().text_size(px(9.5)).font_weight(gpui_kit::FontWeight::BOLD).text_color(p.text_muted).child("BAND"))
                                .child(
                                    div()
                                        .flex()
                                        .flex_wrap()
                                        .gap(px(6.0))
                                        .children(bands.iter().enumerate().map(|(i, (lbl, fhz, def_m))| {
                                            let active = r.frequency_hz.abs_diff(*fhz) < 500_000;
                                            let fhz = *fhz;
                                            let def_m = *def_m;
                                            card_chip(short_id("rig-card-bnd", i), lbl, active, p.fmo, p.fmo_soft, cx, move |this, cx| {
                                                this.rig_set_freq(fhz, cx);
                                                this.rig_set_mode(def_m, cx);
                                            })
                                        })),
                                )
                                .child(div().pt(px(2.0)).text_size(px(9.5)).font_weight(gpui_kit::FontWeight::BOLD).text_color(p.text_muted).child("MODE"))
                                .child(
                                    div()
                                        .flex()
                                        .flex_wrap()
                                        .gap(px(6.0))
                                        .children(modes.iter().enumerate().map(|(i, m)| {
                                            let active = r.mode == *m;
                                            let m = *m;
                                            card_chip(short_id("rig-card-md", i), m, active, p.rig, p.rig_soft, cx, move |this, cx| {
                                                this.rig_set_mode(m, cx);
                                            })
                                        }))
                                        .child(card_chip("rig-card-data", "DATA", r.data_mode, p.ok, p.ok_soft, cx, |this, cx| this.rig_toggle("DATA", cx))),
                                )
                                .child(
                                    div()
                                        .pt(px(2.0))
                                        .flex()
                                        .justify_between()
                                        .items_center()
                                        .child(div().text_size(px(9.5)).font_weight(gpui_kit::FontWeight::BOLD).text_color(p.text_muted).child("FUNCTIONS"))
                                        .child(
                                            div()
                                                .flex()
                                                .gap(px(6.0))
                                                .child(card_chip("rig-card-pon", if zh { "开机" } else { "PWR ON" }, r.rig_power_on, p.ok, p.ok_soft, cx, |this, cx| this.rig_toggle("PWR_ON", cx)))
                                                .child(card_chip("rig-card-poff", if zh { "关机" } else { "OFF" }, !r.rig_power_on, p.tx, p.tx_soft, cx, |this, cx| this.rig_toggle("PWR_OFF", cx))),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_wrap()
                                        .gap(px(6.0))
                                        .child(card_chip("rig-card-pre", match r.preamp { 0 => "PRE", 1 => "PRE1", _ => "PRE2" }, r.preamp > 0, p.ok, p.ok_soft, cx, |this, cx| this.rig_toggle("PRE", cx)))
                                        .child(card_chip("rig-card-att", if r.att > 0 { "ATT 20" } else { "ATT" }, r.att > 0, p.ok, p.ok_soft, cx, |this, cx| this.rig_toggle("ATT", cx)))
                                        .child(card_chip("rig-card-agc", match r.agc { 1 => "AGC F", 2 => "AGC M", _ => "AGC S" }, true, p.ok, p.ok_soft, cx, |this, cx| this.rig_toggle("AGC", cx)))
                                        .child(card_chip("rig-card-nb", "NB", r.nb, p.ok, p.ok_soft, cx, |this, cx| this.rig_toggle("NB", cx)))
                                        .child(card_chip("rig-card-nr", "NR", r.nr, p.ok, p.ok_soft, cx, |this, cx| this.rig_toggle("NR", cx)))
                                        .child(card_chip("rig-card-anf", "ANF", r.anf, p.ok, p.ok_soft, cx, |this, cx| this.rig_toggle("ANF", cx)))
                                        .child(card_chip("rig-card-cmp", "COMP", r.comp, p.ok, p.ok_soft, cx, |this, cx| this.rig_toggle("COMP", cx)))
                                        .child(card_chip("rig-card-vox", "VOX", r.vox, p.ok, p.ok_soft, cx, |this, cx| this.rig_toggle("VOX", cx)))
                                        .child(card_chip("rig-card-bkin", "BK-IN", r.bk_in, p.ok, p.ok_soft, cx, |this, cx| this.rig_toggle("BK_IN", cx)))
                                        .when(profile.supports_tuner, |el| {
                                            el.child(card_chip("rig-card-atu", if r.tuner { "ATU ON" } else { "ATU" }, r.tuner, p.ok, p.ok_soft, cx, |this, cx| this.rig_toggle("ATU", cx)))
                                                .child(card_chip("rig-card-tune", if r.tuning { "TUNING" } else { "TUNE" }, r.tuning, p.warn, p.warn_soft, cx, |this, cx| this.rig_toggle("TUNE", cx)))
                                        }),
                                ),
                        )
                        .child(render_rig_rotator_switch_card(state, false, zh, cx))
                        .child(render_rig_cw_card(state, false, zh, cx))
                        // Optional collapsible HEX console
                        .when(r.show_hex_console, |el| {
                            el.child(
                                div()
                                    .flex_shrink_0()
                                    .h(px(116.0))
                                    .p(px(10.0))
                                    .rounded(px(12.0))
                                    .bg(p.elevated)
                                    .border_1()
                                    .border_color(p.border)
                                    .flex()
                                    .flex_col()
                                    .gap(px(4.0))
                                    .child(
                                        div()
                                            .flex()
                                            .justify_between()
                                            .child(div().text_size(px(9.0)).font_weight(gpui_kit::FontWeight::BOLD).text_color(p.text_muted).child("CI-V / CAT HEX MONITOR"))
                                            .child(
                                                div()
                                                    .id("rig-card-hex-clear")
                                                    .cursor_pointer()
                                                    .text_size(px(9.0))
                                                    .text_color(p.fmo)
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.rig.hex_logs.clear();
                                                        cx.notify();
                                                    }))
                                                    .child("CLEAR"),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .id("rig-card-hex-scroll")
                                            .flex_1()
                                            .overflow_y_scroll()
                                            .flex()
                                            .flex_col()
                                            .gap(px(2.0))
                                            .children(r.hex_logs.iter().rev().take(30).map(|(t, d, txt)| {
                                                let col: Hsla = match d.as_str() {
                                                    "TX" => p.warn,
                                                    "RX" => p.ok,
                                                    _ => p.fmo,
                                                };
                                                div()
                                                    .text_size(px(10.0))
                                                    .text_color(col)
                                                    .child(format!("{t} [{d}] {txt}"))
                                            })),
                                    ),
                            )
                        }),
                ),
        )
        // Compact desktop PTT dock
        .child(render_ptt_dock(
            "rig-card-ptt",
            "nrl",
            is_tx,
            true,
            p.rig,
            if is_tx {
                format!("{} · {short_ptt_tag}", if zh { "正在发射 (TX ON AIR)" } else { "TX ON AIR" })
            } else {
                format!("{} · {} {}", if zh { "待机守候 (RX)" } else { "STANDBY (RX)" }, profile.brand, profile.model)
            },
            format!(
                "{} · {}",
                short_ptt_tag,
                if zh { "按住发射松开停 / 轻按锁定发射" } else { "Hold to TX / Tap to Lock" }
            ),
            if is_tx { r.tx_power_pct as f32 / 100.0 } else { 0.0 },
            if zh { "按住 / 轻按 PTT".into() } else { "HOLD / TAP PTT".into() },
            if zh { "发射中 · 轻按结束".into() } else { "TX ON AIR · STOP".into() },
            cx,
        ))
}

fn card_tool_btn(
    id: &'static str,
    label: &'static str,
    active: bool,
    accent: Hsla,
    cx: &mut Context<AppState>,
    on_tap: impl Fn(&mut AppState, &mut Context<AppState>) + 'static,
) -> gpui_kit::AnyElement {
    let p = palette();
    div()
        .id(id)
        .px(px(10.0))
        .py(px(5.0))
        .rounded(px(8.0))
        .cursor_pointer()
        .bg(if active { p.elevated } else { p.card })
        .border_1()
        .border_color(if active { accent } else { p.border_soft })
        .text_size(px(10.5))
        .font_weight(gpui_kit::FontWeight::BOLD)
        .text_color(if active { accent } else { p.text_dim })
        .on_click(cx.listener(move |this, _, _, cx| on_tap(this, cx)))
        .child(label)
        .into_any_element()
}

fn card_chip(
    id: impl Into<gpui_kit::ElementId>,
    label: &str,
    active: bool,
    accent: Hsla,
    soft: Hsla,
    cx: &mut Context<AppState>,
    on_tap: impl Fn(&mut AppState, &mut Context<AppState>) + 'static,
) -> gpui_kit::AnyElement {
    let p = palette();
    div()
        .id(id)
        .px(px(9.0))
        .py(px(5.0))
        .rounded(px(8.0))
        .cursor_pointer()
        .bg(if active { soft } else { p.elevated })
        .border_1()
        .border_color(if active { accent } else { p.border_soft })
        .text_size(px(11.0))
        .font_weight(gpui_kit::FontWeight::BOLD)
        .text_color(if active { accent } else { p.text_dim })
        .on_click(cx.listener(move |this, _, _, cx| on_tap(this, cx)))
        .child(label.to_string())
        .into_any_element()
}

fn card_micro_btn(
    id: &'static str,
    label: &'static str,
    active: bool,
    cx: &mut Context<AppState>,
    cmd: &'static str,
) -> impl IntoElement + use<> {
    let p = palette();
    div()
        .id(id)
        .px(px(8.0))
        .py(px(3.0))
        .rounded(px(6.0))
        .cursor_pointer()
        .bg(if active { p.tx_soft } else { p.elevated })
        .border_1()
        .border_color(if active { p.tx } else { p.border_soft })
        .text_size(px(9.5))
        .font_weight(gpui_kit::FontWeight::BOLD)
        .text_color(if active { p.tx } else { p.text_dim })
        .on_click(cx.listener(move |this, _, _, cx| this.rig_toggle(cmd, cx)))
        .child(label)
}

fn card_dial_btn(
    id: &'static str,
    small: &'static str,
    big: &str,
    active: bool,
    accent: Hsla,
    cx: &mut Context<AppState>,
    on_tap: impl Fn(&mut AppState, &mut Context<AppState>) + 'static,
) -> gpui_kit::AnyElement {
    let p = palette();
    div()
        .id(id)
        .w(px(76.0))
        .h(px(52.0))
        .rounded(px(10.0))
        .cursor_pointer()
        .bg(p.elevated)
        .border_1()
        .border_color(if active { accent } else { p.border_soft })
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(2.0))
        .on_click(cx.listener(move |this, _, _, cx| on_tap(this, cx)))
        .child(div().text_size(px(8.5)).font_weight(gpui_kit::FontWeight::BOLD).text_color(p.text_muted).child(small))
        .child(div().text_xs().font_weight(gpui_kit::FontWeight::BOLD).text_color(if active { accent } else { p.text }).child(big.to_string()))
        .into_any_element()
}

fn card_tx_meter_col(label: &'static str, value: String, progress: f32, val_col: Hsla) -> impl IntoElement {
    let p = palette();
    div()
        .flex_1()
        .flex()
        .flex_col()
        .gap(px(3.0))
        .child(
            div()
                .flex()
                .justify_between()
                .text_size(px(9.5))
                .child(div().font_weight(gpui_kit::FontWeight::BOLD).text_color(p.text_muted).child(label))
                .child(div().font_weight(gpui_kit::FontWeight::EXTRA_BOLD).text_color(val_col).child(value)),
        )
        .child(vu_meter(progress, progress, val_col, 7.0))
}

fn screw(x: f32, y: f32, right: bool, bottom: bool) -> impl IntoElement {
    let mut d = div()
        .absolute()
        .w(px(7.0))
        .h(px(7.0))
        .rounded_full()
        .bg(rgb(0x4a5260))
        .border_1()
        .border_color(rgb(0x0d1015));
    d = if right { d.right(px(x)) } else { d.left(px(x)) };
    d = if bottom { d.bottom(px(y)) } else { d.top(px(y)) };
    d
}

fn led_pill(label: &'static str, color: Hsla) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap(px(4.0))
        .child(div().w(px(6.0)).h(px(6.0)).rounded_full().bg(color))
        .child(div().font_weight(gpui_kit::FontWeight::BOLD).text_color(rgb(0xaab4c4)).child(label))
}

fn lcd_flag(label: &str, color: Hsla) -> impl IntoElement {
    div()
        .px(px(5.0))
        .py(px(1.5))
        .rounded(px(3.0))
        .bg(color)
        .text_size(px(9.0))
        .font_weight(gpui_kit::FontWeight::EXTRA_BOLD)
        .text_color(rgb(0x070b0e))
        .child(label.to_string())
}

fn tx_led_col(label: &'static str, value: String, progress: f32, kind: &'static str, val_col: Hsla) -> impl IntoElement {
    div()
        .flex_1()
        .flex()
        .flex_col()
        .gap(px(3.0))
        .child(
            div()
                .flex()
                .justify_between()
                .text_size(px(9.5))
                .child(div().font_weight(gpui_kit::FontWeight::BOLD).text_color(rgb(0x6b7688)).child(label))
                .child(div().font_weight(gpui_kit::FontWeight::EXTRA_BOLD).text_color(val_col).child(value)),
        )
        .child(led_bar_meter(12, progress, kind, 7.0))
}

fn fp_tool_btn(
    id: &'static str,
    label: &'static str,
    active: bool,
    accent: Hsla,
    cx: &mut Context<AppState>,
    on_tap: impl Fn(&mut AppState, &mut Context<AppState>) + 'static,
) -> gpui_kit::AnyElement {
    div()
        .id(id)
        .px(px(9.0))
        .py(px(5.0))
        .rounded(px(6.0))
        .cursor_pointer()
        .bg(if active { rgb(0x283241) } else { rgb(0x1f252e) })
        .border_1()
        .border_color(if active { accent } else { rgb(0x3e4654).into() })
        .text_size(px(10.5))
        .font_weight(gpui_kit::FontWeight::BOLD)
        .text_color(if active { accent } else { rgb(0xdbe2ec).into() })
        .on_click(cx.listener(move |this, _, _, cx| on_tap(this, cx)))
        .child(label)
        .into_any_element()
}

fn micro_btn(
    id: &'static str,
    label: &'static str,
    active: bool,
    cx: &mut Context<AppState>,
    cmd: &'static str,
) -> impl IntoElement + use<> {
    div()
        .id(id)
        .px(px(7.0))
        .py(px(2.5))
        .rounded(px(4.0))
        .cursor_pointer()
        .bg(if active { rgba(0xff453a30) } else { rgb(0x1a2029).into() })
        .border_1()
        .border_color(if active { rgb(0xff453a) } else { rgb(0x333b48) })
        .text_size(px(9.0))
        .font_weight(gpui_kit::FontWeight::BOLD)
        .text_color(if active { rgb(0xff453a) } else { rgb(0xaab4c4) })
        .on_click(cx.listener(move |this, _, _, cx| this.rig_toggle(cmd, cx)))
        .child(label)
}

fn hw_key(
    id: impl Into<gpui_kit::ElementId>,
    label: &str,
    active: bool,
    accent: Hsla,
    cx: &mut Context<AppState>,
    on_tap: impl Fn(&mut AppState, &mut Context<AppState>) + 'static,
) -> gpui_kit::AnyElement {
    div()
        .id(id)
        .px(px(9.0))
        .py(px(6.0))
        .rounded(px(7.0))
        .cursor_pointer()
        .bg(if active { rgb(0x262e3a) } else { rgb(0x1d222a) })
        .border_1()
        .border_color(if active { accent } else { rgb(0x3a4250).into() })
        .flex()
        .items_center()
        .gap(px(5.0))
        .on_click(cx.listener(move |this, _, _, cx| on_tap(this, cx)))
        .child(
            div()
                .w(px(9.0))
                .h(px(3.0))
                .rounded_full()
                .bg(if active { accent } else { rgb(0x3a414e).into() }),
        )
        .child(
            div()
                .text_size(px(11.0))
                .font_weight(gpui_kit::FontWeight::BOLD)
                .text_color(if active { accent } else { rgb(0xdbe2ec).into() })
                .child(label.to_string()),
        )
        .into_any_element()
}

fn dial_side_btn(
    id: &'static str,
    small: &'static str,
    big: &str,
    active: bool,
    accent: Hsla,
    cx: &mut Context<AppState>,
    on_tap: impl Fn(&mut AppState, &mut Context<AppState>) + 'static,
) -> gpui_kit::AnyElement {
    div()
        .id(id)
        .w(px(76.0))
        .h(px(52.0))
        .rounded(px(9.0))
        .cursor_pointer()
        .bg(rgb(0x232933))
        .border_1()
        .border_color(if active { accent } else { rgb(0x3e4654).into() })
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(3.0))
        .on_click(cx.listener(move |this, _, _, cx| on_tap(this, cx)))
        .child(div().text_size(px(8.0)).font_weight(gpui_kit::FontWeight::BOLD).text_color(rgb(0x6b7688)).child(small))
        .child(div().w(px(20.0)).h(px(2.5)).rounded_full().bg(if active { accent } else { rgb(0x3a414e).into() }))
        .child(div().text_xs().font_weight(gpui_kit::FontWeight::BOLD).text_color(if active { accent } else { rgb(0xffffff).into() }).child(big.to_string()))
        .into_any_element()
}

fn render_rig_rotator_switch_card(
    state: &AppState,
    realistic: bool,
    zh: bool,
    cx: &mut Context<AppState>,
) -> impl IntoElement + use<> {
    let p = palette();
    let prefix = if realistic { "rig-fp" } else { "rig-card" };
    let card_bg: Hsla = if realistic { rgb(0x181c23).into() } else { p.card };
    let border_col: Hsla = if realistic { rgb(0x3e4654).into() } else { p.border };
    let card_radius = if realistic { 12.0 } else { 14.0 };
    let bg_item: Hsla = if realistic { rgb(0x232933).into() } else { p.elevated };
    let text_main: Hsla = if realistic { rgb(0xe5e7eb).into() } else { p.text };
    let text_muted: Hsla = if realistic { rgb(0x6b7688).into() } else { p.text_muted };
    let ok_col: Hsla = if realistic { rgb(0x32e67a).into() } else { p.ok };
    let az_col: Hsla = if realistic { rgb(0xffbc1a).into() } else { p.nrl };
    let el_col: Hsla = if realistic { rgb(0x38bdf8).into() } else { p.fmo };
    let stop_col: Hsla = if realistic { rgb(0xff453a).into() } else { p.tx };

    let rot = &state.rotator;
    let rot_ch = state.config.rotator.sub_channel;
    let rot_is_tcp = state.config.rotator.transport == "tcp";
    let sw_ch = state.config.antenna_switch.sub_channel;

    let dirs: &[(&str, f32)] = &[
        ("N 0°", 0.0),
        ("NE 45°", 45.0),
        ("E 90°", 90.0),
        ("SE 135°", 135.0),
        ("S 180°", 180.0),
        ("SW 225°", 225.0),
        ("W 270°", 270.0),
        ("NW 315°", 315.0),
    ];

    let mut rot_ch_chips = Vec::new();
    for ch in 1u8..=4u8 {
        let sel = rot_ch == ch && !rot_is_tcp;
        rot_ch_chips.push(
            div()
                .id(gpui_kit::SharedString::from(format!("{prefix}-rch-{ch}")))
                .px(px(6.0))
                .py(px(2.0))
                .rounded(px(4.0))
                .cursor_pointer()
                .border_1()
                .bg(if sel { az_col.opacity(0.2) } else { bg_item })
                .border_color(if sel { az_col } else { border_col })
                .text_size(px(9.5))
                .text_color(if sel { az_col } else { text_muted })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.set_rotator_transport("nrl", cx);
                    this.set_rotator_subchannel(ch, cx);
                }))
                .child(format!("ch{ch}")),
        );
    }

    let mut spd_chips = Vec::new();
    for sp in 1u8..=4u8 {
        let sel = rot.speed == sp;
        spd_chips.push(
            div()
                .id(gpui_kit::SharedString::from(format!("{prefix}-rspd-{sp}")))
                .px(px(6.0))
                .py(px(2.0))
                .rounded(px(4.0))
                .cursor_pointer()
                .border_1()
                .bg(if sel { el_col.opacity(0.2) } else { bg_item })
                .border_color(if sel { el_col } else { border_col })
                .text_size(px(9.5))
                .text_color(if sel { el_col } else { text_muted })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.rotator_set_speed(sp, cx);
                }))
                .child(format!("X{sp}")),
        );
    }

    let mut dir_btns = Vec::new();
    for (idx, (label, deg)) in dirs.iter().enumerate() {
        let d = *deg;
        dir_btns.push(
            div()
                .id(gpui_kit::SharedString::from(format!("{prefix}-rdir-{idx}")))
                .px(px(7.0))
                .py(px(3.0))
                .rounded(px(5.0))
                .cursor_pointer()
                .bg(bg_item)
                .border_1()
                .border_color(border_col)
                .text_size(px(9.5))
                .text_color(text_main)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.rotator_goto(d, None, cx);
                }))
                .child(*label),
        );
    }

    let mut sw_ch_chips = Vec::new();
    for ch in 1u8..=4u8 {
        let sel = sw_ch == ch;
        sw_ch_chips.push(
            div()
                .id(gpui_kit::SharedString::from(format!("{prefix}-swch-{ch}")))
                .px(px(6.0))
                .py(px(2.0))
                .rounded(px(4.0))
                .cursor_pointer()
                .border_1()
                .bg(if sel { el_col.opacity(0.2) } else { bg_item })
                .border_color(if sel { el_col } else { border_col })
                .text_size(px(9.5))
                .text_color(if sel { el_col } else { text_muted })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.set_switch_subchannel(ch, cx);
                }))
                .child(format!("ch{ch}")),
        );
    }

    let mut ant_btns = Vec::new();
    for (idx, preset) in state.config.antenna_switch.presets.iter().enumerate() {
        let payload = preset.payload.clone();
        let hex = preset.hex;
        ant_btns.push(
            div()
                .id(gpui_kit::SharedString::from(format!("{prefix}-ant-{idx}")))
                .px(px(9.0))
                .py(px(3.5))
                .rounded(px(5.0))
                .cursor_pointer()
                .bg(bg_item)
                .border_1()
                .border_color(border_col)
                .text_size(px(10.0))
                .font_weight(gpui_kit::FontWeight::MEDIUM)
                .text_color(text_main)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.send_switch_preset(payload.clone(), hex, cx);
                }))
                .child(preset.label.clone()),
        );
    }

    div()
        .flex_shrink_0()
        .p(px(12.0))
        .rounded(px(card_radius))
        .bg(card_bg)
        .border_1()
        .border_color(border_col)
        .flex()
        .flex_col()
        .gap(px(8.0))
        // Rotator header
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(6.0))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_size(px(9.5))
                                .font_weight(gpui_kit::FontWeight::BOLD)
                                .text_color(text_muted)
                                .child(if zh { "旋转器 · GS-232B" } else { "ROTATOR · GS-232B" }),
                        )
                        .child(
                            div()
                                .text_size(px(12.5))
                                .font_weight(gpui_kit::FontWeight::BOLD)
                                .text_color(az_col)
                                .child(format!("AZ {:05.1}°", rot.az_deg)),
                        )
                        .child(
                            div()
                                .text_size(px(12.0))
                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                .text_color(el_col)
                                .child(format!("EL {:04.1}°", rot.el_deg)),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(5.0))
                        .child(div().flex().gap(px(3.0)).children(rot_ch_chips))
                        .child(div().flex().gap(px(3.0)).children(spd_chips))
                        .child(
                            div()
                                .id(gpui_kit::SharedString::from(format!("{prefix}-rpoll")))
                                .px(px(7.0))
                                .py(px(2.0))
                                .rounded(px(4.0))
                                .cursor_pointer()
                                .bg(bg_item)
                                .border_1()
                                .border_color(border_col)
                                .text_size(px(9.5))
                                .text_color(text_main)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.rotator_poll_now(cx);
                                }))
                                .child("C2"),
                        )
                        .child(
                            div()
                                .id(gpui_kit::SharedString::from(format!("{prefix}-rstop")))
                                .px(px(7.0))
                                .py(px(2.0))
                                .rounded(px(4.0))
                                .cursor_pointer()
                                .bg(stop_col.opacity(0.2))
                                .border_1()
                                .border_color(stop_col)
                                .text_size(px(9.5))
                                .text_color(stop_col)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.rotator_stop_now(cx);
                                }))
                                .child(if zh { "急停" } else { "STOP" }),
                        )
                        .child(
                            div()
                                .id(gpui_kit::SharedString::from(format!("{prefix}-rotctld")))
                                .px(px(7.0))
                                .py(px(2.0))
                                .rounded(px(4.0))
                                .cursor_pointer()
                                .bg(if rot.running { ok_col.opacity(0.2) } else { bg_item })
                                .border_1()
                                .border_color(if rot.running { ok_col } else { border_col })
                                .text_size(px(9.5))
                                .text_color(if rot.running { ok_col } else { text_main })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.toggle_rotctld(cx);
                                }))
                                .child(if rot.running { "rotctld ON" } else { "rotctld" }),
                        ),
                ),
        )
        .child(div().flex().flex_wrap().gap(px(5.0)).children(dir_btns))
        .when(!rot.last_reply.is_empty(), |el| {
            el.child(
                div()
                    .text_size(px(9.5))
                    .text_color(text_muted)
                    .child(format!("ROT RX: {}", rot.last_reply)),
            )
        })
        // Antenna Switch row
        .child(
            div()
                .pt(px(8.0))
                .border_t_1()
                .border_color(border_col)
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(6.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_size(px(9.5))
                                .font_weight(gpui_kit::FontWeight::BOLD)
                                .text_color(text_muted)
                                .child(if zh { "天线切换器" } else { "ANT SWITCH" }),
                        )
                        .child(div().flex().gap(px(3.0)).children(sw_ch_chips)),
                )
                .child(
                    div()
                        .id(gpui_kit::SharedString::from(format!("{prefix}-tsync")))
                        .px(px(7.0))
                        .py(px(2.0))
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .bg(bg_item)
                        .border_1()
                        .border_color(border_col)
                        .text_size(px(9.5))
                        .text_color(text_muted)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.refresh_remote_tcp_targets(cx);
                        }))
                        .child(if zh { "刷新目标" } else { "Sync" }),
                ),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(5.0))
                .children(ant_btns)
                .when(!state.last_switch_reply.is_empty(), |el| {
                    el.child(
                        div()
                            .ml(px(6.0))
                            .text_size(px(9.5))
                            .text_color(ok_col)
                            .child(format!("SW RX: {}", state.last_switch_reply)),
                    )
                }),
        )
}

fn render_rig_cw_card(
    state: &AppState,
    realistic: bool,
    zh: bool,
    cx: &mut Context<AppState>,
) -> impl IntoElement + use<> {
    let p = palette();
    let prefix = if realistic { "rig-fp" } else { "rig-card" };
    let card_bg: Hsla = if realistic { rgb(0x181c23).into() } else { p.card };
    let border_col: Hsla = if realistic { rgb(0x3e4654).into() } else { p.border };
    let card_radius = if realistic { 12.0 } else { 14.0 };
    let bg_item: Hsla = if realistic { rgb(0x232933).into() } else { p.elevated };
    let text_main: Hsla = if realistic { rgb(0xe5e7eb).into() } else { p.text };
    let text_muted: Hsla = if realistic { rgb(0x6b7688).into() } else { p.text_muted };
    let ok_col: Hsla = if realistic { rgb(0x32e67a).into() } else { p.ok };
    let az_col: Hsla = if realistic { rgb(0xffbc1a).into() } else { p.nrl };
    let el_col: Hsla = if realistic { rgb(0x38bdf8).into() } else { p.fmo };
    let stop_col: Hsla = if realistic { rgb(0xff453a).into() } else { p.tx };

    let cw = &state.cw;
    let macros: &[(&str, &str)] = &[
        ("CQ", "CQ CQ DE {CALL} {CALL} K"),
        (if zh { "呼号" } else { "CALL" }, "{CALL}"),
        ("5NN TU", "5NN TU"),
        ("73", "73 EE"),
        ("BK", "BK"),
        ("?", "?"),
    ];
    let mut macro_btns = Vec::new();
    for (idx, (lbl, tpl)) in macros.iter().enumerate() {
        let t = *tpl;
        macro_btns.push(
            div()
                .id(gpui_kit::SharedString::from(format!("{prefix}-cwm-{idx}")))
                .px(px(8.0))
                .py(px(3.0))
                .rounded(px(5.0))
                .cursor_pointer()
                .bg(bg_item)
                .border_1()
                .border_color(border_col)
                .text_size(px(9.5))
                .font_weight(gpui_kit::FontWeight::MEDIUM)
                .text_color(text_main)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.cw_send_macro(t, cx);
                }))
                .child(*lbl),
        );
    }
    div()
        .flex_1()
        .flex_shrink_0()
        .p(px(12.0))
        .rounded(px(card_radius))
        .bg(card_bg)
        .border_1()
        .border_color(border_col)
        .flex()
        .flex_col()
        .gap(px(8.0))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap(px(6.0))
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .text_size(px(9.5))
                                        .font_weight(gpui_kit::FontWeight::BOLD)
                                        .text_color(if cw.sending { stop_col } else { text_muted })
                                        .child(if zh { "CW 键控 · ch253" } else { "CW KEYER · ch253" }),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(3.0))
                                        .child(
                                            div()
                                                .id(gpui_kit::SharedString::from(format!("{prefix}-cw-dec")))
                                                .px(px(5.0))
                                                .py(px(1.5))
                                                .rounded(px(4.0))
                                                .cursor_pointer()
                                                .bg(bg_item)
                                                .border_1()
                                                .border_color(border_col)
                                                .text_size(px(9.5))
                                                .text_color(text_main)
                                                .on_click(cx.listener(|this, _, _, cx| this.cw_set_wpm(-1, cx)))
                                                .child("-"),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(10.0))
                                                .font_weight(gpui_kit::FontWeight::BOLD)
                                                .text_color(az_col)
                                                .child(format!("{} WPM", cw.wpm)),
                                        )
                                        .child(
                                            div()
                                                .id(gpui_kit::SharedString::from(format!("{prefix}-cw-inc")))
                                                .px(px(5.0))
                                                .py(px(1.5))
                                                .rounded(px(4.0))
                                                .cursor_pointer()
                                                .bg(bg_item)
                                                .border_1()
                                                .border_color(border_col)
                                                .text_size(px(9.5))
                                                .text_color(text_main)
                                                .on_click(cx.listener(|this, _, _, cx| this.cw_set_wpm(1, cx)))
                                                .child("+"),
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap(px(4.0))
                                .child(
                                    div()
                                        .id(gpui_kit::SharedString::from(format!("{prefix}-cw-aptt")))
                                        .px(px(6.0))
                                        .py(px(2.0))
                                        .rounded(px(4.0))
                                        .cursor_pointer()
                                        .border_1()
                                        .bg(if cw.auto_ptt { ok_col.opacity(0.2) } else { bg_item })
                                        .border_color(if cw.auto_ptt { ok_col } else { border_col })
                                        .text_size(px(9.5))
                                        .text_color(if cw.auto_ptt { ok_col } else { text_muted })
                                        .on_click(cx.listener(|this, _, _, cx| this.cw_toggle_auto_ptt(cx)))
                                        .child(if zh { "自动PTT" } else { "AutoPTT" }),
                                )
                                .child(
                                    div()
                                        .id(gpui_kit::SharedString::from(format!("{prefix}-cw-side")))
                                        .px(px(6.0))
                                        .py(px(2.0))
                                        .rounded(px(4.0))
                                        .cursor_pointer()
                                        .border_1()
                                        .bg(if cw.sidetone_enabled { el_col.opacity(0.2) } else { bg_item })
                                        .border_color(if cw.sidetone_enabled { el_col } else { border_col })
                                        .text_size(px(9.5))
                                        .text_color(if cw.sidetone_enabled { el_col } else { text_muted })
                                        .on_click(cx.listener(|this, _, _, cx| this.cw_toggle_sidetone(cx)))
                                        .child(if zh { "侧音" } else { "Tone" }),
                                )
                                .child(
                                    div()
                                        .id(gpui_kit::SharedString::from(format!("{prefix}-cw-wk")))
                                        .px(px(6.0))
                                        .py(px(2.0))
                                        .rounded(px(4.0))
                                        .cursor_pointer()
                                        .border_1()
                                        .bg(if cw.winkeyer_running { ok_col.opacity(0.2) } else { bg_item })
                                        .border_color(if cw.winkeyer_running { ok_col } else { border_col })
                                        .text_size(px(9.5))
                                        .text_color(if cw.winkeyer_running { ok_col } else { text_main })
                                        .on_click(cx.listener(|this, _, _, cx| this.toggle_winkeyer(cx)))
                                        .child(if cw.winkeyer_running {
                                            format!("WK :{} ON", cw.winkeyer_port)
                                        } else {
                                            format!("WK :{}", cw.winkeyer_port)
                                        }),
                                )
                                .child(
                                    div()
                                        .id(gpui_kit::SharedString::from(format!("{prefix}-cw-key")))
                                        .px(px(8.0))
                                        .py(px(2.0))
                                        .rounded(px(4.0))
                                        .cursor_pointer()
                                        .border_1()
                                        .bg(if cw.sending { az_col.opacity(0.32) } else { bg_item })
                                        .border_color(az_col)
                                        .text_size(px(9.5))
                                        .font_weight(gpui_kit::FontWeight::BOLD)
                                        .text_color(az_col)
                                        .on_mouse_down(gpui_kit::MouseButton::Left, cx.listener(|this, _, _, cx| {
                                            this.cw_direct_key(true, cx);
                                        }))
                                        .on_mouse_up(gpui_kit::MouseButton::Left, cx.listener(|this, _, _, cx| {
                                            this.cw_direct_key(false, cx);
                                        }))
                                        .on_mouse_up_out(gpui_kit::MouseButton::Left, cx.listener(|this, _, _, cx| {
                                            if this.cw.sending {
                                                this.cw_direct_key(false, cx);
                                            }
                                        }))
                                        .child(if zh { "直键 KEY" } else { "KEY" }),
                                )
                                .child(
                                    div()
                                        .id(gpui_kit::SharedString::from(format!("{prefix}-cw-stop")))
                                        .px(px(7.0))
                                        .py(px(2.0))
                                        .rounded(px(4.0))
                                        .cursor_pointer()
                                        .bg(stop_col.opacity(0.2))
                                        .border_1()
                                        .border_color(stop_col)
                                        .text_size(px(9.5))
                                        .text_color(stop_col)
                                        .on_click(cx.listener(|this, _, _, cx| this.cw_abort(cx)))
                                        .child(if zh { "急停" } else { "ESC" }),
                                ),
                        ),
                )
                .child(div().flex().flex_wrap().gap(px(5.0)).children(macro_btns))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap(px(6.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .id(gpui_kit::SharedString::from(format!("{prefix}-cw-rxd")))
                                        .px(px(6.0))
                                        .py(px(1.5))
                                        .rounded(px(4.0))
                                        .cursor_pointer()
                                        .border_1()
                                        .bg(if cw.rx_decode_enabled { ok_col.opacity(0.2) } else { bg_item })
                                        .border_color(if cw.rx_decode_enabled { ok_col } else { border_col })
                                        .text_size(px(9.5))
                                        .text_color(if cw.rx_decode_enabled { ok_col } else { text_muted })
                                        .on_click(cx.listener(|this, _, _, cx| this.cw_toggle_rx_decode(cx)))
                                        .child(if zh {
                                            if cw.rx_decode_enabled { "RX 译码: 开" } else { "RX 译码: 关" }
                                        } else if cw.rx_decode_enabled {
                                            "RX Decode: ON"
                                        } else {
                                            "RX Decode: OFF"
                                        }),
                                )
                                .when(cw.rx_decode_enabled, |el| {
                                    el.child(
                                        div()
                                            .text_size(px(9.5))
                                            .text_color(text_muted)
                                            .child(format!("~{} WPM", cw.rx_wpm)),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .id(gpui_kit::SharedString::from(format!("{prefix}-cw-clr")))
                                .px(px(6.0))
                                .py(px(1.5))
                                .rounded(px(4.0))
                                .cursor_pointer()
                                .bg(bg_item)
                                .border_1()
                                .border_color(border_col)
                                .text_size(px(9.0))
                                .text_color(text_muted)
                                .on_click(cx.listener(|this, _, _, cx| this.cw_clear_rx_text(cx)))
                                .child(if zh { "清屏" } else { "Clear" }),
                        ),
                )
                .when(cw.rx_decode_enabled || !cw.rx_text.is_empty(), |el| {
                    el.child(
                        div()
                            .w_full()
                            .px(px(8.0))
                            .py(px(5.0))
                            .rounded(px(6.0))
                            .bg(bg_item)
                            .border_1()
                            .border_color(border_col)
                            .text_size(px(10.5))
                            .text_color(ok_col)
                            .child(if cw.rx_text.is_empty() {
                                if zh { "等待 CW 音频信号 (700Hz)…".to_string() } else { "Listening for CW tone (700Hz)…".to_string() }
                            } else {
                                cw.rx_text.clone()
                            }),
                    )
                })
}
