use crate::model::{AppState, BoothSession, CaptureMode, PanelTab, format_duration_ms};
use crate::ui::app_view::{BoothApp, FocusedControl};
use crate::ui::theme;
use gpui::{AnyElement, Context, FontWeight, div, prelude::*, px, svg};

fn with_focus_ring(inner: AnyElement, focused: bool, circular: bool) -> AnyElement {
    let mut ring = div().p(px(2.0)).border_2();
    ring = if circular {
        ring.rounded_full()
    } else {
        ring.rounded(px(8.0))
    };
    ring = if focused {
        ring.border_color(theme::color_text())
    } else {
        ring.border_color(gpui::rgba(0x00000000))
    };
    ring.child(inner).into_any_element()
}

pub fn render_bottom_bar(
    session: &BoothSession,
    _capture_count: usize,
    focused_control: Option<FocusedControl>,
    cx: &mut Context<BoothApp>,
) -> AnyElement {
    let can_switch_mode = session.can_change_mode();
    let can_trigger = session.can_trigger_shutter();
    let is_recording = matches!(session.state, AppState::Recording { .. });
    let elapsed_label = match session.state {
        AppState::Recording { elapsed_ms } => Some(format_duration_ms(elapsed_ms)),
        _ => None,
    };
    let is_busy = session.is_busy();

    let mode_order = [CaptureMode::Strip, CaptureMode::Photo, CaptureMode::Video];
    let mode_buttons = mode_order.into_iter().map(|mode| {
        let active = session.mode == mode;
        let (id, icon_path) = match mode {
            CaptureMode::Strip => ("mode-strip", "icons/mode_strip.svg"),
            CaptureMode::Photo => ("mode-photo", "icons/mode_photo.svg"),
            CaptureMode::Video => ("mode-video", "icons/mode_video.svg"),
        };

        let mut icon = svg().path(icon_path).size(px(16.0));
        let mut btn = div()
            .id(id)
            .group(id)
            .w(px(38.0))
            .h(px(30.0))
            .rounded(px(6.0))
            .flex()
            .items_center()
            .justify_center();

        if active {
            btn = btn
                .bg(theme::color_well_active())
                .text_color(theme::color_text());
            icon = icon.text_color(theme::color_text());
        } else if can_switch_mode {
            btn = btn
                .text_color(theme::color_text_secondary())
                .cursor_pointer()
                .hover(|s| {
                    s.bg(theme::color_surface_elevated())
                        .text_color(theme::color_text())
                });
            icon = icon
                .text_color(theme::color_text_secondary())
                .group_hover(id, |s| s.text_color(theme::color_text()));
        } else {
            let muted = gpui::rgba(0xA6AAB255);
            btn = btn.text_color(muted);
            icon = icon.text_color(muted);
        }

        btn = btn.child(icon);

        if can_switch_mode {
            btn = btn.on_click(cx.listener(move |this, _, window, cx| {
                this.select_mode(mode, window, cx);
            }));
        }
        let is_focused = focused_control == Some(FocusedControl::Mode(mode));
        with_focus_ring(btn.into_any_element(), is_focused, false)
    });

    let mode_selector = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(2.0))
        .p(px(2.0))
        .rounded(px(8.0))
        .bg(theme::color_well_bg())
        .border_1()
        .border_color(theme::color_chrome_seam())
        .shadow(theme::chrome_well_shadow())
        .children(mode_buttons);

    let shutter_inner = if is_recording {
        div()
            .w(px(18.0))
            .h(px(18.0))
            .rounded(px(4.0))
            .bg(theme::color_text())
            .into_any_element()
    } else if session.mode == CaptureMode::Video {
        svg()
            .path("icons/video_shutter.svg")
            .size(px(24.0))
            .text_color(theme::color_text())
            .into_any_element()
    } else {
        svg()
            .path("icons/camera_solid.svg")
            .size(px(24.0))
            .text_color(theme::color_text())
            .into_any_element()
    };

    let mut shutter = div()
        .id("shutter-button")
        .w(px(56.0))
        .h(px(56.0))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .border_2()
        .border_color(if can_trigger {
            gpui::rgba(0xFFFFFF44)
        } else {
            gpui::rgba(0xFFFFFF1A)
        })
        .shadow(theme::shutter_shadow())
        .child(shutter_inner);

    if can_trigger {
        shutter = shutter
            .bg(theme::shutter_red_bg())
            .cursor_pointer()
            .hover(|s| s.bg(theme::shutter_red_hover_bg()))
            .on_click(cx.listener(|this, _, window, cx| {
                this.trigger_shutter(window, cx);
            }));
    } else {
        shutter = shutter.bg(gpui::rgba(0xDC2B2355));
    }

    let shutter_wrapped = with_focus_ring(
        shutter.into_any_element(),
        focused_control == Some(FocusedControl::Shutter),
        true,
    );

    let mut effects_btn = div()
        .id("effects-toggle")
        .h(px(34.0))
        .px(px(16.0))
        .rounded(px(7.0))
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .border_1()
        .font_family(theme::FONT_UI)
        .text_size(px(13.0))
        .font_weight(FontWeight::MEDIUM);

    if session.panel_open {
        effects_btn = effects_btn
            .bg(theme::color_text())
            .border_color(theme::color_text())
            .text_color(theme::color_text_dark())
            .cursor_pointer();
    } else if !is_busy {
        effects_btn = effects_btn
            .bg(theme::button_metal_bg())
            .border_color(theme::color_border())
            .text_color(theme::color_text())
            .cursor_pointer()
            .hover(|s| s.bg(theme::button_metal_hover_bg()));
    } else {
        effects_btn = effects_btn
            .bg(theme::button_metal_bg())
            .border_color(theme::color_border())
            .text_color(gpui::rgba(0xF3F4F666));
    }

    effects_btn = effects_btn.child("Effects");

    if !is_busy {
        effects_btn = effects_btn.on_click(cx.listener(|this, _, window, cx| {
            this.toggle_panel(PanelTab::Effects, window, cx);
        }));
    }
    let effects_wrapped = with_focus_ring(
        effects_btn.into_any_element(),
        focused_control == Some(FocusedControl::Effects),
        false,
    );

    let center_group = if let Some(elapsed) = elapsed_label {
        div()
            .relative()
            .flex()
            .flex_row()
            .items_center()
            .justify_center()
            .child(shutter_wrapped)
            .child(
                div()
                    .absolute()
                    .left(px(76.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(px(8.0))
                    .bg(theme::color_well_bg())
                    .border_1()
                    .border_color(theme::color_border())
                    .child(
                        div()
                            .w(px(8.0))
                            .h(px(8.0))
                            .rounded_full()
                            .bg(theme::color_accent()),
                    )
                    .child(
                        div()
                            .font_family(theme::FONT_MONO)
                            .text_size(px(13.0))
                            .text_color(theme::color_text())
                            .child(elapsed),
                    ),
            )
    } else {
        div()
            .flex()
            .flex_row()
            .items_center()
            .justify_center()
            .child(shutter_wrapped)
    };

    div()
        .w_full()
        .h(px(76.0))
        .flex_shrink_0()
        .px(px(20.0))
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .bg(theme::chrome_bar_bg())
        .border_t_1()
        .border_color(theme::color_chrome_highlight())
        .child(
            div()
                .flex_1()
                .flex()
                .flex_row()
                .items_center()
                .justify_start()
                .child(mode_selector),
        )
        .child(
            div()
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .child(center_group),
        )
        .child(
            div()
                .flex_1()
                .flex()
                .flex_row()
                .items_center()
                .justify_end()
                .child(effects_wrapped),
        )
        .into_any_element()
}
