use crate::model::{CaptureEntry, CaptureMode, format_duration_ms};
use crate::ui::app_view::BoothApp;
use crate::ui::theme;
use gpui::{
    AnyElement, Context, FontWeight, ImageSource, ObjectFit, RenderImage, div, img, prelude::*, px,
    svg,
};
use std::sync::Arc;

pub fn render_review_viewfinder(
    entry: &CaptureEntry,
    image: Option<&Arc<RenderImage>>,
    export_notice: Option<&str>,
) -> AnyElement {
    let media = if let Some(render_img) = image {
        img(ImageSource::Render(render_img.clone()))
            .size_full()
            .object_fit(ObjectFit::Contain)
            .into_any_element()
    } else {
        div()
            .font_family(theme::FONT_UI)
            .text_size(px(14.0))
            .text_color(theme::color_text_secondary())
            .child(match entry.metadata.mode {
                CaptureMode::Video => "Loading video…",
                _ => "Loading image…",
            })
            .into_any_element()
    };

    let mut stage = div()
        .relative()
        .flex_1()
        .w_full()
        .overflow_hidden()
        .bg(theme::color_bg())
        .flex()
        .items_center()
        .justify_center()
        .child(media);

    if let Some(notice) = export_notice {
        stage = stage.child(
            div()
                .absolute()
                .top(px(16.0))
                .px(px(14.0))
                .py(px(8.0))
                .rounded(px(8.0))
                .bg(theme::color_plaque())
                .border_1()
                .border_color(theme::color_border())
                .font_family(theme::FONT_UI)
                .text_size(px(13.0))
                .text_color(theme::color_text())
                .child(notice.to_string()),
        );
    }

    stage.into_any_element()
}

