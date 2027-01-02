use std::sync::{Arc, OnceLock};

use gpui_kit::{
    Context, Hsla, Image, ImageFormat, ImageSource, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, div, img, px,
};

use crate::state::{AppMode, AppState};
use crate::theme::palette;

pub fn app_logo_image() -> Arc<Image> {
    static LOGO: OnceLock<Arc<Image>> = OnceLock::new();
    LOGO.get_or_init(|| {
        Arc::new(Image::from_bytes(
            ImageFormat::Png,
            include_bytes!("../../assets/nrl_logo.png").to_vec(),
        ))
    })
    .clone()
}

pub fn render_nav_rail(state: &AppState, cx: &mut Context<AppState>) -> impl IntoElement + use<> {
    let p = palette();
    let zh = state.zh();
    let pulse = (state.anim_tick / 3) % 2 == 0;

    div()
        .w(px(68.0))
        .h_full()
        .flex_shrink_0()
        .bg(p.rail)
        .border_r_1()
        .border_color(p.border)
        .flex()
        .flex_col()
        .items_center()
        .py(px(8.0))
        .gap(px(5.0))
        // Brand logo (matches mobile app; click for About & Acknowledgments)
        .child(
            div()
                .id("nav-logo-about")
                .w(px(42.0))
                .h(px(42.0))
                .rounded(px(11.0))
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_center()
                .mb(px(2.0))
                .border_1()
                .border_color(if state.show_about_modal {
                    p.nrl
                } else {
                    p.border_soft
                })
                .bg(if state.show_about_modal {
                    p.nrl_soft
                } else {
                    p.card
                })
                .on_click(cx.listener(|this, _, _, cx| {
                    this.show_about_modal = !this.show_about_modal;
                    if this.show_about_modal {
                        this.show_login_modal = false;
                        this.show_settings_modal = false;
                        this.show_theme_modal = false;
                    }
                    cx.notify();
                }))
                .child(
                    img(ImageSource::Image(app_logo_image()))
                        .w(px(36.0))
                        .h(px(36.0))
                        .rounded(px(9.0)),
                ),
        )
        // Primary communication modes
        .child(mode_tile(
            "nav-nrl",
            "NRL",
            "NRL",
            state.active_mode == AppMode::Nrl,
            p.nrl,
            p.nrl_soft,
            state.mode_status_color(AppMode::Nrl),
            state.mode_voice_activity(AppMode::Nrl),
            pulse,
            AppMode::Nrl,
            cx,
        ))
        .child(mode_tile(
            "nav-fmo",
            "FMO",
            "FMO",
            state.active_mode == AppMode::Fmo,
            p.fmo,
            p.fmo_soft,
            state.mode_status_color(AppMode::Fmo),
            state.mode_voice_activity(AppMode::Fmo),
            pulse,
            AppMode::Fmo,
            cx,
        ))
        .child(mode_tile(
            "nav-dmr",
            "DMR",
            "DMR",
            state.active_mode == AppMode::Dmr,
            p.dmr,
            p.dmr_soft,
            state.mode_status_color(AppMode::Dmr),
            state.mode_voice_activity(AppMode::Dmr),
            pulse,
            AppMode::Dmr,
            cx,
        ))
        // Divider
        .child(div().w(px(36.0)).h(px(1.0)).bg(p.border).my(px(2.0)))
        // Rig Control
        .child(mode_tile(
            "nav-rig",
            "RIG",
            if zh { "电台" } else { "Rig" },
            state.active_mode == AppMode::Rig,
            p.rig,
            p.rig_soft,
            state.mode_status_color(AppMode::Rig),
            state.mode_voice_activity(AppMode::Rig),
            pulse,
            AppMode::Rig,
            cx,
        ))
        // Monitor Wall (multi-mode live dashboard)
        .child(mode_tile(
            "nav-monitor",
            "WALL",
            if zh { "大屏" } else { "Wall" },
            state.active_mode == AppMode::Monitor,
            p.wall,
            p.wall_soft,
            state.mode_status_color(AppMode::Monitor),
            state.mode_voice_activity(AppMode::Monitor),
            pulse,
            AppMode::Monitor,
            cx,
        ))
        // Serial Tunnel
        .child(mode_tile(
            "nav-serial",
            "COM",
            if zh { "串口" } else { "Port" },
            state.active_mode == AppMode::Serial,
            p.serial,
            p.serial_soft,
            state.mode_status_color(AppMode::Serial),
            state.mode_voice_activity(AppMode::Serial),
            pulse,
            AppMode::Serial,
            cx,
        ))
        // Divider
        .child(div().w(px(36.0)).h(px(1.0)).bg(p.border).my(px(2.0)))
        // Floating single-dial PTT toggle
        .child(
            div()
                .id("nav-float-ptt")
                .w(px(52.0))
                .h(px(40.0))
                .rounded(px(12.0))
                .cursor_pointer()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(2.0))
                .border_1()
                .bg(if state.floating_ptt_open { p.nrl_soft } else { p.card })
                .border_color(if state.floating_ptt_open { p.nrl } else { p.border_soft })
                .text_color(if state.floating_ptt_open { p.nrl } else { p.text_dim })
                .on_click(cx.listener(|this, _, _, cx| {
                    this.floating_ptt_open = !this.floating_ptt_open;
                    cx.notify();
                }))
                .child(div().text_xs().font_weight(gpui_kit::FontWeight::BOLD).child("PTT"))
                .child(div().text_size(px(10.0)).child(if zh { "悬浮" } else { "Float" })),
        )
        // Spacer pushes bottom controls down
        .child(div().flex_1())
        // Settings (auto-selects current mode tab)
        .child(
            div()
                .id("nav-settings")
                .w(px(52.0))
                .h(px(36.0))
                .rounded(px(12.0))
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_center()
                .border_1()
                .bg(if state.show_settings_modal { p.elevated } else { p.card })
                .border_color(if state.show_settings_modal { p.fmo } else { p.border_soft })
                .text_color(p.text_dim)
                .text_size(px(11.0))
                .on_click(cx.listener(|this, _, _, cx| {
                    if this.show_settings_modal {
                        this.show_settings_modal = false;
                        cx.notify();
                    } else {
                        this.show_login_modal = false;
                        this.show_theme_modal = false;
                        this.show_about_modal = false;
                        this.open_settings_for_active_mode(cx);
                    }
                }))
                .child(if zh { "设置" } else { "Set" }),
        )
        // Per-mode theme picker
        .child({
            let (_, _, swatch_accent) = state.theme_for_mode(state.active_mode).preview_colors();
            div()
                .id("nav-theme")
                .w(px(52.0))
                .h(px(34.0))
                .rounded(px(10.0))
                .cursor_pointer()
                .flex()
                .flex_row()
                .items_center()
                .justify_center()
                .gap(px(4.0))
                .border_1()
                .bg(if state.show_theme_modal { p.elevated } else { p.card })
                .border_color(if state.show_theme_modal {
                    gpui_kit::rgb(swatch_accent).into()
                } else {
                    p.border_soft
                })
                .text_color(if state.show_theme_modal { p.text } else { p.text_dim })
                .text_size(px(10.5))
                .font_weight(gpui_kit::FontWeight::BOLD)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.show_theme_modal = !this.show_theme_modal;
                    if this.show_theme_modal {
                        this.show_login_modal = false;
                        this.show_settings_modal = false;
                        this.show_about_modal = false;
                    }
                    cx.notify();
                }))
                .child(
                    div()
                        .w(px(8.0))
                        .h(px(8.0))
                        .rounded_full()
                        .flex_shrink_0()
                        .bg(gpui_kit::rgb(swatch_accent)),
                )
                .child(if zh { "主题" } else { "UI" })
        })
        // Built-in HTML User Manual
        .child(
            div()
                .id("nav-manual")
                .w(px(52.0))
                .h(px(28.0))
                .rounded(px(8.0))
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_center()
                .bg(p.card)
                .border_1()
                .border_color(p.border_soft)
                .text_color(p.fmo)
                .text_size(px(10.5))
                .font_weight(gpui_kit::FontWeight::BOLD)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.open_user_manual(cx);
                }))
                .child(if zh { "手册" } else { "Help" }),
        )
        // Language toggle
        .child(
            div()
                .id("nav-lang")
                .w(px(52.0))
                .h(px(30.0))
                .rounded(px(8.0))
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_center()
                .bg(p.card)
                .border_1()
                .border_color(p.border_soft)
                .text_color(p.text_muted)
                .text_size(px(11.0))
                .font_weight(gpui_kit::FontWeight::BOLD)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.lang = match this.lang {
                        crate::state::Lang::Zh => crate::state::Lang::En,
                        crate::state::Lang::En => crate::state::Lang::Zh,
                    };
                    cx.notify();
                }))
                .child(if zh { "EN" } else { "中" }),
        )
}

