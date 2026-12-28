use crate::model::{CaptureEntry, CaptureMode, format_duration_ms};
use crate::ui::app_view::BoothApp;
use crate::ui::theme;
use gpui::{
    AnyElement, Context, ImageSource, MouseButton, ObjectFit, RenderImage, div, img, prelude::*,
    px, svg,
};
use std::collections::HashMap;
use std::sync::Arc;

pub fn render_filmstrip(
    captures: &[CaptureEntry],
    thumbnails: &HashMap<String, Arc<RenderImage>>,
    selected_capture_id: Option<&str>,
    cx: &mut Context<BoothApp>,
) -> AnyElement {
    let items = captures.iter().enumerate().map(|(idx, entry)| {
        let selected = selected_capture_id == Some(entry.metadata.id.as_str());
        let capture_id = entry.metadata.id.clone();
        let delete_id = entry.metadata.id.clone();

        let mut card = div()
            .id(("filmstrip-item", idx))
            .relative()
            .w(px(92.0))
            .h(px(62.0))
            .flex_shrink_0()
            .rounded(px(4.0))
            .overflow_hidden()
            .bg(theme::color_bg())
            .border_2()
            .border_color(if selected {
                theme::color_selection()
            } else {
                gpui::rgba(0xFFFFFF1C)
            })
            .shadow(theme::thumb_shadow())
            .cursor_pointer()
            .hover(move |s| {
                s.border_color(if selected {
                    theme::color_selection()
                } else {
                    theme::color_text_secondary()
                })
            })
            .on_click(cx.listener(move |this, _, window, cx| {
                this.open_capture_review(capture_id.clone(), window, cx);
            }));

        if let Some(image) = thumbnails.get(&entry.metadata.id) {
            card = card.child(
                img(ImageSource::Render(image.clone()))
                    .size_full()
                    .object_fit(ObjectFit::Cover),
            );
        }

        card = card.child(
            div()
                .id(("filmstrip-del", idx))
                .absolute()
                .top(px(4.0))
                .left(px(4.0))
                .w(px(18.0))
                .h(px(18.0))
                .rounded_full()
                .bg(theme::color_label_scrim())
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|s| s.bg(theme::color_accent()))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.open_capture_review(delete_id.clone(), window, cx);
                    this.request_delete_capture(window, cx);
                }))
                .child(
                    svg()
                        .path("icons/close_sm.svg")
                        .size(px(10.0))
                        .text_color(theme::color_text()),
                ),
        );

        match entry.metadata.mode {
            CaptureMode::Video => {
                card = card.child(
                    div()
                        .absolute()
                        .bottom(px(4.0))
                        .right(px(4.0))
                        .px(px(4.0))
                        .py(px(2.0))
                        .rounded(px(4.0))
                        .bg(theme::color_label_scrim())
                        .font_family(theme::FONT_MONO)
                        .text_size(px(11.0))
                        .text_color(theme::color_text())
                        .child(format_duration_ms(entry.metadata.duration_ms.unwrap_or(0))),
                );
            }
            CaptureMode::Strip => {
                card = card.child(
                    div()
                        .absolute()
                        .bottom(px(4.0))
                        .right(px(4.0))
                        .p(px(4.0))
                        .rounded(px(4.0))
                        .bg(theme::color_label_scrim())
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            svg()
                                .path("icons/mode_strip.svg")
                                .size(px(11.0))
                                .text_color(theme::color_text()),
                        ),
                );
            }
            CaptureMode::Photo => {}
        }

        card
    });

    div()
        .w_full()
        .h(px(80.0))
        .flex_shrink_0()
        .bg(theme::color_tray_bg())
        .border_t_1()
        .border_color(theme::color_chrome_seam())
        .child(
            div()
                .id("booth-filmstrip")
                .size_full()
                .overflow_x_scroll()
                .px(px(16.0))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .children(items),
        )
        .into_any_element()
}
