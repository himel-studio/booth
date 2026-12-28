use crate::ui::theme;
use gpui::{AnyElement, FontWeight, Window, WindowControlArea, div, prelude::*, px, svg};

pub fn render_titlebar(window: &Window) -> AnyElement {
    let is_maximized = window.is_maximized();
    let max_icon = if is_maximized {
        "icons/restore.svg"
    } else {
        "icons/max.svg"
    };

    div()
        .id("booth-titlebar")
        .relative()
        .w_full()
        .h(px(38.0))
        .flex_shrink_0()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .bg(theme::titlebar_chrome_bg())
        .border_b_1()
        .border_color(theme::color_chrome_seam())
        .child(
            div()
                .window_control_area(WindowControlArea::Drag)
                .flex_1()
                .h_full(),
        )
        .child(
            div()
                .window_control_area(WindowControlArea::Drag)
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .font_family(theme::FONT_UI)
                .text_size(px(13.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme::color_titlebar_text())
                .child("Photo Booth"),
        )
        .child(
            div()
                .flex_1()
                .h_full()
                .flex()
                .flex_row()
                .items_center()
                .justify_end()
                .child(
                    div()
                        .window_control_area(WindowControlArea::Drag)
                        .flex_1()
                        .h_full(),
                )
                .child(
                    div()
                        .id("win-min")
                        .window_control_area(WindowControlArea::Min)
                        .w(px(46.0))
                        .h_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(theme::color_titlebar_btn_hover()))
                        .on_click(|_, window, _| {
                            window.minimize_window();
                        })
                        .child(
                            svg()
                                .path("icons/min.svg")
                                .size(px(12.0))
                                .text_color(theme::color_titlebar_text()),
                        ),
                )
                .child(
                    div()
                        .id("win-max")
                        .window_control_area(WindowControlArea::Max)
                        .w(px(46.0))
                        .h_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(theme::color_titlebar_btn_hover()))
                        .on_click(|_, window, _| {
                            window.zoom_window();
                        })
                        .child(
                            svg()
                                .path(max_icon)
                                .size(px(12.0))
                                .text_color(theme::color_titlebar_text()),
                        ),
                )
                .child(
                    div()
                        .id("win-close")
                        .group("win-close")
                        .window_control_area(WindowControlArea::Close)
                        .w(px(46.0))
                        .h_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(theme::color_titlebar_close_hover()))
                        .on_click(|_, window, _| {
                            window.remove_window();
                        })
                        .child(
                            svg()
                                .path("icons/close.svg")
                                .size(px(12.0))
                                .text_color(theme::color_titlebar_text())
                                .group_hover("win-close", |s| s.text_color(gpui::rgb(0xFFFFFF))),
                        ),
                ),
        )
        .into_any_element()
}