#[allow(clippy::too_many_arguments)]
fn mode_tile(
    id: &'static str,
    short: &'static str,
    label: impl Into<SharedString>,
    active: bool,
    accent: Hsla,
    accent_soft: Hsla,
    status_color: Hsla,
    voice_activity: Option<bool>,
    pulse: bool,
    target_mode: AppMode,
    cx: &mut Context<AppState>,
) -> impl IntoElement {
    let p = palette();
    let label = label.into();

    let (rx_fg, rx_soft) = crate::theme::mode_rx_colors(target_mode);
    let (tile_bg, tile_border) = if active {
        (accent_soft, accent)
    } else if let Some(is_tx) = voice_activity {
        if is_tx {
            (p.tx_soft, p.tx)
        } else {
            (rx_soft, rx_fg)
        }
    } else {
        (p.card, p.border_soft)
    };

    div()
        .id(id)
        .relative()
        .w(px(52.0))
        .h(px(44.0))
        .rounded(px(11.0))
        .cursor_pointer()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(2.0))
        .bg(tile_bg)
        .border_1()
        .border_color(tile_border)
        .on_click(cx.listener(move |this, _, _, cx| {
            this.set_mode(target_mode, cx);
        }))
        // Active left indicator pill
        .when(active, |el| {
            el.child(
                div()
                    .absolute()
                    .left(px(-8.0))
                    .top(px(12.0))
                    .w(px(4.0))
                    .h(px(28.0))
                    .rounded_full()
                    .bg(accent),
            )
        })
        // Top-right live RX/TX badge when voice active, otherwise subtle status dot
        .child(match voice_activity {
            Some(is_tx) => {
                let badge_bg: Hsla = if is_tx {
                    if pulse {
                        p.tx
                    } else {
                        gpui_kit::rgb(0xdc2626).into()
                    }
                } else if pulse {
                    rx_fg
                } else {
                    rx_soft
                };
                let badge_fg: Hsla = if is_tx {
                    gpui_kit::rgb(0xffffff).into()
                } else if pulse {
                    if p.is_light {
                        gpui_kit::rgb(0xffffff).into()
                    } else {
                        gpui_kit::rgb(0x061019).into()
                    }
                } else {
                    rx_fg
                };
                div()
                    .absolute()
                    .top(px(-4.0))
                    .right(px(-4.0))
                    .px(px(4.0))
                    .py(px(1.0))
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(p.rail)
                    .bg(badge_bg)
                    .text_size(px(8.0))
                    .font_weight(gpui_kit::FontWeight::EXTRA_BOLD)
                    .text_color(badge_fg)
                    .child(if is_tx { "TX" } else { "RX" })
                    .into_any_element()
            }
            None => div()
                .absolute()
                .top(px(5.0))
                .right(px(5.0))
                .w(px(7.0))
                .h(px(7.0))
                .rounded_full()
                .bg(status_color)
                .into_any_element(),
        })
        .child(
            div()
                .text_xs()
                .font_weight(gpui_kit::FontWeight::EXTRA_BOLD)
                .text_color(if active { accent } else { p.text })
                .child(short),
        )
        .child(
            div()
                .text_size(px(10.0))
                .text_color(if active { accent } else { p.text_muted })
                .child(label),
        )
}

use gpui_kit::prelude::FluentBuilder as _;
