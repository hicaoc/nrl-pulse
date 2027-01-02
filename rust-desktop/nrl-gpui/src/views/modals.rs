use gpui_kit::component::input::{Input, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, Entity, FontWeight, ImageSource, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, img, px, rgb, rgba,
};

use crate::state::{AppMode, AppState, NrlLoginMethod, SettingsTab, short_id};
use crate::theme::{ThemePreset, codec_colors, palette};
use crate::views::nav_rail::app_logo_image;

pub struct ModalInputs {
    pub login_user: Entity<InputState>,
    pub login_pass: Entity<InputState>,
    pub login_token: Entity<InputState>,
    pub callsign: Entity<InputState>,
    pub ptt_key: Entity<InputState>,
    pub dmr_callsign: Entity<InputState>,
    pub dmr_id: Entity<InputState>,
    pub dmr_server: Entity<InputState>,
    pub dmr_port: Entity<InputState>,
    pub dmr_pass: Entity<InputState>,
    pub dmr_cc: Entity<InputState>,
    pub dmr_essid: Entity<InputState>,
    pub fmo_hamptt_user: Entity<InputState>,
    pub fmo_hamptt_pass: Entity<InputState>,
}

pub fn render_login_modal(
    state: &AppState,
    inputs: &ModalInputs,
    cx: &mut Context<AppState>,
) -> impl IntoElement {
    let p = palette();
    let zh = state.zh();

    div()
        .id("login-modal-backdrop")
        .absolute()
        .inset_0()
        .occlude()
        .bg(rgba(0x000000aa))
        .flex()
        .items_center()
        .justify_center()
        .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
        .on_mouse_up(gpui_kit::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            div()
                .w(px(460.0))
                .p(px(20.0))
                .rounded(px(16.0))
                .bg(p.card)
                .border_1()
                .border_color(p.border)
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .items_center()
                        .child(
                            div()
                                .text_base()
                                .font_weight(gpui_kit::FontWeight::BOLD)
                                .text_color(p.text)
                                .child(if zh { "平台账号登录" } else { "Platform Login" }),
                        )
                        .child(
                            div()
                                .id("login-close")
                                .px(px(8.0))
                                .py(px(2.0))
                                .rounded(px(6.0))
                                .cursor_pointer()
                                .bg(p.elevated)
                                .text_color(p.text_dim)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.show_login_modal = false;
                                    cx.notify();
                                }))
                                .child("×"),
                        ),
                )
                .child({
                    let has_tok = state.server_has_token(&state.config.server);
                    let has_acct = state.server_has_saved_account(&state.config.server);
                    let srv_title = if state.config.server_name.trim().is_empty() {
                        state.config.server.clone()
                    } else {
                        format!("{} ({})", state.config.server_name, state.config.server)
                    };
                    div()
                        .px(px(10.0))
                        .py(px(7.0))
                        .rounded(px(9.0))
                        .bg(p.elevated)
                        .border_1()
                        .border_color(if has_tok { p.ok } else { p.border_soft })
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(gpui_kit::FontWeight::BOLD)
                                .text_color(if has_tok { p.ok } else { p.text_dim })
                                .overflow_hidden()
                                .child(srv_title),
                        )
                        .when(has_tok, |el| {
                            el.child(
                                div()
                                    .px(px(6.0))
                                    .py(px(2.0))
                                    .rounded(px(5.0))
                                    .bg(p.ok_soft)
                                    .text_size(px(10.0))
                                    .font_weight(gpui_kit::FontWeight::BOLD)
                                    .text_color(p.ok)
                                    .flex_shrink_0()
                                    .child(if zh { "已有 Token" } else { "Has Token" }),
                            )
                        })
                        .when(!has_tok && has_acct, |el| {
                            el.child(
                                div()
                                    .px(px(6.0))
                                    .py(px(2.0))
                                    .rounded(px(5.0))
                                    .bg(p.card)
                                    .text_size(px(10.0))
                                    .text_color(p.text_muted)
                                    .flex_shrink_0()
                                    .child(if zh { "已存账号" } else { "Saved Acct" }),
                            )
                        })
                })
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(px(6.0))
                        .child(
                            div()
                                .id("login-mode-hamptt")
                                .px(px(11.0))
                                .py(px(6.0))
                                .rounded(px(8.0))
                                .cursor_pointer()
                                .text_xs()
                                .whitespace_nowrap()
                                .font_weight(if state.nrl_login_method == NrlLoginMethod::Hamptt {
                                    FontWeight::BOLD
                                } else {
                                    FontWeight::NORMAL
                                })
                                .bg(if state.nrl_login_method == NrlLoginMethod::Hamptt {
                                    p.fmo_soft
                                } else {
                                    p.elevated
                                })
                                .border_1()
                                .border_color(if state.nrl_login_method == NrlLoginMethod::Hamptt {
                                    p.fmo
                                } else {
                                    p.border_soft
                                })
                                .text_color(if state.nrl_login_method == NrlLoginMethod::Hamptt {
                                    p.fmo
                                } else {
                                    p.text_dim
                                })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.nrl_login_method = NrlLoginMethod::Hamptt;
                                    this.login_error.clear();
                                    cx.notify();
                                }))
                                .child(if zh { "hamptt 账号密码" } else { "hamptt Account" }),
                        )
                        .child(
                            div()
                                .id("login-mode-local")
                                .px(px(11.0))
                                .py(px(6.0))
                                .rounded(px(8.0))
                                .cursor_pointer()
                                .text_xs()
                                .whitespace_nowrap()
                                .font_weight(if state.nrl_login_method == NrlLoginMethod::Local {
                                    FontWeight::BOLD
                                } else {
                                    FontWeight::NORMAL
                                })
                                .bg(if state.nrl_login_method == NrlLoginMethod::Local {
                                    p.fmo_soft
                                } else {
                                    p.elevated
                                })
                                .border_1()
                                .border_color(if state.nrl_login_method == NrlLoginMethod::Local {
                                    p.fmo
                                } else {
                                    p.border_soft
                                })
                                .text_color(if state.nrl_login_method == NrlLoginMethod::Local {
                                    p.fmo
                                } else {
                                    p.text_dim
                                })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.nrl_login_method = NrlLoginMethod::Local;
                                    this.login_error.clear();
                                    cx.notify();
                                }))
                                .child(if zh { "本服务器账号密码" } else { "Server Account" }),
                        )
                        .child(
                            div()
                                .id("login-mode-token")
                                .px(px(11.0))
                                .py(px(6.0))
                                .rounded(px(8.0))
                                .cursor_pointer()
                                .text_xs()
                                .whitespace_nowrap()
                                .font_weight(if state.nrl_login_method == NrlLoginMethod::Token {
                                    FontWeight::BOLD
                                } else {
                                    FontWeight::NORMAL
                                })
                                .bg(if state.nrl_login_method == NrlLoginMethod::Token {
                                    p.fmo_soft
                                } else {
                                    p.elevated
                                })
                                .border_1()
                                .border_color(if state.nrl_login_method == NrlLoginMethod::Token {
                                    p.fmo
                                } else {
                                    p.border_soft
                                })
                                .text_color(if state.nrl_login_method == NrlLoginMethod::Token {
                                    p.fmo
                                } else {
                                    p.text_dim
                                })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.nrl_login_method = NrlLoginMethod::Token;
                                    this.login_error.clear();
                                    cx.notify();
                                }))
                                .child("Token"),
                        ),
                )
                .when(state.nrl_login_method == NrlLoginMethod::Hamptt, |el| {
                    el.child(field_row(
                        if zh { "hamptt 账号（呼号 / 手机号）" } else { "hamptt Account" },
                        Input::new(&inputs.login_user),
                    ))
                    .child(field_row(
                        if zh { "hamptt 密码" } else { "hamptt Password" },
                        Input::new(&inputs.login_pass),
                    ))
                })
                .when(state.nrl_login_method == NrlLoginMethod::Local, |el| {
                    el.child(field_row(
                        if zh { "本服用户名" } else { "Server Username" },
                        Input::new(&inputs.login_user),
                    ))
                    .child(field_row(
                        if zh { "本服密码" } else { "Server Password" },
                        Input::new(&inputs.login_pass),
                    ))
                })
                .when(state.nrl_login_method == NrlLoginMethod::Token, |el| {
                    el.child(field_row("Token", Input::new(&inputs.login_token)))
                })
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(p.text_muted)
                        .child(if zh {
                            "每个服务器的账号、密码与 Token 将自动分别保存，切换服务器时自动恢复。"
                        } else {
                            "Username, password, and token are saved per server and restored automatically on switch."
                        }),
                )
                .child({
                    let raw_srv = if !state.platform_api_base.trim().is_empty() {
                        state.platform_api_base.trim()
                    } else {
                        state.config.server.trim()
                    };
                    let server_web_url: Option<String> = if raw_srv.is_empty() {
                        None
                    } else if raw_srv.starts_with("http://") || raw_srv.starts_with("https://") {
                        Some(raw_srv.to_string())
                    } else if raw_srv.parse::<std::net::IpAddr>().is_ok()
                        || raw_srv.eq_ignore_ascii_case("localhost")
                    {
                        Some(format!("http://{raw_srv}"))
                    } else {
                        Some(format!("https://{raw_srv}"))
                    };
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(px(8.0))
                        .when_some(server_web_url, |el, srv_url| {
                            el.child(
                                div()
                                    .id("login-open-server-web")
                                    .px(px(10.0))
                                    .py(px(5.0))
                                    .rounded(px(7.0))
                                    .cursor_pointer()
                                    .bg(p.elevated)
                                    .border_1()
                                    .border_color(p.nrl)
                                    .text_size(px(11.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(p.nrl)
                                    .whitespace_nowrap()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.open_external_url(&srv_url, cx);
                                    }))
                                    .child(if zh {
                                        "打开当前服务器注册/登录 ↗"
                                    } else {
                                        "Open Server Web ↗"
                                    }),
                            )
                        })
                        .child(
                            div()
                                .id("login-open-hamptt-reg")
                                .px(px(10.0))
                                .py(px(5.0))
                                .rounded(px(7.0))
                                .cursor_pointer()
                                .bg(p.elevated)
                                .border_1()
                                .border_color(p.fmo)
                                .text_size(px(11.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.fmo)
                                .whitespace_nowrap()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.open_external_url("https://www.hamptt.com", cx);
                                }))
                                .child(if zh {
                                    "打开 hamptt.com 注册统一账号 ↗"
                                } else {
                                    "Register at hamptt.com ↗"
                                }),
                        )
                })
                .when(!state.login_error.is_empty(), |el| {
                    el.child(
                        div()
                            .p(px(8.0))
                            .rounded(px(8.0))
                            .bg(p.tx_soft)
                            .text_xs()
                            .text_color(p.tx)
                            .child(state.login_error.clone()),
                    )
                })
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(8.0))
                        .when(state.platform_logged_in, |el| {
                            el.child(
                                div()
                                    .id("login-logout-btn")
                                    .px(px(14.0))
                                    .py(px(8.0))
                                    .rounded(px(9.0))
                                    .cursor_pointer()
                                    .bg(p.elevated)
                                    .text_xs()
                                    .text_color(p.text_dim)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.logout_platform(cx);
                                    }))
                                    .child(if zh { "退出登录" } else { "Logout" }),
                            )
                        })
                        .child(
                            div()
                                .id("login-submit-btn")
                                .px(px(18.0))
                                .py(px(8.0))
                                .rounded(px(9.0))
                                .cursor_pointer()
                                .bg(p.fmo)
                                .text_xs()
                                .font_weight(gpui_kit::FontWeight::BOLD)
                                .text_color(gpui_kit::rgb(0x061019))
                                .on_click(cx.listener({
                                    let tok = inputs.login_token.clone();
                                    let usr = inputs.login_user.clone();
                                    let pwd = inputs.login_pass.clone();
                                    move |this, _, _, cx| {
                                        let host = this.config.server.clone();
                                        match this.nrl_login_method {
                                            NrlLoginMethod::Hamptt => {
                                                let u = usr.read(cx).value().to_string();
                                                let pw = pwd.read(cx).value().to_string();
                                                this.login_with_hamptt(host, u, pw, cx);
                                            }
                                            NrlLoginMethod::Local => {
                                                let u = usr.read(cx).value().to_string();
                                                let pw = pwd.read(cx).value().to_string();
                                                this.login_with_password(host, u, pw, cx);
                                            }
                                            NrlLoginMethod::Token => {
                                                let token = tok.read(cx).value().to_string();
                                                this.login_with_token(host, token, cx);
                                            }
                                        }
                                    }
                                }))
                                .child(if state.login_busy {
                                    if zh { "登录中…" } else { "Signing in…" }
                                } else if zh {
                                    "登录"
                                } else {
                                    "Sign In"
                                }),
                        ),
                ),
        )
}

