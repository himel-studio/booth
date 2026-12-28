use crate::model::{BoothSession, CaptureEntry, EffectKind};
use crate::ui::app_view::BoothApp;
use crate::ui::theme;
use gpui::{
    AnyElement, Context, FontWeight, ImageSource, ObjectFit, RenderImage, div, img, prelude::*, px,
};
use std::collections::HashMap;
use std::sync::Arc;

pub fn render_overlay_panel(
    session: &BoothSession,
    effect_previews: &HashMap<EffectKind, Arc<RenderImage>>,
    _captures: &[CaptureEntry],
    _thumbnails: &HashMap<String, Arc<RenderImage>>,
    cx: &mut Context<BoothApp>,
) -> AnyElement {
    render_effects_grid_stage(session.effect, effect_previews, cx)
}

pub fn render_effects_grid_stage(
    active_effect: EffectKind,
    effect_previews: &HashMap<EffectKind, Arc<RenderImage>>,
    cx: &mut Context<BoothApp>,
) -> AnyElement {
    let rows = EffectKind::GRID_3X3.chunks(3).map(|row_effects| {
        div()
            .flex_1()
            .w_full()
            .flex()
            .flex_row()
            .gap(px(8.0))
            .children(row_effects.iter().map(|&effect| {
                let selected = effect == active_effect;
                let mut cell = div()
                    .id(effect.id())
                    .relative()
                    .flex_1()
                    .h_full()
                    .overflow_hidden()
                    .rounded(px(6.0))
                    .bg(theme::color_tray_bg())
                    .border_2()
                    .border_color(if selected {
                        theme::color_selection()
                    } else {
                        theme::color_border()
                    })
                    .cursor_pointer()
                    .hover(move |s| {
                        s.border_color(if selected {
                            theme::color_selection()
                        } else {
                            theme::color_text()
                        })
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.select_effect(effect, window, cx);
                    }));

                if let Some(image) = effect_previews.get(&effect) {
                    cell = cell.child(
                        img(ImageSource::Render(image.clone()))
                            .size_full()
                            .object_fit(ObjectFit::Cover),
                    );
                }

                cell.child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .bottom_0()
                        .py(px(6.0))
                        .px(px(8.0))
                        .bg(theme::color_label_scrim())
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .font_family(theme::FONT_UI)
                                .text_size(px(13.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme::color_text())
                                .child(effect.label()),
                        ),
                )
            }))
    });

    div()
        .id("booth-effects-grid")
        .absolute()
        .inset_0()
        .bg(theme::color_bg())
        .p(px(12.0))
        .flex()
        .flex_col()
        .gap(px(8.0))
        .children(rows)
        .into_any_element()
}