pub fn render_review_bottom_bar(
    entry: &CaptureEntry,
    confirm_delete: bool,
    video_state: Option<(bool, u64, u64)>,
    cx: &mut Context<BoothApp>,
) -> AnyElement {
    let back_btn = div()
        .id("review-back")
        .h(px(34.0))
        .px(px(14.0))
        .rounded(px(7.0))
        .bg(theme::button_metal_bg())
        .border_1()
        .border_color(theme::color_border())
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .font_family(theme::FONT_UI)
        .text_size(px(13.0))
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme::color_text())
        .cursor_pointer()
        .hover(|s| s.bg(theme::button_metal_hover_bg()))
        .on_click(cx.listener(|this, _, window, cx| {
            this.exit_review(window, cx);
        }))
        .child(
            svg()
                .path("icons/camera.svg")
                .size(px(14.0))
                .text_color(theme::color_text()),
        )
        .child("Camera");

    let center = if let Some((is_playing, pos_ms, dur_ms)) = video_state {
        let ratio = if dur_ms > 0 {
            (pos_ms as f32 / dur_ms as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let fill_w = (ratio * 180.0).round();
        let icon = if is_playing {
            "icons/pause.svg"
        } else {
            "icons/play.svg"
        };

        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(12.0))
            .child(
                div()
                    .id("review-play-toggle")
                    .w(px(36.0))
                    .h(px(36.0))
                    .rounded_full()
                    .bg(theme::color_text())
                    .text_color(theme::color_text_dark())
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.toggle_video_playback(window, cx);
                    }))
                    .child(
                        svg()
                            .path(icon)
                            .size(px(16.0))
                            .text_color(theme::color_text_dark()),
                    ),
            )
            .child(
                div()
                    .w(px(180.0))
                    .h(px(4.0))
                    .rounded_full()
                    .bg(theme::color_well_bg())
                    .child(
                        div()
                            .w(px(fill_w))
                            .h_full()
                            .rounded_full()
                            .bg(theme::color_text()),
                    ),
            )
            .child(
                div()
                    .font_family(theme::FONT_MONO)
                    .text_size(px(13.0))
                    .text_color(theme::color_text_secondary())
                    .child(format!(
                        "{} / {}",
                        format_duration_ms(pos_ms),
                        format_duration_ms(dur_ms)
                    )),
            )
            .into_any_element()
    } else {
        let local_time = entry
            .metadata
            .created_at
            .with_timezone(&chrono::Local)
            .format("%Y-%m-%d %H:%M")
            .to_string();
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(12.0))
            .child(
                div()
                    .font_family(theme::FONT_UI)
                    .text_size(px(13.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme::color_text())
                    .child(entry.metadata.mode.label()),
            )
            .child(
                div()
                    .font_family(theme::FONT_UI)
                    .text_size(px(13.0))
                    .text_color(theme::color_text_secondary())
                    .child(entry.metadata.effect.label()),
            )
            .child(
                div()
                    .font_family(theme::FONT_UI)
                    .text_size(px(13.0))
                    .text_color(theme::color_text_secondary())
                    .child(local_time),
            )
            .into_any_element()
    };

    let right_actions = if confirm_delete {
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .child(
                div()
                    .font_family(theme::FONT_UI)
                    .text_size(px(13.0))
                    .text_color(theme::color_text_secondary())
                    .child("Delete capture?"),
            )
            .child(
                div()
                    .id("review-delete-cancel")
                    .h(px(34.0))
                    .px(px(14.0))
                    .rounded(px(7.0))
                    .bg(theme::button_metal_bg())
                    .border_1()
                    .border_color(theme::color_border())
                    .flex()
                    .items_center()
                    .justify_center()
                    .font_family(theme::FONT_UI)
                    .text_size(px(13.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme::color_text())
                    .cursor_pointer()
                    .hover(|s| s.bg(theme::button_metal_hover_bg()))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.cancel_delete_capture(window, cx);
                    }))
                    .child("Cancel"),
            )
            .child(
                div()
                    .id("review-delete-confirm")
                    .h(px(34.0))
                    .px(px(14.0))
                    .rounded(px(7.0))
                    .bg(theme::shutter_red_bg())
                    .flex()
                    .items_center()
                    .justify_center()
                    .font_family(theme::FONT_UI)
                    .text_size(px(13.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme::color_text())
                    .cursor_pointer()
                    .hover(|s| s.bg(theme::shutter_red_hover_bg()))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.confirm_delete_capture(window, cx);
                    }))
                    .child("Delete"),
            )
            .into_any_element()
    } else {
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .child(
                div()
                    .id("review-save-as")
                    .h(px(34.0))
                    .px(px(14.0))
                    .rounded(px(7.0))
                    .bg(theme::color_text())
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_center()
                    .gap(px(6.0))
                    .font_family(theme::FONT_UI)
                    .text_size(px(13.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme::color_text_dark())
                    .cursor_pointer()
                    .hover(|s| s.bg(gpui::rgb(0xFFFFFF)))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.save_review_as(window, cx);
                    }))
                    .child(
                        svg()
                            .path("icons/save.svg")
                            .size(px(14.0))
                            .text_color(theme::color_text_dark()),
                    )
                    .child("Save as…"),
            )
            .child(
                div()
                    .id("review-delete")
                    .h(px(34.0))
                    .px(px(14.0))
                    .rounded(px(7.0))
                    .bg(theme::button_metal_bg())
                    .border_1()
                    .border_color(theme::color_border())
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_center()
                    .gap(px(6.0))
                    .font_family(theme::FONT_UI)
                    .text_size(px(13.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme::color_text())
                    .cursor_pointer()
                    .hover(|s| s.bg(theme::button_metal_hover_bg()))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.request_delete_capture(window, cx);
                    }))
                    .child(
                        svg()
                            .path("icons/trash.svg")
                            .size(px(14.0))
                            .text_color(theme::color_text()),
                    )
                    .child("Delete"),
            )
            .into_any_element()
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
                .child(back_btn),
        )
        .child(
            div()
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .child(center),
        )
        .child(
            div()
                .flex_1()
                .flex()
                .flex_row()
                .items_center()
                .justify_end()
                .child(right_actions),
        )
        .into_any_element()
}