pub fn render_settings_modal(
    state: &AppState,
    inputs: &ModalInputs,
    cx: &mut Context<AppState>,
) -> impl IntoElement {
    let p = palette();
    let zh = state.zh();
    let tab = state.settings_tab;
    let total_rec_count = state.recordings.len();
    let total_rec_mb: f64 =
        state.recordings.iter().map(|r| r.size_bytes as f64).sum::<f64>() / (1024.0 * 1024.0);
    let rec_dir_str = nrl_core::recordings::recordings_root_dir(&state.config.voice_save_path)
        .to_string_lossy()
        .to_string();

    let rec_switch_card = |id: &'static str,
                           mode: AppMode,
                           title: &'static str,
                           subtitle: &'static str,
                           proto_tag: &'static str,
                           accent: gpui_kit::Hsla,
                           soft: gpui_kit::Hsla,
                           cx: &mut Context<AppState>| {
        let on = state.is_mode_recording(mode);
        let cnt = state
            .recordings
            .iter()
            .filter(|r| r.protocol.eq_ignore_ascii_case(proto_tag))
            .count();
        div()
            .id(id)
            .flex_1()
            .min_w_0()
            .px(px(12.0))
            .py(px(10.0))
            .rounded(px(10.0))
            .cursor_pointer()
            .bg(if on { soft } else { p.canvas })
            .border_1()
            .border_color(if on { accent } else { p.border_soft })
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.toggle_mode_recording(mode, cx);
            }))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .min_w_0()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui_kit::FontWeight::BOLD)
                            .text_color(if on { accent } else { p.text })
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(px(10.0))
                            .text_color(p.text_muted)
                            .child(format!("{subtitle} · {cnt} {}", if zh { "条" } else { "clips" })),
                    ),
            )
            .child(
                div()
                    .px(px(8.0))
                    .py(px(3.0))
                    .rounded_full()
                    .flex_shrink_0()
                    .bg(if on { accent } else { p.elevated })
                    .border_1()
                    .border_color(if on { accent } else { p.border_soft })
                    .text_size(px(10.0))
                    .font_weight(gpui_kit::FontWeight::EXTRA_BOLD)
                    .text_color(if on {
                        gpui_kit::rgb(if p.is_light { 0xffffff } else { 0x061019 }).into()
                    } else {
                        p.text_muted
                    })
                    .child(if on {
                        if zh { "已开启" } else { "ON" }
                    } else if zh {
                        "已关闭"
                    } else {
                        "OFF"
                    }),
            )
    };

    let section_header = |label: &'static str, accent: gpui_kit::Hsla| {
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.0))
            .child(div().w(px(3.0)).h(px(12.0)).rounded_full().bg(accent))
            .child(
                div()
                    .text_xs()
                    .font_weight(gpui_kit::FontWeight::BOLD)
                    .text_color(p.text)
                    .child(label),
            )
    };

    div()
        .id("settings-modal-backdrop")
        .absolute()
        .inset_0()
        .occlude()
        .bg(rgba(if p.is_light { 0x0f172a55 } else { 0x00000099 }))
        .flex()
        .items_center()
        .justify_center()
        .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
        .on_mouse_up(gpui_kit::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            div()
                .w(px(680.0))
                .max_h(px(640.0))
                .p(px(20.0))
                .rounded(px(16.0))
                .bg(p.card)
                .border_1()
                .border_color(p.border)
                .flex()
                .flex_col()
                .gap(px(12.0))
                // Header
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .items_center()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .child(
                                    div()
                                        .text_base()
                                        .font_weight(gpui_kit::FontWeight::BOLD)
                                        .text_color(p.text)
                                        .child(if zh { "参数设置" } else { "Settings" }),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(p.text_muted)
                                        .child(if zh {
                                            "各模式连接参数、身份凭证与通话录音管理"
                                        } else {
                                            "Mode connection params, identity & call recordings"
                                        }),
                                ),
                        )
                        .child(
                            div()
                                .id("settings-close")
                                .w(px(28.0))
                                .h(px(28.0))
                                .rounded(px(7.0))
                                .cursor_pointer()
                                .flex()
                                .items_center()
                                .justify_center()
                                .bg(p.elevated)
                                .text_color(p.text_dim)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.show_settings_modal = false;
                                    cx.notify();
                                }))
                                .child("×"),
                        ),
                )
                // 5 Segmented tabs
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(8.0))
                        .child(s_tab("stab-nrl", "NRL", tab == SettingsTab::Nrl, p.nrl, p.nrl_soft, SettingsTab::Nrl, cx))
                        .child(s_tab("stab-fmo", "FMO", tab == SettingsTab::Fmo, p.fmo, p.fmo_soft, SettingsTab::Fmo, cx))
                        .child(s_tab("stab-dmr", "DMR", tab == SettingsTab::Dmr, p.dmr, p.dmr_soft, SettingsTab::Dmr, cx))
                        .child(s_tab(
                            "stab-audio",
                            if zh { "音频" } else { "Audio" },
                            tab == SettingsTab::Audio,
                            p.ok,
                            p.ok_soft,
                            SettingsTab::Audio,
                            cx,
                        ))
                        .child(s_tab(
                            "stab-rec",
                            if zh { "录音与通用" } else { "Recordings" },
                            tab == SettingsTab::Recordings,
                            p.wall,
                            p.wall_soft,
                            SettingsTab::Recordings,
                            cx,
                        )),
                )
                // Scrollable body
                .child(
                    div()
                        .id("settings-body-scroll")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap(px(12.0))
                        .child(match tab {
                            SettingsTab::Nrl => div()
                                .flex()
                                .flex_col()
                                .gap(px(12.0))
                                // Card 1: Identity & Hotkey
                                .child(
                                    div()
                                        .p(px(14.0))
                                        .rounded(px(12.0))
                                        .bg(p.elevated)
                                        .border_1()
                                        .border_color(p.border_soft)
                                        .flex()
                                        .flex_col()
                                        .gap(px(10.0))
                                        .child(section_header(
                                            if zh { "本机身份与快捷键" } else { "Identity & Hotkey" },
                                            p.nrl,
                                        ))
                                        .child(
                                            div()
                                                .flex()
                                                .flex_row()
                                                .gap(px(12.0))
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .child(field_row(
                                                            if zh { "本机呼号 (SSID 110)" } else { "Callsign (SSID 110)" },
                                                            Input::new(&inputs.callsign),
                                                        )),
                                                )
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .child(field_row(
                                                            if zh { "PTT 热键" } else { "PTT Key" },
                                                            Input::new(&inputs.ptt_key),
                                                        )),
                                                ),
                                        ),
                                )
                                // Card 2: Codec & Recording
                                .child(
                                    div()
                                        .p(px(14.0))
                                        .rounded(px(12.0))
                                        .bg(p.elevated)
                                        .border_1()
                                        .border_color(p.border_soft)
                                        .flex()
                                        .flex_col()
                                        .gap(px(10.0))
                                        .child(section_header(
                                            if zh { "音频编码与录音" } else { "Codec & Recording" },
                                            p.nrl,
                                        ))
                                        .child(
                                            div()
                                                .flex()
                                                .flex_row()
                                                .items_center()
                                                .justify_between()
                                                .child(div().text_xs().text_color(p.text_dim).child(if zh { "NRL 语音编码" } else { "Voice Codec" }))
                                                .child(
                                                    div()
                                                        .flex()
                                                        .flex_row()
                                                        .gap(px(8.0))
                                                        .child({
                                                            let active = state.config.voice_codec != "opus";
                                                            let (c_fg, c_bg, c_bd) = codec_colors("G.711");
                                                            div()
                                                                .id("nrl-codec-alaw")
                                                                .px(px(12.0))
                                                                .py(px(5.0))
                                                                .rounded(px(7.0))
                                                                .cursor_pointer()
                                                                .text_xs()
                                                                .font_weight(if active { gpui_kit::FontWeight::BOLD } else { gpui_kit::FontWeight::NORMAL })
                                                                .bg(if active { c_bg } else { p.card })
                                                                .border_1()
                                                                .border_color(if active { c_bd } else { p.border_soft })
                                                                .text_color(if active { c_fg } else { p.text_dim })
                                                                .on_click(cx.listener(|this, _, _, cx| {
                                                                    let mut next = this.config.clone();
                                                                    next.voice_codec = "alaw".into();
                                                                    this.save_runtime_config(next, cx);
                                                                }))
                                                                .child("G.711")
                                                        })
                                                        .child({
                                                            let active = state.config.voice_codec == "opus";
                                                            let (c_fg, c_bg, c_bd) = codec_colors("OPUS");
                                                            div()
                                                                .id("nrl-codec-opus")
                                                                .px(px(12.0))
                                                                .py(px(5.0))
                                                                .rounded(px(7.0))
                                                                .cursor_pointer()
                                                                .text_xs()
                                                                .font_weight(if active { gpui_kit::FontWeight::BOLD } else { gpui_kit::FontWeight::NORMAL })
                                                                .bg(if active { c_bg } else { p.card })
                                                                .border_1()
                                                                .border_color(if active { c_bd } else { p.border_soft })
                                                                .text_color(if active { c_fg } else { p.text_dim })
                                                                .on_click(cx.listener(|this, _, _, cx| {
                                                                    let mut next = this.config.clone();
                                                                    next.voice_codec = "opus".into();
                                                                    this.save_runtime_config(next, cx);
                                                                }))
                                                                .child("Opus")
                                                        }),
                                                ),
                                        )
                                        .child(rec_switch_card(
                                            "set-rec-nrl",
                                            AppMode::Nrl,
                                            if zh { "NRL 通话录音" } else { "NRL Recording" },
                                            if zh { "自动保存收发 WAV" } else { "Auto-save RX/TX WAV" },
                                            "NRL",
                                            p.rx_nrl,
                                            p.rx_nrl_soft,
                                            cx,
                                        )),
                                )
                                .into_any_element(),
                            SettingsTab::Fmo => {
                                let slots: &[(&'static str, &str)] = &[
                                    ("cert_user", "用户证书 · cert_user.json"),
                                    ("cert_int", "中级证书 · cert_int.json"),
                                    ("cert_root", "根证书 · cert_root.json"),
                                    ("cert_devicekey", "设备密钥 · cert_devicekey.json"),
                                ];
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(12.0))
                                    // Card 1: 3-col identity summary
                                    .child(
                                        div()
                                            .p(px(14.0))
                                            .rounded(px(12.0))
                                            .bg(p.elevated)
                                            .border_1()
                                            .border_color(p.border_soft)
                                            .flex()
                                            .flex_col()
                                            .gap(px(10.0))
                                            .child(section_header(
                                                if zh { "FMO 身份摘要" } else { "FMO Identity" },
                                                p.fmo,
                                            ))
                                            .child(
                                                div()
                                                    .flex()
                                                    .flex_row()
                                                    .gap(px(10.0))
                                                    .child(
                                                        div()
                                                            .flex_1()
                                                            .p(px(9.0))
                                                            .rounded(px(8.0))
                                                            .bg(p.card)
                                                            .border_1()
                                                            .border_color(p.border_soft)
                                                            .flex()
                                                            .flex_col()
                                                            .gap(px(2.0))
                                                            .child(div().text_size(px(10.0)).text_color(p.text_muted).child(if zh { "呼号" } else { "Callsign" }))
                                                            .child(div().text_sm().font_weight(gpui_kit::FontWeight::BOLD).text_color(p.text).child(if state.fmo.callsign.is_empty() { "-".to_string() } else { state.fmo.callsign.clone() })),
                                                    )
                                                    .child(
                                                        div()
                                                            .flex_1()
                                                            .p(px(9.0))
                                                            .rounded(px(8.0))
                                                            .bg(p.card)
                                                            .border_1()
                                                            .border_color(p.border_soft)
                                                            .flex()
                                                            .flex_col()
                                                            .gap(px(2.0))
                                                            .child(div().text_size(px(10.0)).text_color(p.text_muted).child("UID"))
                                                            .child(div().text_sm().font_weight(gpui_kit::FontWeight::BOLD).text_color(p.text).child(state.fmo.uid.to_string())),
                                                    )
                                                    .child(
                                                        div()
                                                            .flex_1()
                                                            .p(px(9.0))
                                                            .rounded(px(8.0))
                                                            .bg(p.card)
                                                            .border_1()
                                                            .border_color(p.border_soft)
                                                            .flex()
                                                            .flex_col()
                                                            .gap(px(2.0))
                                                            .child(div().text_size(px(10.0)).text_color(p.text_muted).child("Passcode"))
                                                            .child(div().text_sm().font_weight(gpui_kit::FontWeight::BOLD).text_color(p.text).child(if state.fmo.passcode.is_empty() { "-".to_string() } else { state.fmo.passcode.clone() })),
                                                    ),
                                            ),
                                    )
                                    // Card 2: hamptt login & auto-install certificate
                                    .child(
                                        div()
                                            .p(px(14.0))
                                            .rounded(px(12.0))
                                            .bg(p.elevated)
                                            .border_1()
                                            .border_color(p.border_soft)
                                            .flex()
                                            .flex_col()
                                            .gap(px(10.0))
                                            .child(
                                                div()
                                                    .flex()
                                                    .flex_row()
                                                    .items_center()
                                                    .justify_between()
                                                    .gap(px(8.0))
                                                    .child(section_header(
                                                        if zh {
                                                            "登录 hamptt · 自动安装证书"
                                                        } else {
                                                            "Sign in hamptt · Auto-install Cert"
                                                        },
                                                        p.fmo,
                                                    ))
                                                    .child(
                                                        div()
                                                            .id("fmo-hamptt-register")
                                                            .px(px(9.0))
                                                            .py(px(3.0))
                                                            .rounded(px(6.0))
                                                            .cursor_pointer()
                                                            .bg(p.card)
                                                            .border_1()
                                                            .border_color(p.fmo)
                                                            .text_size(px(11.0))
                                                            .font_weight(FontWeight::BOLD)
                                                            .text_color(p.fmo)
                                                            .whitespace_nowrap()
                                                            .on_click(cx.listener(|this, _, _, cx| {
                                                                this.open_external_url(
                                                                    "https://www.hamptt.com",
                                                                    cx,
                                                                );
                                                            }))
                                                            .child(if zh {
                                                                "前往 hamptt.com 注册账号 ↗"
                                                            } else {
                                                                "Register at hamptt.com ↗"
                                                            }),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(11.0))
                                                    .line_height(px(16.0))
                                                    .text_color(p.text_muted)
                                                    .child(if zh {
                                                        "登录 www.hamptt.com 账号后自动绑定本机设备，并一键签发安装全套证书（用户/中级/根证书与设备密钥）。"
                                                    } else {
                                                        "Sign in to www.hamptt.com to auto-bind this device and install the full certificate bundle."
                                                    }),
                                            )
                                            .child(
                                                div()
                                                    .flex()
                                                    .flex_row()
                                                    .gap(px(10.0))
                                                    .child(
                                                        div().flex_1().min_w_0().child(field_row(
                                                            if zh {
                                                                "账号（呼号 / 手机号）"
                                                            } else {
                                                                "Account (Callsign / Phone)"
                                                            },
                                                            Input::new(&inputs.fmo_hamptt_user),
                                                        )),
                                                    )
                                                    .child(
                                                        div().flex_1().min_w_0().child(field_row(
                                                            if zh { "密码" } else { "Password" },
                                                            Input::new(&inputs.fmo_hamptt_pass),
                                                        )),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .flex()
                                                    .flex_row()
                                                    .items_center()
                                                    .justify_between()
                                                    .gap(px(10.0))
                                                    .child(
                                                        div()
                                                            .flex_1()
                                                            .min_w_0()
                                                            .text_size(px(11.0))
                                                            .text_color(match &state.fmo.hamptt_status {
                                                                Some((_, true)) => p.tx,
                                                                Some((_, false)) => p.ok,
                                                                None => p.text_muted,
                                                            })
                                                            .child(match &state.fmo.hamptt_status {
                                                                Some((msg, _)) => msg.clone(),
                                                                None => "https://www.hamptt.com".to_string(),
                                                            }),
                                                    )
                                                    .child(
                                                        div()
                                                            .id("fmo-hamptt-install-btn")
                                                            .px(px(14.0))
                                                            .py(px(7.0))
                                                            .rounded(px(8.0))
                                                            .cursor_pointer()
                                                            .flex_shrink_0()
                                                            .bg(p.fmo)
                                                            .text_xs()
                                                            .font_weight(FontWeight::BOLD)
                                                            .text_color(rgb(if p.is_light {
                                                                0xffffff
                                                            } else {
                                                                0x061019
                                                            }))
                                                            .whitespace_nowrap()
                                                            .on_click(cx.listener({
                                                                let usr = inputs.fmo_hamptt_user.clone();
                                                                let pwd = inputs.fmo_hamptt_pass.clone();
                                                                move |this, _, _, cx| {
                                                                    let u = usr.read(cx).value().to_string();
                                                                    let pw = pwd.read(cx).value().to_string();
                                                                    this.fmo_hamptt_login_and_install(u, pw, cx);
                                                                }
                                                            }))
                                                            .child(if state.fmo.hamptt_busy {
                                                                if zh {
                                                                    "正在签发安装…"
                                                                } else {
                                                                    "Installing…"
                                                                }
                                                            } else if zh {
                                                                "登录并自动安装证书"
                                                            } else {
                                                                "Sign in & Install Cert"
                                                            }),
                                                    ),
                                            ),
                                    )
                                    // Card 3: 2x2 Certificate import grid
                                    .child(
                                        div()
                                            .p(px(14.0))
                                            .rounded(px(12.0))
                                            .bg(p.elevated)
                                            .border_1()
                                            .border_color(p.border_soft)
                                            .flex()
                                            .flex_col()
                                            .gap(px(10.0))
                                            .child(section_header(
                                                if zh { "设备证书导入" } else { "Certificate Files" },
                                                p.fmo,
                                            ))
                                            .child(
                                                div()
                                                    .flex()
                                                    .flex_row()
                                                    .flex_wrap()
                                                    .gap(px(8.0))
                                                    .children(slots.iter().enumerate().map(|(i, (slot, label))| {
                                                        let slot = *slot;
                                                        let ready = state.fmo.cert_names.iter().any(|n| n == slot);
                                                        div()
                                                            .id(short_id("fmo-cert", i))
                                                            .w(px(296.0))
                                                            .px(px(12.0))
                                                            .py(px(10.0))
                                                            .rounded(px(9.0))
                                                            .cursor_pointer()
                                                            .flex()
                                                            .flex_row()
                                                            .justify_between()
                                                            .items_center()
                                                            .bg(if ready { p.ok_soft } else { p.card })
                                                            .border_1()
                                                            .border_color(if ready { p.ok } else { p.border_soft })
                                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                                this.import_fmo_cert(slot, cx);
                                                            }))
                                                            .child(div().text_xs().text_color(p.text).child(*label))
                                                            .child(
                                                                div()
                                                                    .text_size(px(10.5))
                                                                    .font_weight(gpui_kit::FontWeight::BOLD)
                                                                    .text_color(if ready { p.ok } else { p.fmo })
                                                                    .whitespace_nowrap()
                                                                    .child(if ready { "✓ 已导入" } else { "导入…" }),
                                                            )
                                                    })),
                                            ),
                                    )
                                    // Card 3: FMO recording toggle
                                    .child(rec_switch_card(
                                        "set-rec-fmo",
                                        AppMode::Fmo,
                                        if zh { "FMO 通话录音" } else { "FMO Recording" },
                                        if zh { "自动保存收发 WAV" } else { "Auto-save RX/TX WAV" },
                                        "FMO",
                                        p.rx_fmo,
                                        p.rx_fmo_soft,
                                        cx,
                                    ))
                                    .into_any_element()
                            }
                            SettingsTab::Dmr => div()
                                .flex()
                                .flex_col()
                                .gap(px(12.0))
                                // Card 1: Presets
                                .child(
                                    div()
                                        .p(px(12.0))
                                        .rounded(px(12.0))
                                        .bg(p.elevated)
                                        .border_1()
                                        .border_color(p.border_soft)
                                        .flex()
                                        .flex_col()
                                        .gap(px(8.0))
                                        .child(section_header(
                                            if zh { "预设网络" } else { "Network Presets" },
                                            p.dmr,
                                        ))
                                        .child(
                                            div()
                                                .flex()
                                                .flex_wrap()
                                                .gap(px(6.0))
                                                .children(state.dmr_presets.iter().enumerate().map(|(i, pr)| {
                                                    let active = state.dmr_snapshot.config.network_type == pr.id;
                                                    let pr = pr.clone();
                                                    div()
                                                        .id(short_id("dmr-preset", i))
                                                        .px(px(10.0))
                                                        .py(px(4.0))
                                                        .rounded_full()
                                                        .cursor_pointer()
                                                        .text_size(px(11.0))
                                                        .font_weight(if active { gpui_kit::FontWeight::BOLD } else { gpui_kit::FontWeight::NORMAL })
                                                        .bg(if active { p.dmr_soft } else { p.card })
                                                        .border_1()
                                                        .border_color(if active { p.dmr } else { p.border_soft })
                                                        .text_color(if active { p.dmr } else { p.text_dim })
                                                        .on_click(cx.listener({
                                                            let srv_in = inputs.dmr_server.clone();
                                                            let port_in = inputs.dmr_port.clone();
                                                            move |this, _, window, cx| {
                                                                let mut cfg = this.dmr_snapshot.config.clone();
                                                                cfg.network_type = pr.id.clone();
                                                                if !pr.default_server.is_empty() {
                                                                    cfg.server = pr.default_server.clone();
                                                                    srv_in.update(cx, |s, cx| s.set_value(pr.default_server.clone(), window, cx));
                                                                }
                                                                if pr.default_port > 0 {
                                                                    cfg.port = pr.default_port;
                                                                    port_in.update(cx, |s, cx| s.set_value(pr.default_port.to_string(), window, cx));
                                                                }
                                                                this.dmr_snapshot.config = cfg;
                                                                cx.notify();
                                                            }
                                                        }))
                                                        .child(pr.display_name.clone())
                                                })),
                                        ),
                                )
                                // Card 2: Identity & RF
                                .child(
                                    div()
                                        .p(px(14.0))
                                        .rounded(px(12.0))
                                        .bg(p.elevated)
                                        .border_1()
                                        .border_color(p.border_soft)
                                        .flex()
                                        .flex_col()
                                        .gap(px(10.0))
                                        .child(section_header(
                                            if zh { "台站身份与射频" } else { "Station & RF" },
                                            p.dmr,
                                        ))
                                        .child(
                                            div()
                                                .flex()
                                                .flex_row()
                                                .gap(px(12.0))
                                                .child(div().flex_1().min_w_0().child(field_row(if zh { "呼号" } else { "Callsign" }, Input::new(&inputs.dmr_callsign))))
                                                .child(div().flex_1().min_w_0().child(field_row("DMR ID", Input::new(&inputs.dmr_id)))),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .flex_row()
                                                .gap(px(12.0))
                                                .child(div().flex_1().min_w_0().child(field_row("ESSID (0-100)", Input::new(&inputs.dmr_essid))))
                                                .child(div().flex_1().min_w_0().child(field_row("Color Code (0-15)", Input::new(&inputs.dmr_cc)))),
                                        ),
                                )
                                // Card 3: Server & Auth
                                .child(
                                    div()
                                        .p(px(14.0))
                                        .rounded(px(12.0))
                                        .bg(p.elevated)
                                        .border_1()
                                        .border_color(p.border_soft)
                                        .flex()
                                        .flex_col()
                                        .gap(px(10.0))
                                        .child(section_header(
                                            if zh { "服务器与认证" } else { "Server & Auth" },
                                            p.dmr,
                                        ))
                                        .child(
                                            div()
                                                .flex()
                                                .flex_row()
                                                .gap(px(12.0))
                                                .child(div().flex_1().min_w_0().child(field_row(if zh { "服务器地址" } else { "Server" }, Input::new(&inputs.dmr_server))))
                                                .child(div().w(px(120.0)).flex_shrink_0().child(field_row(if zh { "端口" } else { "Port" }, Input::new(&inputs.dmr_port)))),
                                        )
                                        .child(field_row(if zh { "热点密码" } else { "Password" }, Input::new(&inputs.dmr_pass))),
                                )
                                // Card 4: RadioID & Recording
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .gap(px(10.0))
                                        .items_stretch()
                                        .child(
                                            div()
                                                .flex_1()
                                                .px(px(12.0))
                                                .py(px(10.0))
                                                .rounded(px(10.0))
                                                .bg(p.elevated)
                                                .border_1()
                                                .border_color(p.border_soft)
                                                .flex()
                                                .flex_row()
                                                .items_center()
                                                .justify_between()
                                                .child(
                                                    div()
                                                        .flex()
                                                        .flex_col()
                                                        .gap(px(2.0))
                                                        .child(div().text_xs().font_weight(gpui_kit::FontWeight::BOLD).text_color(p.text).child("RadioID"))
                                                        .child(div().text_size(px(10.0)).text_color(p.text_muted).child(format!("{} {}", state.dmr_snapshot.radio_id_count, if zh { "条记录" } else { "records" }))),
                                                )
                                                .child(
                                                    div()
                                                        .id("dmr-update-rid")
                                                        .px(px(10.0))
                                                        .py(px(5.0))
                                                        .rounded(px(7.0))
                                                        .cursor_pointer()
                                                        .bg(p.card)
                                                        .border_1()
                                                        .border_color(p.border_soft)
                                                        .text_xs()
                                                        .text_color(p.dmr)
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            this.dmr_update_radioid(cx);
                                                        }))
                                                        .child(if zh { "立即更新" } else { "Update" }),
                                                ),
                                        )
                                        .child(rec_switch_card(
                                            "set-rec-dmr",
                                            AppMode::Dmr,
                                            if zh { "DMR 通话录音" } else { "DMR Recording" },
                                            if zh { "自动保存收发 WAV" } else { "Auto-save RX/TX WAV" },
                                            "DMR",
                                            p.rx_dmr,
                                            p.rx_dmr_soft,
                                            cx,
                                        )),
                                )
                                .into_any_element(),
                            SettingsTab::Audio => {
                                let dev_snap = &state.nrl_snapshot.devices;
                                let pref_in = state.config.input_device.trim().to_string();
                                let pref_out = state.config.output_device.trim().to_string();
                                let cur_in_lbl = if dev_snap.input_device.trim().is_empty() {
                                    "-".to_string()
                                } else {
                                    format!("{} ({} Hz)", dev_snap.input_device, dev_snap.input_device_rate)
                                };
                                let cur_out_lbl = if dev_snap.output_device.trim().is_empty() {
                                    "-".to_string()
                                } else {
                                    format!("{} ({} Hz)", dev_snap.output_device, dev_snap.output_device_rate)
                                };
                                let switching = state.audio_switching;
                                let in_list = state.audio_input_devices.clone();
                                let out_list = state.audio_output_devices.clone();

                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(12.0))
                                    // Card 1: Current live status & Bluetooth hint
                                    .child(
                                        div()
                                            .p(px(14.0))
                                            .rounded(px(12.0))
                                            .bg(p.elevated)
                                            .border_1()
                                            .border_color(p.border_soft)
                                            .flex()
                                            .flex_col()
                                            .gap(px(10.0))
                                            .child(
                                                div()
                                                    .flex()
                                                    .flex_row()
                                                    .items_center()
                                                    .justify_between()
                                                    .gap(px(8.0))
                                                    .child(section_header(
                                                        if zh { "音频设备状态" } else { "Audio Status" },
                                                        p.ok,
                                                    ))
                                                    .child(
                                                        div()
                                                            .id("set-audio-refresh")
                                                            .px(px(10.0))
                                                            .py(px(4.0))
                                                            .rounded(px(7.0))
                                                            .cursor_pointer()
                                                            .bg(p.card)
                                                            .border_1()
                                                            .border_color(p.border_soft)
                                                            .text_size(px(11.0))
                                                            .font_weight(FontWeight::BOLD)
                                                            .text_color(p.ok)
                                                            .on_click(cx.listener(|this, _, _, cx| {
                                                                this.refresh_audio_devices(cx);
                                                            }))
                                                            .child(if switching {
                                                                if zh { "切换中…" } else { "Switching…" }
                                                            } else if zh {
                                                                "刷新设备"
                                                            } else {
                                                                "Refresh"
                                                            }),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .flex()
                                                    .flex_row()
                                                    .gap(px(10.0))
                                                    .child(
                                                        div()
                                                            .flex_1()
                                                            .min_w_0()
                                                            .p(px(9.0))
                                                            .rounded(px(8.0))
                                                            .bg(p.card)
                                                            .border_1()
                                                            .border_color(p.border_soft)
                                                            .flex()
                                                            .flex_col()
                                                            .gap(px(2.0))
                                                            .child(
                                                                div()
                                                                    .text_size(px(10.0))
                                                                    .text_color(p.text_muted)
                                                                    .child(if dev_snap.aec_enabled {
                                                                        if zh { "当前输入 · AEC 已启用" } else { "Current Input · AEC On" }
                                                                    } else if zh {
                                                                        "当前输入"
                                                                    } else {
                                                                        "Current Input"
                                                                    }),
                                                            )
                                                            .child(
                                                                div()
                                                                    .text_xs()
                                                                    .font_weight(FontWeight::BOLD)
                                                                    .text_color(p.text)
                                                                    .truncate()
                                                                    .child(cur_in_lbl),
                                                            ),
                                                    )
                                                    .child(
                                                        div()
                                                            .flex_1()
                                                            .min_w_0()
                                                            .p(px(9.0))
                                                            .rounded(px(8.0))
                                                            .bg(p.card)
                                                            .border_1()
                                                            .border_color(p.border_soft)
                                                            .flex()
                                                            .flex_col()
                                                            .gap(px(2.0))
                                                            .child(
                                                                div()
                                                                    .text_size(px(10.0))
                                                                    .text_color(p.text_muted)
                                                                    .child(if zh { "当前输出" } else { "Current Output" }),
                                                            )
                                                            .child(
                                                                div()
                                                                    .text_xs()
                                                                    .font_weight(FontWeight::BOLD)
                                                                    .text_color(p.text)
                                                                    .truncate()
                                                                    .child(cur_out_lbl),
                                                            ),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(11.0))
                                                    .line_height(px(16.0))
                                                    .text_color(p.text_muted)
                                                    .child(if zh {
                                                        "已配对并连接的蓝牙耳机/免提设备会自动出现在下方列表中（HFP 含麦克风 / A2DP 立体声输出）。如刚连接蓝牙设备，请点击「刷新设备」。"
                                                    } else {
                                                        "Paired & connected Bluetooth headsets automatically appear below (HFP for mic / A2DP for stereo output). Click Refresh after connecting."
                                                    }),
                                            ),
                                    )
                                    // Card 2: Input devices
                                    .child(
                                        div()
                                            .p(px(14.0))
                                            .rounded(px(12.0))
                                            .bg(p.elevated)
                                            .border_1()
                                            .border_color(p.border_soft)
                                            .flex()
                                            .flex_col()
                                            .gap(px(6.0))
                                            .child(section_header(
                                                if zh {
                                                    "输入设备（麦克风 / 蓝牙免提）"
                                                } else {
                                                    "Input Device (Mic / Bluetooth HFP)"
                                                },
                                                p.ok,
                                            ))
                                            .child({
                                                let sel = pref_in.is_empty();
                                                div()
                                                    .id("set-audio-in-default")
                                                    .px(px(10.0))
                                                    .py(px(8.0))
                                                    .rounded(px(8.0))
                                                    .cursor_pointer()
                                                    .bg(if sel { p.ok_soft } else { p.card })
                                                    .border_1()
                                                    .border_color(if sel { p.ok } else { p.border_soft })
                                                    .flex()
                                                    .flex_row()
                                                    .items_center()
                                                    .justify_between()
                                                    .gap(px(8.0))
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        let out = this.config.output_device.clone();
                                                        this.select_audio_devices(String::new(), out, cx);
                                                    }))
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .flex_row()
                                                            .items_center()
                                                            .gap(px(8.0))
                                                            .child(
                                                                div()
                                                                    .w(px(8.0))
                                                                    .h(px(8.0))
                                                                    .rounded_full()
                                                                    .bg(if sel { p.ok } else { p.offline }),
                                                            )
                                                            .child(
                                                                div()
                                                                    .text_xs()
                                                                    .font_weight(if sel { FontWeight::BOLD } else { FontWeight::NORMAL })
                                                                    .text_color(if sel { p.ok } else { p.text })
                                                                    .child(if zh {
                                                                        "系统默认输入设备（自动启用系统回声消除 AEC）"
                                                                    } else {
                                                                        "System Default Input (Auto AEC)"
                                                                    }),
                                                            ),
                                                    )
                                                    .when(sel, |el| {
                                                        el.child(
                                                            div()
                                                                .text_size(px(10.5))
                                                                .font_weight(FontWeight::BOLD)
                                                                .text_color(p.ok)
                                                                .child(if zh { "已选" } else { "Active" }),
                                                        )
                                                    })
                                            })
                                            .children(in_list.into_iter().enumerate().map(|(i, dev)| {
                                                let sel = !pref_in.is_empty()
                                                    && pref_in.eq_ignore_ascii_case(&dev.name);
                                                let dev_name = dev.name.clone();
                                                let bt_label = if dev.is_bluetooth {
                                                    if dev.bt_profile.is_empty() {
                                                        if zh { "蓝牙".to_string() } else { "BT".to_string() }
                                                    } else if zh {
                                                        format!("蓝牙 · {}", dev.bt_profile)
                                                    } else {
                                                        format!("BT · {}", dev.bt_profile)
                                                    }
                                                } else {
                                                    String::new()
                                                };
                                                div()
                                                    .id(short_id("set-audio-in", i))
                                                    .px(px(10.0))
                                                    .py(px(8.0))
                                                    .rounded(px(8.0))
                                                    .cursor_pointer()
                                                    .bg(if sel { p.ok_soft } else { p.card })
                                                    .border_1()
                                                    .border_color(if sel { p.ok } else { p.border_soft })
                                                    .flex()
                                                    .flex_row()
                                                    .items_center()
                                                    .justify_between()
                                                    .gap(px(8.0))
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        let out = this.config.output_device.clone();
                                                        this.select_audio_devices(dev_name.clone(), out, cx);
                                                    }))
                                                    .child(
                                                        div()
                                                            .flex_1()
                                                            .min_w_0()
                                                            .flex()
                                                            .flex_row()
                                                            .items_center()
                                                            .gap(px(7.0))
                                                            .child(
                                                                div()
                                                                    .w(px(8.0))
                                                                    .h(px(8.0))
                                                                    .rounded_full()
                                                                    .flex_shrink_0()
                                                                    .bg(if sel { p.ok } else { p.offline }),
                                                            )
                                                            .child(
                                                                div()
                                                                    .text_xs()
                                                                    .font_weight(if sel { FontWeight::BOLD } else { FontWeight::NORMAL })
                                                                    .text_color(if sel { p.ok } else { p.text })
                                                                    .truncate()
                                                                    .child(dev.name),
                                                            )
                                                            .when(dev.is_default, |el| {
                                                                el.child(
                                                                    div()
                                                                        .px(px(5.0))
                                                                        .py(px(1.0))
                                                                        .rounded(px(4.0))
                                                                        .bg(p.elevated)
                                                                        .text_size(px(9.5))
                                                                        .text_color(p.text_muted)
                                                                        .flex_shrink_0()
                                                                        .child(if zh { "默认" } else { "Default" }),
                                                                )
                                                            })
                                                            .when(dev.is_bluetooth, |el| {
                                                                el.child(
                                                                    div()
                                                                        .px(px(5.0))
                                                                        .py(px(1.0))
                                                                        .rounded(px(4.0))
                                                                        .bg(p.nrl_soft)
                                                                        .border_1()
                                                                        .border_color(p.nrl)
                                                                        .text_size(px(9.5))
                                                                        .font_weight(FontWeight::BOLD)
                                                                        .text_color(p.nrl)
                                                                        .flex_shrink_0()
                                                                        .child(bt_label),
                                                                )
                                                            }),
                                                    )
                                                    .when(sel, |el| {
                                                        el.child(
                                                            div()
                                                                .text_size(px(10.5))
                                                                .font_weight(FontWeight::BOLD)
                                                                .text_color(p.ok)
                                                                .flex_shrink_0()
                                                                .child(if zh { "已选" } else { "Active" }),
                                                        )
                                                    })
                                            })),
                                    )
                                    // Card 3: Output devices
                                    .child(
                                        div()
                                            .p(px(14.0))
                                            .rounded(px(12.0))
                                            .bg(p.elevated)
                                            .border_1()
                                            .border_color(p.border_soft)
                                            .flex()
                                            .flex_col()
                                            .gap(px(6.0))
                                            .child(section_header(
                                                if zh {
                                                    "输出设备（扬声器 / 蓝牙耳机）"
                                                } else {
                                                    "Output Device (Speaker / Bluetooth)"
                                                },
                                                p.ok,
                                            ))
                                            .child({
                                                let sel = pref_out.is_empty();
                                                div()
                                                    .id("set-audio-out-default")
                                                    .px(px(10.0))
                                                    .py(px(8.0))
                                                    .rounded(px(8.0))
                                                    .cursor_pointer()
                                                    .bg(if sel { p.ok_soft } else { p.card })
                                                    .border_1()
                                                    .border_color(if sel { p.ok } else { p.border_soft })
                                                    .flex()
                                                    .flex_row()
                                                    .items_center()
                                                    .justify_between()
                                                    .gap(px(8.0))
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        let inp = this.config.input_device.clone();
                                                        this.select_audio_devices(inp, String::new(), cx);
                                                    }))
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .flex_row()
                                                            .items_center()
                                                            .gap(px(8.0))
                                                            .child(
                                                                div()
                                                                    .w(px(8.0))
                                                                    .h(px(8.0))
                                                                    .rounded_full()
                                                                    .bg(if sel { p.ok } else { p.offline }),
                                                            )
                                                            .child(
                                                                div()
                                                                    .text_xs()
                                                                    .font_weight(if sel { FontWeight::BOLD } else { FontWeight::NORMAL })
                                                                    .text_color(if sel { p.ok } else { p.text })
                                                                    .child(if zh {
                                                                        "系统默认输出设备"
                                                                    } else {
                                                                        "System Default Output"
                                                                    }),
                                                            ),
                                                    )
                                                    .when(sel, |el| {
                                                        el.child(
                                                            div()
                                                                .text_size(px(10.5))
                                                                .font_weight(FontWeight::BOLD)
                                                                .text_color(p.ok)
                                                                .child(if zh { "已选" } else { "Active" }),
                                                        )
                                                    })
                                            })
                                            .children(out_list.into_iter().enumerate().map(|(i, dev)| {
                                                let sel = !pref_out.is_empty()
                                                    && pref_out.eq_ignore_ascii_case(&dev.name);
                                                let dev_name = dev.name.clone();
                                                let bt_label = if dev.is_bluetooth {
                                                    if dev.bt_profile.is_empty() {
                                                        if zh { "蓝牙".to_string() } else { "BT".to_string() }
                                                    } else if zh {
                                                        format!("蓝牙 · {}", dev.bt_profile)
                                                    } else {
                                                        format!("BT · {}", dev.bt_profile)
                                                    }
                                                } else {
                                                    String::new()
                                                };
                                                div()
                                                    .id(short_id("set-audio-out", i))
                                                    .px(px(10.0))
                                                    .py(px(8.0))
                                                    .rounded(px(8.0))
                                                    .cursor_pointer()
                                                    .bg(if sel { p.ok_soft } else { p.card })
                                                    .border_1()
                                                    .border_color(if sel { p.ok } else { p.border_soft })
                                                    .flex()
                                                    .flex_row()
                                                    .items_center()
                                                    .justify_between()
                                                    .gap(px(8.0))
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        let inp = this.config.input_device.clone();
                                                        this.select_audio_devices(inp, dev_name.clone(), cx);
                                                    }))
                                                    .child(
                                                        div()
                                                            .flex_1()
                                                            .min_w_0()
                                                            .flex()
                                                            .flex_row()
                                                            .items_center()
                                                            .gap(px(7.0))
                                                            .child(
                                                                div()
                                                                    .w(px(8.0))
                                                                    .h(px(8.0))
                                                                    .rounded_full()
                                                                    .flex_shrink_0()
                                                                    .bg(if sel { p.ok } else { p.offline }),
                                                            )
                                                            .child(
                                                                div()
                                                                    .text_xs()
                                                                    .font_weight(if sel { FontWeight::BOLD } else { FontWeight::NORMAL })
                                                                    .text_color(if sel { p.ok } else { p.text })
                                                                    .truncate()
                                                                    .child(dev.name),
                                                            )
                                                            .when(dev.is_default, |el| {
                                                                el.child(
                                                                    div()
                                                                        .px(px(5.0))
                                                                        .py(px(1.0))
                                                                        .rounded(px(4.0))
                                                                        .bg(p.elevated)
                                                                        .text_size(px(9.5))
                                                                        .text_color(p.text_muted)
                                                                        .flex_shrink_0()
                                                                        .child(if zh { "默认" } else { "Default" }),
                                                                )
                                                            })
                                                            .when(dev.is_bluetooth, |el| {
                                                                el.child(
                                                                    div()
                                                                        .px(px(5.0))
                                                                        .py(px(1.0))
                                                                        .rounded(px(4.0))
                                                                        .bg(p.nrl_soft)
                                                                        .border_1()
                                                                        .border_color(p.nrl)
                                                                        .text_size(px(9.5))
                                                                        .font_weight(FontWeight::BOLD)
                                                                        .text_color(p.nrl)
                                                                        .flex_shrink_0()
                                                                        .child(bt_label),
                                                                )
                                                            }),
                                                    )
                                                    .when(sel, |el| {
                                                        el.child(
                                                            div()
                                                                .text_size(px(10.5))
                                                                .font_weight(FontWeight::BOLD)
                                                                .text_color(p.ok)
                                                                .flex_shrink_0()
                                                                .child(if zh { "已选" } else { "Active" }),
                                                        )
                                                    })
                                            })),
                                    )
                                    .into_any_element()
                            }
                            SettingsTab::Recordings => div()
                                .flex()
                                .flex_col()
                                .gap(px(12.0))
                                .child(
                                    div()
                                        .p(px(14.0))
                                        .rounded(px(12.0))
                                        .bg(p.elevated)
                                        .border_1()
                                        .border_color(p.border_soft)
                                        .flex()
                                        .flex_col()
                                        .gap(px(10.0))
                                        .child(section_header(
                                            if zh { "分模式通话录音开关" } else { "Per-Mode Recording Switches" },
                                            p.wall,
                                        ))
                                        .child(
                                            div()
                                                .flex()
                                                .flex_row()
                                                .gap(px(10.0))
                                                .child(rec_switch_card("sr-nrl", AppMode::Nrl, "NRL", if zh { "接收/发射" } else { "RX/TX" }, "NRL", p.rx_nrl, p.rx_nrl_soft, cx))
                                                .child(rec_switch_card("sr-wall", AppMode::Monitor, if zh { "WALL 大屏" } else { "WALL Monitor" }, if zh { "监听音频" } else { "Monitor RX" }, "WALL", p.rx_wall, p.rx_wall_soft, cx)),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .flex_row()
                                                .gap(px(10.0))
                                                .child(rec_switch_card("sr-fmo", AppMode::Fmo, "FMO", if zh { "接收/发射" } else { "RX/TX" }, "FMO", p.rx_fmo, p.rx_fmo_soft, cx))
                                                .child(rec_switch_card("sr-dmr", AppMode::Dmr, "DMR", if zh { "接收/发射" } else { "RX/TX" }, "DMR", p.rx_dmr, p.rx_dmr_soft, cx)),
                                        ),
                                )
                                .child(
                                    div()
                                        .p(px(14.0))
                                        .rounded(px(12.0))
                                        .bg(p.elevated)
                                        .border_1()
                                        .border_color(p.border_soft)
                                        .flex()
                                        .flex_col()
                                        .gap(px(10.0))
                                        .child(section_header(
                                            if zh { "录音文件管理" } else { "Storage Management" },
                                            p.wall,
                                        ))
                                        .child(
                                            div()
                                                .px(px(10.0))
                                                .py(px(8.0))
                                                .rounded(px(8.0))
                                                .bg(p.card)
                                                .border_1()
                                                .border_color(p.border_soft)
                                                .flex()
                                                .flex_col()
                                                .gap(px(3.0))
                                                .child(div().text_size(px(10.0)).text_color(p.text_muted).child(if zh { "保存目录" } else { "Save Directory" }))
                                                .child(div().text_xs().text_color(p.text).child(rec_dir_str))
                                                .child(
                                                    div()
                                                        .text_size(px(10.5))
                                                        .text_color(p.text_dim)
                                                        .child(format!(
                                                            "{}: {total_rec_count} {} · {:.2} MB",
                                                            if zh { "总计" } else { "Total" },
                                                            if zh { "条录音" } else { "clips" },
                                                            total_rec_mb
                                                        )),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .flex_row()
                                                .gap(px(8.0))
                                                .child(
                                                    div()
                                                        .id("sr-open-dir")
                                                        .px(px(12.0))
                                                        .py(px(7.0))
                                                        .rounded(px(8.0))
                                                        .cursor_pointer()
                                                        .bg(p.card)
                                                        .border_1()
                                                        .border_color(p.border_soft)
                                                        .text_xs()
                                                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                                        .text_color(p.text)
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            this.open_recordings_folder(cx);
                                                        }))
                                                        .child(if zh { "打开录音目录" } else { "Open Folder" }),
                                                )
                                                .child(
                                                    div()
                                                        .id("sr-del-all")
                                                        .px(px(12.0))
                                                        .py(px(7.0))
                                                        .rounded(px(8.0))
                                                        .border_1()
                                                        .bg(if total_rec_count > 0 { p.tx_soft } else { p.card })
                                                        .border_color(if total_rec_count > 0 { p.tx } else { p.border_soft })
                                                        .text_xs()
                                                        .font_weight(gpui_kit::FontWeight::BOLD)
                                                        .text_color(if total_rec_count > 0 { p.tx } else { p.text_muted })
                                                        .when(total_rec_count > 0, |el| el.cursor_pointer())
                                                        .on_click(cx.listener(move |this, _, _, cx| {
                                                            if total_rec_count > 0 {
                                                                this.delete_all_recordings(None, cx);
                                                            }
                                                        }))
                                                        .child(if zh { "清空全部录音" } else { "Delete All Recordings" }),
                                                ),
                                        ),
                                )
                                .into_any_element(),
                        }),
                )
                // Pinned bottom footer
                .child(
                    div()
                        .pt(px(10.0))
                        .border_t_1()
                        .border_color(p.border_soft)
                        .flex()
                        .flex_row()
                        .justify_between()
                        .items_center()
                        .child(
                            div()
                                .id("settings-cancel-btn")
                                .px(px(14.0))
                                .py(px(7.0))
                                .rounded(px(8.0))
                                .cursor_pointer()
                                .bg(p.elevated)
                                .border_1()
                                .border_color(p.border_soft)
                                .text_xs()
                                .text_color(p.text_dim)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.show_settings_modal = false;
                                    cx.notify();
                                }))
                                .child(if zh { "关闭" } else { "Close" }),
                        )
                        .child(match tab {
                            SettingsTab::Nrl => div()
                                .id("nrl-save-btn")
                                .px(px(16.0))
                                .py(px(7.0))
                                .rounded(px(8.0))
                                .cursor_pointer()
                                .bg(p.nrl)
                                .text_xs()
                                .font_weight(gpui_kit::FontWeight::BOLD)
                                .text_color(gpui_kit::rgb(if p.is_light { 0xffffff } else { 0x061019 }))
                                .on_click(cx.listener({
                                    let cs = inputs.callsign.clone();
                                    let pk = inputs.ptt_key.clone();
                                    move |this, _, _, cx| {
                                        let mut next = this.config.clone();
                                        next.callsign = cs.read(cx).value().to_string();
                                        next.ptt_key = pk.read(cx).value().to_string();
                                        this.save_runtime_config(next, cx);
                                    }
                                }))
                                .child(if zh { "保存 NRL 设置" } else { "Save NRL Settings" })
                                .into_any_element(),
                            SettingsTab::Dmr => div()
                                .id("dmr-save-btn")
                                .px(px(16.0))
                                .py(px(7.0))
                                .rounded(px(8.0))
                                .cursor_pointer()
                                .bg(p.dmr)
                                .text_xs()
                                .font_weight(gpui_kit::FontWeight::BOLD)
                                .text_color(gpui_kit::rgb(if p.is_light { 0xffffff } else { 0x061019 }))
                                .on_click(cx.listener({
                                    let cs = inputs.dmr_callsign.clone();
                                    let id_in = inputs.dmr_id.clone();
                                    let es_in = inputs.dmr_essid.clone();
                                    let pw_in = inputs.dmr_pass.clone();
                                    let sv_in = inputs.dmr_server.clone();
                                    let pt_in = inputs.dmr_port.clone();
                                    let cc_in = inputs.dmr_cc.clone();
                                    move |this, _, _, cx| {
                                        let mut cfg = this.dmr_snapshot.config.clone();
                                        cfg.callsign = cs.read(cx).value().to_string().trim().to_uppercase();
                                        if let Ok(v) = id_in.read(cx).value().trim().parse() { cfg.dmr_id = v; }
                                        if let Ok(v) = es_in.read(cx).value().trim().parse() { cfg.essid = v; }
                                        cfg.password = pw_in.read(cx).value().to_string();
                                        cfg.server = sv_in.read(cx).value().to_string().trim().to_string();
                                        if let Ok(v) = pt_in.read(cx).value().trim().parse() { cfg.port = v; }
                                        if let Ok(v) = cc_in.read(cx).value().trim().parse() { cfg.color_code = v; }
                                        this.dmr_save_config(cfg, cx);
                                        this.show_settings_modal = false;
                                        cx.notify();
                                    }
                                }))
                                .child(if zh { "保存 DMR 配置" } else { "Save DMR Config" })
                                .into_any_element(),
                            SettingsTab::Fmo | SettingsTab::Audio | SettingsTab::Recordings => {
                                div().into_any_element()
                            }
                        }),
                ),
        )
}

