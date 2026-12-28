use crate::ui::theme;
use gpui::{AnyElement, FontWeight, div, prelude::*, px};

const DIGIT_1: [[u8; 5]; 7] = [
    [0, 0, 1, 0, 0],
    [0, 1, 1, 0, 0],
    [0, 0, 1, 0, 0],
    [0, 0, 1, 0, 0],
    [0, 0, 1, 0, 0],
    [0, 0, 1, 0, 0],
    [0, 1, 1, 1, 0],
];

const DIGIT_2: [[u8; 5]; 7] = [
    [0, 1, 1, 1, 0],
    [1, 0, 0, 0, 1],
    [0, 0, 0, 0, 1],
    [0, 0, 1, 1, 0],
    [0, 1, 0, 0, 0],
    [1, 0, 0, 0, 0],
    [1, 1, 1, 1, 1],
];

const DIGIT_3: [[u8; 5]; 7] = [
    [0, 1, 1, 1, 0],
    [1, 0, 0, 0, 1],
    [0, 0, 0, 0, 1],
    [0, 0, 1, 1, 0],
    [0, 0, 0, 0, 1],
    [1, 0, 0, 0, 1],
    [0, 1, 1, 1, 0],
];

pub fn digit_bitmap(digit: u8) -> &'static [[u8; 5]; 7] {
    match digit {
        1 => &DIGIT_1,
        2 => &DIGIT_2,
        _ => &DIGIT_3,
    }
}

pub fn render_dot_matrix_digit(digit: u8, caption: Option<String>) -> AnyElement {
    let grid = digit_bitmap(digit);
    let mut rows = Vec::with_capacity(7);
    for row in grid {
        let mut cells = Vec::with_capacity(5);
        for &on in row {
            let dot = if on == 1 {
                div()
                    .w(px(12.0))
                    .h(px(12.0))
                    .rounded_full()
                    .bg(theme::color_text())
            } else {
                div()
                    .w(px(12.0))
                    .h(px(12.0))
                    .rounded_full()
                    .bg(gpui::rgba(0xF5F5F224))
            };
            cells.push(dot);
        }
        rows.push(div().flex().flex_row().gap(px(8.0)).children(cells));
    }

    let mut plaque = div()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(16.0))
        .px(px(24.0))
        .py(px(24.0))
        .rounded(px(16.0))
        .bg(theme::color_plaque())
        .border_1()
        .border_color(gpui::rgba(0xF5F5F226))
        .child(div().flex().flex_col().gap(px(8.0)).children(rows));

    if let Some(text) = caption {
        plaque = plaque.child(
            div()
                .font_family(theme::FONT_UI)
                .text_size(px(14.0))
                .text_color(theme::color_text())
                .child(text),
        );
    }

    plaque.into_any_element()
}

pub fn render_photo_booth_countdown(digit: u8, strip_progress: Option<(u8, u8)>) -> AnyElement {
    let clamped_digit = digit.clamp(1, 3);
    let lit_dots = 4u8.saturating_sub(clamped_digit);

    let step_dots = (0..3u8).map(|idx| {
        let lit = idx < lit_dots;
        div()
            .w(px(8.0))
            .h(px(8.0))
            .rounded_full()
            .bg(if lit {
                theme::color_text()
            } else {
                gpui::rgba(0xFFFFFF38)
            })
    });

    let mut capsule = div()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(12.0))
        .px(px(24.0))
        .py(px(16.0))
        .rounded(px(20.0))
        .bg(theme::color_countdown_scrim())
        .border_1()
        .border_color(gpui::rgba(0xFFFFFF22))
        .child(
            div()
                .font_family(theme::FONT_UI)
                .text_size(px(64.0))
                .line_height(px(64.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme::color_text())
                .child(clamped_digit.to_string()),
        )
        .child(div().flex().flex_row().items_center().gap(px(8.0)).children(step_dots));

    if let Some((pose_index, total_poses)) = strip_progress {
        let total = total_poses.max(1);
        let frames = (1..=total).map(|idx| {
            let mut frame = div().w(px(12.0)).h(px(10.0)).rounded(px(2.0));
            if idx < pose_index {
                frame = frame.bg(theme::color_text());
            } else if idx == pose_index {
                frame = frame
                    .bg(gpui::rgba(0xFFFFFF44))
                    .border_1()
                    .border_color(theme::color_text());
            } else {
                frame = frame
                    .bg(gpui::rgba(0xFFFFFF18))
                    .border_1()
                    .border_color(gpui::rgba(0xFFFFFF38));
            }
            frame
        });

        capsule = capsule.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(div().flex().flex_row().items_center().gap(px(4.0)).children(frames))
                .child(
                    div()
                        .font_family(theme::FONT_UI)
                        .text_size(px(12.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme::color_text_secondary())
                        .child(format!("{pose_index} / {total_poses}")),
                ),
        );
    }

    capsule.into_any_element()
}
