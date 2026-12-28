use gpui::{AssetSource, Result, SharedString};
use std::borrow::Cow;

pub struct BoothAssets;

const ICON_CAMERA: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="28" height="28" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M4 8.5A2.5 2.5 0 0 1 6.5 6h1.6l1.3-2h5.2l1.3 2h1.6A2.5 2.5 0 0 1 20 8.5v9A2.5 2.5 0 0 1 17.5 20h-11A2.5 2.5 0 0 1 4 17.5v-9Z"/><circle cx="12" cy="13" r="3.5"/></svg>"#;

const ICON_PLAY: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 24 24" fill="currentColor"><path d="M7 5.2v13.6a.8.8 0 0 0 1.22.68l10.8-6.8a.8.8 0 0 0 0-1.36l-10.8-6.8A.8.8 0 0 0 7 5.2Z"/></svg>"#;

const ICON_PAUSE: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 24 24" fill="currentColor"><rect x="6" y="5" width="4" height="14" rx="1"/><rect x="14" y="5" width="4" height="14" rx="1"/></svg>"#;

const ICON_MINIMIZE: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="12" height="12" viewBox="0 0 12 12" fill="none" stroke="currentColor" stroke-width="1.2"><line x1="2" y1="6" x2="10" y2="6"/></svg>"#;

const ICON_MAXIMIZE: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="12" height="12" viewBox="0 0 12 12" fill="none" stroke="currentColor" stroke-width="1.2"><rect x="2.2" y="2.2" width="7.6" height="7.6" rx="0.5"/></svg>"#;

const ICON_RESTORE: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="12" height="12" viewBox="0 0 12 12" fill="none" stroke="currentColor" stroke-width="1.2"><rect x="2" y="3.5" width="6.5" height="6.5" rx="0.5"/><path d="M3.8 3.5V2h6.2v6.2H8.5"/></svg>"#;

const ICON_CLOSE: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="12" height="12" viewBox="0 0 12 12" fill="none" stroke="currentColor" stroke-width="1.2"><line x1="2.5" y1="2.5" x2="9.5" y2="9.5"/><line x1="9.5" y1="2.5" x2="2.5" y2="9.5"/></svg>"#;

const ICON_CAMERA_SOLID: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="28" height="28" viewBox="0 0 24 24" fill="currentColor"><path fill-rule="evenodd" d="M4.5 6.5h3.3l1.4-2h5.6l1.4 2h3.3A2.5 2.5 0 0 1 22 9v8.5a2.5 2.5 0 0 1-2.5 2.5h-15A2.5 2.5 0 0 1 2 17.5V9a2.5 2.5 0 0 1 2.5-2.5ZM12 8.75a4.25 4.25 0 1 0 0 8.5 4.25 4.25 0 0 0 0-8.5Z"/><circle cx="12" cy="13" r="2.35"/></svg>"#;

const ICON_VIDEO_SHUTTER: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="28" height="28" viewBox="0 0 24 24" fill="currentColor"><rect x="2.25" y="6.25" width="13.5" height="11.5" rx="2.5"/><path d="M16.75 10.1l4.4-2.75a.85.85 0 0 1 1.3.72v7.86a.85.85 0 0 1-1.3.72l-4.4-2.75V10.1Z"/></svg>"#;

const ICON_MODE_STRIP: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="18" height="18" viewBox="0 0 18 18" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><rect x="2.25" y="2.25" width="5.5" height="5.5" rx="1.2"/><rect x="10.25" y="2.25" width="5.5" height="5.5" rx="1.2"/><rect x="2.25" y="10.25" width="5.5" height="5.5" rx="1.2"/><rect x="10.25" y="10.25" width="5.5" height="5.5" rx="1.2"/></svg>"#;

const ICON_MODE_PHOTO: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="18" height="18" viewBox="0 0 18 18" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="2.25" width="12" height="13.5" rx="1.8"/><circle cx="9" cy="7.1" r="2"/><path d="M5.5 13.4c.72-1.6 1.98-2.35 3.5-2.35s2.78.75 3.5 2.35"/></svg>"#;