fn field_row(label: &str, input: impl IntoElement) -> impl IntoElement {
    let p = palette();
    div()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(div().text_xs().text_color(p.text_dim).child(label.to_string()))
        .child(input)
}

fn s_tab(
    id: &'static str,
    label: &'static str,
    active: bool,
    accent: gpui_kit::Hsla,
    soft: gpui_kit::Hsla,
    tab: SettingsTab,
    cx: &mut Context<AppState>,
) -> impl IntoElement {
    let p = palette();
    div()
        .id(id)
        .px(px(14.0))
        .py(px(6.0))
        .rounded(px(8.0))
        .cursor_pointer()
        .text_xs()
        .font_weight(if active {
            gpui_kit::FontWeight::BOLD
        } else {
            gpui_kit::FontWeight::NORMAL
        })
        .bg(if active { soft } else { p.elevated })
        .border_1()
        .border_color(if active { accent } else { p.border_soft })
        .text_color(if active { accent } else { p.text_dim })
        .on_click(cx.listener(move |this, _, _, cx| {
            this.settings_tab = tab;
            if tab == SettingsTab::Audio {
                this.refresh_audio_devices(cx);
            }
            cx.notify();
        }))
        .child(label)
}

pub fn render_theme_modal(
    state: &AppState,
    cx: &mut Context<AppState>,
) -> impl IntoElement {
    let p = palette();
    let zh = state.zh();
    let active_mode = state.active_mode;
    let cur_preset = state.theme_for_mode(active_mode);
    let (_, _, cur_accent) = cur_preset.preview_colors();

    let mode_label = |m: AppMode| -> &'static str {
        match m {
            AppMode::Nrl => "NRL",
            AppMode::Monitor => if zh { "大屏" } else { "WALL" },
            AppMode::Fmo => "FMO",
            AppMode::Dmr => "DMR",
            AppMode::Rig => if zh { "电台" } else { "RIG" },
            AppMode::Serial => if zh { "串口" } else { "COM" },
        }
    };

    let render_group = |title: &'static str,
                        presets: &'static [ThemePreset],
                        id_prefix: &'static str,
                        cx: &mut Context<AppState>| {
        div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(
                div()
                    .text_size(px(11.0))
                    .font_weight(gpui_kit::FontWeight::BOLD)
                    .text_color(p.text_muted)
                    .child(title),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(8.0))
                    .children(presets.iter().enumerate().map(|(i, &preset)| {
                        let selected = preset == cur_preset;
                        let (cv_hex, cd_hex, ac_hex) = preset.preview_colors();
                        let accent_col: gpui_kit::Hsla = gpui_kit::rgb(ac_hex).into();
                        div()
                            .id(short_id(id_prefix, i))
                            .w(px(184.0))
                            .px(px(10.0))
                            .py(px(8.0))
                            .rounded(px(10.0))
                            .cursor_pointer()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(8.0))
                            .bg(if selected { p.elevated } else { p.canvas })
                            .border_1()
                            .border_color(if selected { accent_col } else { p.border_soft })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.set_mode_theme(active_mode, preset, cx);
                            }))
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(8.0))
                                    .min_w_0()
                                    .child(
                                        // Mini dual-tone theme swatch preview
                                        div()
                                            .w(px(28.0))
                                            .h(px(22.0))
                                            .rounded(px(6.0))
                                            .bg(gpui_kit::rgb(cv_hex))
                                            .border_1()
                                            .border_color(p.border_soft)
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .flex_shrink_0()
                                            .child(
                                                div()
                                                    .w(px(18.0))
                                                    .h(px(12.0))
                                                    .rounded(px(3.0))
                                                    .bg(gpui_kit::rgb(cd_hex))
                                                    .flex()
                                                    .items_center()
                                                    .justify_end()
                                                    .pr(px(3.0))
                                                    .child(
                                                        div()
                                                            .w(px(6.0))
                                                            .h(px(6.0))
                                                            .rounded_full()
                                                            .bg(accent_col),
                                                    ),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(if selected {
                                                gpui_kit::FontWeight::BOLD
                                            } else {
                                                gpui_kit::FontWeight::MEDIUM
                                            })
                                            .text_color(if selected { p.text } else { p.text_dim })
                                            .whitespace_nowrap()
                                            .truncate()
                                            .child(preset.label(zh)),
                                    ),
                            )
                            .when(selected, |el| {
                                el.child(
                                    div()
                                        .text_xs()
                                        .font_weight(gpui_kit::FontWeight::EXTRA_BOLD)
                                        .text_color(accent_col)
                                        .flex_shrink_0()
                                        .child("✓"),
                                )
                            })
                    })),
            )
    };

    let all_modes = [
        AppMode::Nrl,
        AppMode::Monitor,
        AppMode::Fmo,
        AppMode::Dmr,
        AppMode::Rig,
        AppMode::Serial,
    ];

    div()
        .id("theme-modal-backdrop")
        .absolute()
        .inset_0()
        .occlude()
        .bg(rgba(if p.is_light { 0x0f172a55 } else { 0x00000099 }))
        .flex()
        .items_center()
        .justify_center()
        .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
        .on_mouse_up(gpui_kit::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            div()
                .w(px(620.0))
                .p(px(20.0))
                .rounded(px(16.0))
                .bg(p.card)
                .border_1()
                .border_color(p.border)
                .flex()
                .flex_col()
                .gap(px(14.0))
                // Header
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .justify_between()
                        .items_center()
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .text_base()
                                        .font_weight(gpui_kit::FontWeight::BOLD)
                                        .text_color(p.text)
                                        .child(if zh {
                                            "外观与模式主题"
                                        } else {
                                            "Mode Theme Studio"
                                        }),
                                )
                                .child(
                                    div()
                                        .px(px(8.0))
                                        .py(px(2.0))
                                        .rounded(px(6.0))
                                        .bg(p.elevated)
                                        .border_1()
                                        .border_color(gpui_kit::rgb(cur_accent))
                                        .text_size(px(11.0))
                                        .font_weight(gpui_kit::FontWeight::BOLD)
                                        .text_color(gpui_kit::rgb(cur_accent))
                                        .child(format!(
                                            "{} · {}",
                                            mode_label(active_mode),
                                            cur_preset.label(zh)
                                        )),
                                ),
                        )
                        .child(
                            div()
                                .id("theme-modal-close")
                                .w(px(28.0))
                                .h(px(28.0))
                                .rounded(px(7.0))
                                .cursor_pointer()
                                .flex()
                                .items_center()
                                .justify_center()
                                .bg(p.elevated)
                                .text_color(p.text_dim)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.show_theme_modal = false;
                                    cx.notify();
                                }))
                                .child("×"),
                        ),
                )
                // Mode selector row (switches live window behind modal)
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .children(all_modes.into_iter().enumerate().map(|(i, m)| {
                            let is_cur = m == active_mode;
                            let (_, _, m_ac) = state.theme_for_mode(m).preview_colors();
                            let m_col: gpui_kit::Hsla = gpui_kit::rgb(m_ac).into();
                            div()
                                .id(short_id("theme-mode", i))
                                .flex_1()
                                .py(px(6.0))
                                .rounded(px(8.0))
                                .cursor_pointer()
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_center()
                                .gap(px(5.0))
                                .bg(if is_cur { p.elevated } else { p.canvas })
                                .border_1()
                                .border_color(if is_cur { m_col } else { p.border_soft })
                                .text_xs()
                                .font_weight(if is_cur {
                                    gpui_kit::FontWeight::BOLD
                                } else {
                                    gpui_kit::FontWeight::NORMAL
                                })
                                .text_color(if is_cur { p.text } else { p.text_dim })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.set_mode(m, cx);
                                }))
                                .child(
                                    div()
                                        .w(px(7.0))
                                        .h(px(7.0))
                                        .rounded_full()
                                        .bg(m_col),
                                )
                                .child(mode_label(m))
                        })),
                )
                // Swatch groups
                .child(render_group(
                    if zh { "深色系 · Dark (6)" } else { "Dark Themes (6)" },
                    ThemePreset::all_dark(),
                    "th-dark",
                    cx,
                ))
                .child(render_group(
                    if zh { "浅色系 · Light (3)" } else { "Light Themes (3)" },
                    ThemePreset::all_light(),
                    "th-light",
                    cx,
                ))
                .child(render_group(
                    if zh { "亮色系 · Bright (3)" } else { "Bright Themes (3)" },
                    ThemePreset::all_bright(),
                    "th-bright",
                    cx,
                ))
                // Footer actions
                .child(
                    div()
                        .pt(px(6.0))
                        .border_t_1()
                        .border_color(p.border_soft)
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .id("theme-apply-all")
                                        .px(px(12.0))
                                        .py(px(6.0))
                                        .rounded(px(8.0))
                                        .cursor_pointer()
                                        .bg(p.elevated)
                                        .border_1()
                                        .border_color(p.border_soft)
                                        .text_xs()
                                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                        .text_color(p.text)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.apply_theme_to_all_modes(cur_preset, cx);
                                        }))
                                        .child(if zh {
                                            "应用到全部模式"
                                        } else {
                                            "Apply to All"
                                        }),
                                )
                                .child(
                                    div()
                                        .id("theme-reset-all")
                                        .px(px(12.0))
                                        .py(px(6.0))
                                        .rounded(px(8.0))
                                        .cursor_pointer()
                                        .bg(p.elevated)
                                        .border_1()
                                        .border_color(p.border_soft)
                                        .text_xs()
                                        .text_color(p.text_dim)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.reset_mode_themes(cx);
                                        }))
                                        .child(if zh {
                                            "恢复默认配色"
                                        } else {
                                            "Reset Defaults"
                                        }),
                                ),
                        )
                        .child(
                            div()
                                .id("theme-done")
                                .px(px(16.0))
                                .py(px(6.0))
                                .rounded(px(8.0))
                                .cursor_pointer()
                                .bg(gpui_kit::rgb(cur_accent))
                                .text_xs()
                                .font_weight(gpui_kit::FontWeight::BOLD)
                                .text_color(gpui_kit::rgb(if cur_preset.is_light() {
                                    0xffffff
                                } else {
                                    0x061019
                                }))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.show_theme_modal = false;
                                    cx.notify();
                                }))
                                .child(if zh { "完成" } else { "Done" }),
                        ),
                ),
        )
}

