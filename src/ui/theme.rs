use gpui::{
    Background, BoxShadow, Hsla, Rgba, linear_color_stop, linear_gradient, point, px, rgb, rgba,
};

pub const BG_DARK: u32 = 0x090A0B;
pub const SURFACE: u32 = 0x25262A;
pub const SURFACE_ELEVATED: u32 = 0x34363C;
pub const SURFACE_HOVER: u32 = 0x41444B;
pub const BORDER_SUBTLE: u32 = 0x393B41;
pub const TEXT_PRIMARY: u32 = 0xF3F4F6;
pub const TEXT_SECONDARY: u32 = 0xA6AAB2;
pub const TEXT_DARK: u32 = 0x111214;
pub const ACCENT_RED: u32 = 0xDC2B23;
pub const ACCENT_RED_HOVER: u32 = 0xEC3B33;

pub const TITLEBAR_BG: u32 = 0x2A2B2F;
pub const TITLEBAR_BORDER: u32 = 0x141517;
pub const TITLEBAR_TEXT: u32 = 0xECEEF2;
pub const TITLEBAR_BTN_HOVER: u32 = 0x3B3D43;
pub const TITLEBAR_CLOSE_HOVER: u32 = 0xC42B1C;

pub const TRAY_BG: u32 = 0x121315;
pub const TRAY_BORDER: u32 = 0x24262B;
pub const WELL_BG: u32 = 0x17181B;
pub const WELL_ACTIVE: u32 = 0x45484F;
pub const CHROME_TOP: u32 = 0x2F3035;
pub const CHROME_BOTTOM: u32 = 0x212226;
pub const CHROME_HIGHLIGHT: u32 = 0x3E4047;
pub const CHROME_SEAM: u32 = 0x131416;
pub const SHUTTER_TOP: u32 = 0xE83A30;
pub const SHUTTER_BOTTOM: u32 = 0xC11D17;
pub const SHUTTER_HOVER_TOP: u32 = 0xF2473D;
pub const SHUTTER_HOVER_BOTTOM: u32 = 0xCE241D;
pub const SELECTION_ACCENT: u32 = 0x3B82F6;

pub const FONT_UI: &str = "Segoe UI";
pub const FONT_MONO: &str = "Consolas";

pub fn color_bg() -> Rgba {
    rgb(BG_DARK)
}

pub fn color_surface() -> Rgba {
    rgb(SURFACE)
}

pub fn color_surface_elevated() -> Rgba {
    rgb(SURFACE_ELEVATED)
}

pub fn color_surface_hover() -> Rgba {
    rgb(SURFACE_HOVER)
}

pub fn color_border() -> Rgba {
    rgb(BORDER_SUBTLE)
}

pub fn color_text() -> Rgba {
    rgb(TEXT_PRIMARY)
}

pub fn color_text_secondary() -> Rgba {
    rgb(TEXT_SECONDARY)
}

pub fn color_text_dark() -> Rgba {
    rgb(TEXT_DARK)
}

pub fn color_accent() -> Rgba {
    rgb(ACCENT_RED)
}

pub fn color_accent_hover() -> Rgba {
    rgb(ACCENT_RED_HOVER)
}

pub fn color_plaque() -> Rgba {
    rgba(0x090A0BCC)
}

pub fn color_scrim() -> Rgba {
    rgba(0x090A0B99)
}

pub fn color_titlebar_bg() -> Rgba {
    rgb(TITLEBAR_BG)
}

pub fn color_titlebar_border() -> Rgba {
    rgb(TITLEBAR_BORDER)
}

pub fn color_titlebar_text() -> Rgba {
    rgb(TITLEBAR_TEXT)
}

pub fn color_titlebar_btn_hover() -> Rgba {
    rgb(TITLEBAR_BTN_HOVER)
}

pub fn color_titlebar_close_hover() -> Rgba {
    rgb(TITLEBAR_CLOSE_HOVER)
}

pub fn color_tray_bg() -> Rgba {
    rgb(TRAY_BG)
}

pub fn color_tray_border() -> Rgba {
    rgb(TRAY_BORDER)
}

pub fn color_well_bg() -> Rgba {
    rgb(WELL_BG)
}

pub fn color_well_active() -> Rgba {
    rgb(WELL_ACTIVE)
}

pub fn color_chrome_seam() -> Rgba {
    rgb(CHROME_SEAM)
}

pub fn color_chrome_highlight() -> Rgba {
    rgb(CHROME_HIGHLIGHT)
}

pub fn color_selection() -> Rgba {
    rgb(SELECTION_ACCENT)
}

pub fn color_label_scrim() -> Rgba {
    rgba(0x090A0BB8)
}

pub fn color_countdown_scrim() -> Rgba {
    rgba(0x090A0B99)
}

pub fn focus_ring_color() -> Hsla {
    rgb(TEXT_PRIMARY).into()
}

pub fn titlebar_chrome_bg() -> Background {
    linear_gradient(
        180.0,
        linear_color_stop(rgb(0x303237), 0.0),
        linear_color_stop(rgb(0x25272B), 1.0),
    )
}

pub fn chrome_bar_bg() -> Background {
    linear_gradient(
        180.0,
        linear_color_stop(rgb(CHROME_TOP), 0.0),
        linear_color_stop(rgb(CHROME_BOTTOM), 1.0),
    )
}

pub fn shutter_red_bg() -> Background {
    linear_gradient(
        180.0,
        linear_color_stop(rgb(SHUTTER_TOP), 0.0),
        linear_color_stop(rgb(SHUTTER_BOTTOM), 1.0),
    )
}

pub fn shutter_red_hover_bg() -> Background {
    linear_gradient(
        180.0,
        linear_color_stop(rgb(SHUTTER_HOVER_TOP), 0.0),
        linear_color_stop(rgb(SHUTTER_HOVER_BOTTOM), 1.0),
    )
}

pub fn button_metal_bg() -> Background {
    linear_gradient(
        180.0,
        linear_color_stop(rgb(0x3B3D43), 0.0),
        linear_color_stop(rgb(0x2E3035), 1.0),
    )
}

pub fn button_metal_hover_bg() -> Background {
    linear_gradient(
        180.0,
        linear_color_stop(rgb(0x464950), 0.0),
        linear_color_stop(rgb(0x373A40), 1.0),
    )
}

pub fn shutter_shadow() -> Vec<BoxShadow> {
    vec![
        BoxShadow {
            color: rgba(0x0000007A).into(),
            offset: point(px(0.0), px(3.0)),
            blur_radius: px(10.0),
            spread_radius: px(0.0),
            inset: false,
        },
        BoxShadow {
            color: rgba(0xFFFFFF38).into(),
            offset: point(px(0.0), px(1.0)),
            blur_radius: px(0.0),
            spread_radius: px(0.0),
            inset: true,
        },
    ]
}

pub fn chrome_well_shadow() -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: rgba(0x00000066).into(),
        offset: point(px(0.0), px(1.0)),
        blur_radius: px(3.0),
        spread_radius: px(0.0),
        inset: true,
    }]
}

pub fn thumb_shadow() -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: rgba(0x00000066).into(),
        offset: point(px(0.0), px(2.0)),
        blur_radius: px(6.0),
        spread_radius: px(0.0),
        inset: false,
    }]
}