const ICON_MODE_VIDEO: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="18" height="18" viewBox="0 0 18 18" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><rect x="2.25" y="3.25" width="13.5" height="11.5" rx="1.8"/><line x1="5.25" y1="3.25" x2="5.25" y2="14.75"/><line x1="12.75" y1="3.25" x2="12.75" y2="14.75"/><line x1="2.25" y1="7" x2="5.25" y2="7"/><line x1="2.25" y1="11" x2="5.25" y2="11"/><line x1="12.75" y1="7" x2="15.75" y2="7"/><line x1="12.75" y1="11" x2="15.75" y2="11"/></svg>"#;

const ICON_SAVE: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="18" height="18" viewBox="0 0 18 18" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d="M9 2.75v8.5"/><path d="M5.75 8.25 9 11.5l3.25-3.25"/><path d="M3 12.25v1.5a1.5 1.5 0 0 0 1.5 1.5h9a1.5 1.5 0 0 0 1.5-1.5v-1.5"/></svg>"#;

const ICON_TRASH: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="18" height="18" viewBox="0 0 18 18" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M3.25 5h11.5"/><path d="M6.75 5V3.5a1 1 0 0 1 1-1h2.5a1 1 0 0 1 1 1V5"/><path d="M4.75 5l.65 9.25a1.5 1.5 0 0 0 1.5 1.4h4.2a1.5 1.5 0 0 0 1.5-1.4L13.25 5"/><line x1="7.5" y1="8" x2="7.5" y2="12.5"/><line x1="10.5" y1="8" x2="10.5" y2="12.5"/></svg>"#;

const ICON_CLOSE_SM: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10" viewBox="0 0 10 10" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"><line x1="2.25" y1="2.25" x2="7.75" y2="7.75"/><line x1="7.75" y1="2.25" x2="2.25" y2="7.75"/></svg>"#;

impl AssetSource for BoothAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        let bytes = match path {
            "icons/camera.svg" => Some(ICON_CAMERA),
            "icons/camera_solid.svg" => Some(ICON_CAMERA_SOLID),
            "icons/video_shutter.svg" => Some(ICON_VIDEO_SHUTTER),
            "icons/mode_strip.svg" => Some(ICON_MODE_STRIP),
            "icons/mode_photo.svg" => Some(ICON_MODE_PHOTO),
            "icons/mode_video.svg" => Some(ICON_MODE_VIDEO),
            "icons/save.svg" => Some(ICON_SAVE),
            "icons/trash.svg" => Some(ICON_TRASH),
            "icons/close_sm.svg" => Some(ICON_CLOSE_SM),
            "icons/play.svg" => Some(ICON_PLAY),
            "icons/pause.svg" => Some(ICON_PAUSE),
            "icons/min.svg" => Some(ICON_MINIMIZE),
            "icons/max.svg" => Some(ICON_MAXIMIZE),
            "icons/restore.svg" => Some(ICON_RESTORE),
            "icons/close.svg" => Some(ICON_CLOSE),
            _ => None,
        };
        Ok(bytes.map(Cow::Borrowed))
    }

    fn list(&self, _path: &str) -> Result<Vec<SharedString>> {
        Ok(vec![
            "icons/camera.svg".into(),
            "icons/camera_solid.svg".into(),
            "icons/video_shutter.svg".into(),
            "icons/mode_strip.svg".into(),
            "icons/mode_photo.svg".into(),
            "icons/mode_video.svg".into(),
            "icons/save.svg".into(),
            "icons/trash.svg".into(),
            "icons/close_sm.svg".into(),
            "icons/play.svg".into(),
            "icons/pause.svg".into(),
            "icons/min.svg".into(),
            "icons/max.svg".into(),
            "icons/restore.svg".into(),
            "icons/close.svg".into(),
        ])
    }
}