pub fn render_about_modal(
    state: &AppState,
    cx: &mut Context<AppState>,
) -> impl IntoElement {
    let p = palette();
    let zh = state.zh();
    let version = env!("CARGO_PKG_VERSION");

    let team_rows: [(&'static str, &'static str); 7] = if zh {
        [
            ("软件", "BH4RPN"),
            ("运维", "BG6FCS、BA4TMI"),
            ("硬件", "BH4TDV"),
            ("苹果", "BG4QG"),
            ("安卓", "BA4QGT、BI4UMD、BH4RPN 等"),
            ("测试", "BA4RN"),
            ("安装", "BD4RFG"),
        ]
    } else {
        [
            ("Software", "BH4RPN"),
            ("Ops", "BG6FCS, BA4TMI"),
            ("Hardware", "BH4TDV"),
            ("Apple", "BG4QG"),
            ("Android", "BA4QGT, BI4UMD, BH4RPN, etc."),
            ("Testing", "BA4RN"),
            ("Install", "BD4RFG"),
        ]
    };

    div()
        .id("about-modal-backdrop")
        .absolute()
        .inset_0()
        .occlude()
        .bg(rgba(0x000000aa))
        .flex()
        .items_center()
        .justify_center()
        .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
        .on_mouse_up(gpui_kit::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(|this, _, _, cx| {
            this.show_about_modal = false;
            cx.notify();
        }))
        .child(
            div()
                .id("about-modal-card")
                .w(px(480.0))
                .max_h(px(620.0))
                .p(px(20.0))
                .rounded(px(16.0))
                .bg(p.card)
                .border_1()
                .border_color(p.border)
                .flex()
                .flex_col()
                .gap(px(12.0))
                .on_click(cx.listener(|_, _, _, cx| {
                    cx.stop_propagation();
                }))
                // Header
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(12.0))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(12.0))
                                .min_w_0()
                                .child(
                                    img(ImageSource::Image(app_logo_image()))
                                        .w(px(44.0))
                                        .h(px(44.0))
                                        .rounded(px(10.0))
                                        .flex_shrink_0(),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(3.0))
                                        .child(
                                            div()
                                                .flex()
                                                .flex_row()
                                                .items_center()
                                                .gap(px(8.0))
                                                .child(
                                                    div()
                                                        .text_base()
                                                        .font_weight(FontWeight::BOLD)
                                                        .text_color(p.text)
                                                        .child(if zh {
                                                            "NRL 互联"
                                                        } else {
                                                            "NRL Pulse"
                                                        }),
                                                )
                                                .child(
                                                    div()
                                                        .px(px(6.0))
                                                        .py(px(1.5))
                                                        .rounded(px(5.0))
                                                        .bg(p.nrl_soft)
                                                        .border_1()
                                                        .border_color(p.nrl)
                                                        .text_size(px(10.5))
                                                        .font_weight(FontWeight::BOLD)
                                                        .text_color(p.nrl)
                                                        .child(format!("v{version}")),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(11.0))
                                                .text_color(p.text_muted)
                                                .child(if zh {
                                                    "© 2024-2027 BH4RPN · NRL21 协议 © BH4RPN"
                                                } else {
                                                    "© 2024-2027 BH4RPN · NRL21 Protocol © BH4RPN"
                                                }),
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .id("about-close")
                                .px(px(8.0))
                                .py(px(2.0))
                                .rounded(px(6.0))
                                .cursor_pointer()
                                .bg(p.elevated)
                                .text_color(p.text_dim)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.show_about_modal = false;
                                    cx.notify();
                                }))
                                .child("×"),
                        ),
                )
                // NRL Team & Acknowledgments
                .child(
                    div()
                        .p(px(14.0))
                        .rounded(px(12.0))
                        .bg(p.elevated)
                        .border_1()
                        .border_color(p.border_soft)
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.nrl)
                                .child(if zh {
                                    "NRL Team · 特别鸣谢"
                                } else {
                                    "NRL Team · Acknowledgments"
                                }),
                        )
                        .child(div().w_full().h(px(1.0)).bg(p.border_soft))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(5.0))
                                .children(team_rows.into_iter().map(|(role, callsign)| {
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(8.0))
                                        .child(
                                            div()
                                                .w(px(68.0))
                                                .text_xs()
                                                .text_color(p.text_muted)
                                                .child(role),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(p.text)
                                                .child(callsign),
                                        )
                                })),
                        )
                        .child(div().w_full().h(px(1.0)).bg(p.border_soft).mt(px(2.0)))
                        .child(
                            div()
                                .text_size(px(11.0))
                                .line_height(px(16.0))
                                .text_color(p.text_dim)
                                .child(if zh {
                                    "感谢 BD4VKI、BA4QAO 及所有参与开发、测试与反馈的业余无线电爱好者！73!"
                                } else {
                                    "Thanks to BD4VKI, BA4QAO and all amateur radio developers, testers & contributors! 73!"
                                }),
                        ),
                )
                // Protocol & Implementation
                .child(
                    div()
                        .p(px(12.0))
                        .rounded(px(12.0))
                        .bg(p.elevated)
                        .border_1()
                        .border_color(p.border_soft)
                        .flex()
                        .flex_col()
                        .gap(px(5.0))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.text)
                                .child(if zh {
                                    "协议说明与实现"
                                } else {
                                    "Protocol & Implementation"
                                }),
                        )
                        .child(
                            div()
                                .text_size(px(11.0))
                                .line_height(px(16.0))
                                .text_color(p.text_muted)
                                .child(if zh {
                                    "本应用遵循 NRL21 通信协议，由 BH4RPN 设计并维护；网络中继基于 nrllink Go 架构，桌面端采用 Rust / GPUI 原生构建。"
                                } else {
                                    "Built on the NRL21 protocol designed & maintained by BH4RPN; relay powered by nrllink Go, native desktop built with Rust / GPUI."
                                }),
                        ),
                )
                // Software Update
                .child({
                    let auto_upd = nrl_core::updater::is_auto_update_enabled();
                    let status = &state.update_status;
                    let (status_text, status_color, progress_ratio) = if !auto_upd {
                        (
                            if zh {
                                "商店版本 · 由应用商店自动管理更新".to_string()
                            } else {
                                "Store build · updates managed by app store".to_string()
                            },
                            p.text_muted,
                            None,
                        )
                    } else {
                        match status {
                            crate::state::UpdateStatus::Idle => (
                                if zh {
                                    format!("当前版本 v{version} · 启动时自动检查更新")
                                } else {
                                    format!("Current v{version} · auto-checks on launch")
                                },
                                p.text_muted,
                                None,
                            ),
                            crate::state::UpdateStatus::Checking => (
                                if zh {
                                    "正在检查更新…".to_string()
                                } else {
                                    "Checking for updates…".to_string()
                                },
                                p.fmo,
                                None,
                            ),
                            crate::state::UpdateStatus::UpToDate => (
                                if zh {
                                    format!("当前已是最新版本 v{version}")
                                } else {
                                    format!("Up to date (v{version})")
                                },
                                p.ok,
                                None,
                            ),
                            crate::state::UpdateStatus::Available(info) => (
                                if zh {
                                    format!("发现新版本 v{}（当前 v{}）", info.latest_version, version)
                                } else {
                                    format!("New version v{} available (current v{})", info.latest_version, version)
                                },
                                p.ok,
                                None,
                            ),
                            crate::state::UpdateStatus::Downloading {
                                downloaded, total, ..
                            } => {
                                let dl_mb = (*downloaded as f64) / (1024.0 * 1024.0);
                                match total {
                                    Some(t) if *t > 0 => {
                                        let ratio = (*downloaded as f32 / *t as f32).clamp(0.0, 1.0);
                                        let tot_mb = (*t as f64) / (1024.0 * 1024.0);
                                        let pct = (ratio * 100.0).round() as u32;
                                        (
                                            if zh {
                                                format!("正在下载 {pct}% ({dl_mb:.1} / {tot_mb:.1} MB)")
                                            } else {
                                                format!("Downloading {pct}% ({dl_mb:.1} / {tot_mb:.1} MB)")
                                            },
                                            p.fmo,
                                            Some(ratio),
                                        )
                                    }
                                    _ => (
                                        if zh {
                                            format!("正在下载 ({dl_mb:.1} MB)…")
                                        } else {
                                            format!("Downloading ({dl_mb:.1} MB)…")
                                        },
                                        p.fmo,
                                        None,
                                    ),
                                }
                            }
                            crate::state::UpdateStatus::Applying => (
                                if zh {
                                    "校验 SHA-256 并安装更新中…".to_string()
                                } else {
                                    "Verifying SHA-256 and applying update…".to_string()
                                },
                                p.warn,
                                Some(1.0),
                            ),
                            crate::state::UpdateStatus::ReadyToOpen(_) => (
                                if zh {
                                    "更新包已下载并打开，请按提示完成安装".to_string()
                                } else {
                                    "Update package opened — follow prompts to finish".to_string()
                                },
                                p.ok,
                                Some(1.0),
                            ),
                            crate::state::UpdateStatus::Error(err) => (
                                if zh {
                                    format!("更新异常：{err}")
                                } else {
                                    format!("Update error: {err}")
                                },
                                p.tx,
                                None,
                            ),
                        }
                    };
                    let show_check = auto_upd
                        && matches!(
                            status,
                            crate::state::UpdateStatus::Idle
                                | crate::state::UpdateStatus::UpToDate
                                | crate::state::UpdateStatus::Error(_)
                                | crate::state::UpdateStatus::ReadyToOpen(_)
                        );
                    let show_install = auto_upd
                        && matches!(status, crate::state::UpdateStatus::Available(_));

                    div()
                        .p(px(12.0))
                        .rounded(px(12.0))
                        .bg(p.elevated)
                        .border_1()
                        .border_color(if show_install { p.ok } else { p.border_soft })
                        .flex()
                        .flex_col()
                        .gap(px(7.0))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(p.text)
                                        .child(if zh { "软件更新" } else { "Software Update" }),
                                )
                                .child(
                                    div()
                                        .id("about-releases-link")
                                        .text_size(px(10.5))
                                        .text_color(p.fmo)
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.open_external_url(
                                                nrl_core::updater::RELEASES_PAGE_URL,
                                                cx,
                                            );
                                        }))
                                        .child("Releases ↗"),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(status_color)
                                .child(status_text),
                        )
                        .when_some(progress_ratio, |el, ratio| {
                            el.child(
                                div()
                                    .w_full()
                                    .h(px(6.0))
                                    .rounded_full()
                                    .bg(p.card)
                                    .overflow_hidden()
                                    .child(
                                        div()
                                            .h_full()
                                            .w(gpui_kit::relative(ratio))
                                            .rounded_full()
                                            .bg(p.fmo),
                                    ),
                            )
                        })
                        .when(show_check || show_install, |el| {
                            el.child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(8.0))
                                    .when(show_check, |r| {
                                        r.child(
                                            div()
                                                .id("about-check-update")
                                                .px(px(10.0))
                                                .py(px(4.0))
                                                .rounded(px(7.0))
                                                .cursor_pointer()
                                                .bg(p.card)
                                                .border_1()
                                                .border_color(p.border)
                                                .text_size(px(11.0))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(p.text)
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.check_for_updates(false, cx);
                                                }))
                                                .child(if zh {
                                                    "检查更新"
                                                } else {
                                                    "Check for Updates"
                                                }),
                                        )
                                    })
                                    .when(show_install, |r| {
                                        r.child(
                                            div()
                                                .id("about-install-update")
                                                .px(px(12.0))
                                                .py(px(4.0))
                                                .rounded(px(7.0))
                                                .cursor_pointer()
                                                .bg(p.ok)
                                                .text_size(px(11.0))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(rgb(if p.is_light {
                                                    0xffffff
                                                } else {
                                                    0x061019
                                                }))
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.install_available_update(cx);
                                                }))
                                                .child(if zh {
                                                    "立即下载更新"
                                                } else {
                                                    "Download & Update"
                                                }),
                                        )
                                    }),
                            )
                        })
                })
                // Footer
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .pt(px(2.0))
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(p.text_muted)
                                .child(if zh {
                                    "NRL 互联 © 2024-2027 BH4RPN"
                                } else {
                                    "NRL Pulse © 2024-2027 BH4RPN"
                                }),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .id("about-open-manual")
                                        .px(px(12.0))
                                        .py(px(6.0))
                                        .rounded(px(8.0))
                                        .cursor_pointer()
                                        .bg(p.elevated)
                                        .border_1()
                                        .border_color(p.fmo)
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(p.fmo)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.show_about_modal = false;
                                            this.open_user_manual(cx);
                                            cx.notify();
                                        }))
                                        .child(if zh { "使用手册 ↗" } else { "Manual ↗" }),
                                )
                                .child(
                                    div()
                                        .id("about-done")
                                        .px(px(16.0))
                                        .py(px(6.0))
                                        .rounded(px(8.0))
                                        .cursor_pointer()
                                        .bg(p.nrl)
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(rgb(if p.is_light { 0xffffff } else { 0x061019 }))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.show_about_modal = false;
                                            cx.notify();
                                        }))
                                        .child(if zh { "关闭" } else { "Close" }),
                                ),
                        ),
                ),
        )
}
