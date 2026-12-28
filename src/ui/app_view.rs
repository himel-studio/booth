use crate::effects::apply_effect;
use crate::frame::{VideoFrame, compose_strip_2x2};
use crate::media::camera::{CameraController, CameraFormat, CameraStatus};
use crate::media::open_windows_settings;
use crate::media::player::VideoPlayer;
use crate::media::recorder::ActiveRecording;
use crate::media::shutter_sound;
use crate::model::{
    AppState, BoothError, BoothSession, CaptureEntry, CaptureMode, EffectKind, PanelTab,
    SessionCommand,
};
use crate::storage::CaptureStore;
use crate::ui::bottom_bar::render_bottom_bar;
use crate::ui::dot_matrix::render_photo_booth_countdown;
use crate::ui::filmstrip::render_filmstrip;
use crate::ui::panel::render_effects_grid_stage;
use crate::ui::review::{render_review_bottom_bar, render_review_viewfinder};
use crate::ui::theme;
use crate::ui::titlebar::render_titlebar;
use chrono::Utc;
use gpui::{
    AnyElement, Context, FocusHandle, Focusable, ImageSource, ObjectFit, Render, RenderImage,
    Window, actions, div, img, prelude::*, px,
};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

actions!(
    booth,
    [
        TriggerShutter,
        EscapeAction,
        FocusNextControl,
        FocusPrevControl,
        ActivateFocusedControl,
        SelectPrevCapture,
        SelectNextCapture
    ]
);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusedControl {
    Mode(CaptureMode),
    Shutter,
    Effects,
}

impl FocusedControl {
    const ORDER: [Self; 5] = [
        Self::Mode(CaptureMode::Strip),
        Self::Mode(CaptureMode::Photo),
        Self::Mode(CaptureMode::Video),
        Self::Shutter,
        Self::Effects,
    ];

    fn next(current: Option<Self>) -> Self {
        match current {
            None => Self::Shutter,
            Some(item) => {
                let idx = Self::ORDER.iter().position(|c| *c == item).unwrap_or(0);
                Self::ORDER[(idx + 1) % Self::ORDER.len()]
            }
        }
    }

    fn prev(current: Option<Self>) -> Self {
        match current {
            None => Self::Effects,
            Some(item) => {
                let idx = Self::ORDER.iter().position(|c| *c == item).unwrap_or(0);
                Self::ORDER[(idx + Self::ORDER.len() - 1) % Self::ORDER.len()]
            }
        }
    }
}

pub struct BoothApp {
    focus_handle: FocusHandle,
    focused_control: Option<FocusedControl>,
    session: BoothSession,
    store: CaptureStore,
    camera: CameraController,
    simulated_camera: bool,
    camera_format: CameraFormat,
    camera_ready: bool,
    last_frame_seq: u64,
    live_image: Option<Arc<RenderImage>>,
    effect_previews: HashMap<EffectKind, Arc<RenderImage>>,
    last_preview_seq: u64,
    captures: Vec<CaptureEntry>,
    thumbnails: HashMap<String, Arc<RenderImage>>,
    strip_poses: Vec<VideoFrame>,
    active_recording: Option<ActiveRecording>,
    review_image: Option<Arc<RenderImage>>,
    review_player: Option<VideoPlayer>,
    last_review_frame_seq: u64,
    export_notice: Option<String>,
    flash_started_at: Option<Instant>,
}

impl BoothApp {
    pub fn new(
        store: CaptureStore,
        simulated_camera: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);

        let session = BoothSession::new();
        let camera = CameraController::start(session.effect, simulated_camera);
        let captures = store.load_gallery().unwrap_or_default();
        let mut thumbnails = HashMap::new();
        for entry in &captures {
            if let Ok(bytes) = std::fs::read(&entry.thumb_path)
                && let Ok(frame) = VideoFrame::decode_jpeg(&bytes)
                && let Some(image) = frame.to_render_image()
            {
                thumbnails.insert(entry.metadata.id.clone(), image);
            }
        }

        let app = Self {
            focus_handle,
            focused_control: None,
            session,
            store,
            camera,
            simulated_camera,
            camera_format: CameraFormat::default(),
            camera_ready: false,
            last_frame_seq: 0,
            live_image: None,
            effect_previews: HashMap::new(),
            last_preview_seq: 0,
            captures,
            thumbnails,
            strip_poses: Vec::new(),
            active_recording: None,
            review_image: None,
            review_player: None,
            last_review_frame_seq: 0,
            export_notice: None,
            flash_started_at: None,
        };

        cx.spawn_in(window, async move |weak, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(33))
                    .await;
                let keep_going = weak
                    .update_in(cx, |this, window, cx| {
                        this.poll_media_tick(window, cx);
                    })
                    .is_ok();
                if !keep_going {
                    break;
                }
            }
        })
        .detach();

        app
    }

    fn trigger_flash(&mut self) {
        self.flash_started_at = Some(Instant::now());
    }

    fn current_flash_alpha(&self) -> f32 {
        let Some(started) = self.flash_started_at else {
            return 0.0;
        };
        let ms = started.elapsed().as_secs_f32() * 1000.0;
        if ms < 70.0 {
            0.92
        } else if ms < 300.0 {
            0.92 * (1.0 - (ms - 70.0) / 230.0)
        } else {
            0.0
        }
    }

    fn poll_media_tick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut needs_notify = false;

        if let Some(started) = self.flash_started_at {
            needs_notify = true;
            if started.elapsed() >= Duration::from_millis(300) {
                self.flash_started_at = None;
            }
        }

        match self.camera.status() {
            CameraStatus::Starting => {}
            CameraStatus::Streaming(fmt) => {
                self.camera_format = fmt;
                if self.live_image.is_some() && !self.camera_ready {
                    self.camera_ready = true;
                    if matches!(self.session.state, AppState::Preparing) {
                        self.session.on_camera_ready();
                        needs_notify = true;
                    }
                }
            }
            CameraStatus::Failed(err) => {
                if self.camera_ready || matches!(self.session.state, AppState::Preparing) {
                    self.camera_ready = false;
                    self.abort_in_flight_capture();
                    if !matches!(self.session.state, AppState::Review { .. }) {
                        self.session.on_error(err);
                    }
                    needs_notify = true;
                }
            }
        }

        if let Some(recording) = self.active_recording.as_ref() {
            let elapsed = recording.elapsed_ms();
            self.session.update_recording_elapsed(elapsed);
            needs_notify = true;
        }

        let seq = self.camera.frames().sequence();
        if seq != self.last_frame_seq
            && let Some(frame) = self.camera.frames().latest_processed()
        {
            self.last_frame_seq = seq;
            if let Some(next_image) = frame.to_render_image() {
                if let Some(old) = self.live_image.replace(next_image) {
                    let _ = window.drop_image(old);
                }
                if !self.camera_ready && matches!(self.camera.status(), CameraStatus::Streaming(_))
                {
                    self.camera_ready = true;
                    if matches!(self.session.state, AppState::Preparing) {
                        self.session.on_camera_ready();
                    }
                }
                needs_notify = true;
            }
        }

        if self.session.panel_open
            && self.session.panel_tab == PanelTab::Effects
            && seq != self.last_preview_seq
            && let Some(raw_thumb) = self.camera.frames().latest_raw_preview()
        {
            self.last_preview_seq = seq;
            for effect in EffectKind::GRID_3X3 {
                let preview = apply_effect(&raw_thumb, effect);
                if let Some(img) = preview.to_render_image()
                    && let Some(old) = self.effect_previews.insert(effect, img)
                {
                    let _ = window.drop_image(old);
                }
            }
            needs_notify = true;
        }

        if let Some(player) = self.review_player.as_ref() {
            let rseq = player.frame_sequence();
            if rseq != self.last_review_frame_seq
                && let Some(frame) = player.current_frame()
                && let Some(next_img) = frame.to_render_image()
            {
                self.last_review_frame_seq = rseq;
                if let Some(old) = self.review_image.replace(next_img) {
                    let _ = window.drop_image(old);
                }
                needs_notify = true;
            } else if player.is_playing() {
                needs_notify = true;
            }
        }

        if needs_notify {
            cx.notify();
        }
    }

    pub fn select_mode(&mut self, mode: CaptureMode, window: &mut Window, cx: &mut Context<Self>) {
        self.focused_control = None;
        if self.session.set_mode(mode) {
            self.focus_handle.focus(window, cx);
            cx.notify();
        }
    }

    pub fn select_effect(
        &mut self,
        effect: EffectKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focused_control = None;
        if self.session.set_effect(effect) {
            self.session.panel_open = false;
            self.camera.set_effect(effect);
            self.focus_handle.focus(window, cx);
            cx.notify();
        }
    }

    pub fn toggle_panel(&mut self, tab: PanelTab, window: &mut Window, cx: &mut Context<Self>) {
        self.focused_control = None;
        self.session.toggle_panel(tab);
        if self.session.panel_open && self.session.panel_tab == PanelTab::Effects {
            self.refresh_effect_previews(window);
        }
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    fn focus_next_control(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.session.state, AppState::Review { .. }) {
            self.focused_control = Some(FocusedControl::next(self.focused_control));
            cx.notify();
        }
    }

    fn focus_prev_control(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.session.state, AppState::Review { .. }) {
            self.focused_control = Some(FocusedControl::prev(self.focused_control));
            cx.notify();
        }
    }

    fn activate_focused_control(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.focused_control {
            Some(FocusedControl::Mode(mode)) => {
                if self.session.set_mode(mode) {
                    cx.notify();
                }
            }
            Some(FocusedControl::Shutter) => {
                self.trigger_shutter(window, cx);
            }
            Some(FocusedControl::Effects) => {
                self.session.toggle_panel(PanelTab::Effects);
                if self.session.panel_open && self.session.panel_tab == PanelTab::Effects {
                    self.refresh_effect_previews(window);
                }
                cx.notify();
            }
            None => {}
        }
    }

    pub fn select_panel_tab(&mut self, tab: PanelTab, window: &mut Window, cx: &mut Context<Self>) {
        self.session.panel_tab = tab;
        self.session.panel_open = true;
        if tab == PanelTab::Effects {
            self.refresh_effect_previews(window);
        }
        cx.notify();
    }

    fn refresh_effect_previews(&mut self, window: &mut Window) {
        if let Some(raw_thumb) = self.camera.frames().latest_raw_preview() {
            for effect in EffectKind::GRID_3X3 {
                let preview = apply_effect(&raw_thumb, effect);
                if let Some(img) = preview.to_render_image()
                    && let Some(old) = self.effect_previews.insert(effect, img)
                {
                    let _ = window.drop_image(old);
                }
            }
        }
    }

    pub fn trigger_shutter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let AppState::Review { ref capture_id, .. } = self.session.state {
            let is_video = self
                .captures
                .iter()
                .find(|c| &c.metadata.id == capture_id)
                .map(|c| c.metadata.mode == CaptureMode::Video)
                .unwrap_or(false);
            if is_video {
                self.toggle_video_playback(window, cx);
            }
            return;
        }

        let Some(cmd) = self.session.trigger_shutter() else {
            return;
        };
        self.handle_session_command(cmd, window, cx);
        cx.notify();
    }

    pub fn handle_escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let was_review = matches!(self.session.state, AppState::Review { .. });
        let cmd = self.session.handle_escape(self.camera_ready);
        if was_review && !matches!(self.session.state, AppState::Review { .. }) {
            self.clear_review_media(window);
        }
        if let Some(cmd) = cmd {
            self.handle_session_command(cmd, window, cx);
        }
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    pub fn retry_from_error(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let is_mic_only = matches!(
            self.session.state,
            AppState::Error(BoothError::MicrophoneBlocked)
        );
        if is_mic_only && self.camera_ready {
            self.session.state = AppState::Ready;
            self.trigger_shutter(window, cx);
            return;
        }

        if self.session.retry_from_error().is_some() {
            self.camera.signal_stop();
            self.camera_ready = false;
            self.camera = CameraController::start(self.session.effect, self.simulated_camera);
            self.focus_handle.focus(window, cx);
            cx.notify();
        }
    }

    pub fn open_settings_for_error(&mut self) {
        if let AppState::Error(ref err) = self.session.state
            && let Some(uri) = err.settings_uri()
        {
            let _ = open_windows_settings(uri);
        }
    }

    fn handle_session_command(
        &mut self,
        cmd: SessionCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match cmd {
            SessionCommand::StartPhotoCountdown => {
                shutter_sound::play_countdown_tick();
                self.schedule_sequence_ticks(self.session.sequence_id, window, cx);
            }
            SessionCommand::StartStripSequence => {
                shutter_sound::play_countdown_tick();
                self.strip_poses.clear();
                self.schedule_sequence_ticks(self.session.sequence_id, window, cx);
            }
            SessionCommand::CaptureStripPose { .. } => {
                self.trigger_flash();
                shutter_sound::play_shutter_click();
                if let Some(frame) = self.camera.frames().latest_processed() {
                    self.strip_poses.push(frame);
                }
            }
            SessionCommand::CapturePhotoNow => {
                self.trigger_flash();
                shutter_sound::play_shutter_click();
                self.finalize_photo(window, cx);
            }
            SessionCommand::CompleteStrip => {
                self.trigger_flash();
                shutter_sound::play_shutter_click();
                if let Some(frame) = self.camera.frames().latest_processed() {
                    self.strip_poses.push(frame);
                }
                self.finalize_strip(window, cx);
            }
            SessionCommand::StartVideoRecording => {
                self.start_video_recording();
            }
            SessionCommand::StopVideoRecording => {
                self.finalize_video_recording(window, cx);
            }
            SessionCommand::CancelCapture => {
                self.strip_poses.clear();
            }
            SessionCommand::RetryDevice => {}
        }
    }

    fn schedule_sequence_ticks(&self, seq_id: u64, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |weak, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let should_continue = weak
                    .update_in(cx, |this, window, cx| {
                        if this.session.sequence_id != seq_id {
                            return false;
                        }
                        let still_counting = matches!(
                            this.session.state,
                            AppState::Countdown { .. } | AppState::StripSequence { .. }
                        );
                        if !still_counting {
                            return false;
                        }
                        if let Some(cmd) = this.session.advance_one_second(seq_id) {
                            this.handle_session_command(cmd, window, cx);
                        } else if matches!(
                            this.session.state,
                            AppState::Countdown { .. } | AppState::StripSequence { .. }
                        ) {
                            shutter_sound::play_countdown_tick();
                        }
                        cx.notify();
                        matches!(
                            this.session.state,
                            AppState::Countdown { .. } | AppState::StripSequence { .. }
                        )
                    })
                    .unwrap_or(false);
                if !should_continue {
                    break;
                }
            }
        })
        .detach();
    }

    fn finalize_photo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(frame) = self.camera.frames().latest_processed() else {
            self.session.on_error(BoothError::CaptureFailed(
                "No camera frame available".to_string(),
            ));
            return;
        };
        let store = self.store.clone();
        let effect = self.session.effect;
        cx.spawn_in(window, async move |weak, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    store.save_image_capture(&frame, CaptureMode::Photo, effect, Utc::now())
                })
                .await;
            let _ = weak.update_in(cx, |this, window, cx| {
                this.on_capture_finished(result, false, window, cx);
            });
        })
        .detach();
    }

    fn finalize_strip(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let poses = std::mem::take(&mut self.strip_poses);
        if poses.len() < 4 {
            self.session.on_error(BoothError::CaptureFailed(
                "Strip capture did not collect four poses".to_string(),
            ));
            return;
        }
        let pose_array: [VideoFrame; 4] = match poses.try_into() {
            Ok(arr) => arr,
            Err(_) => {
                self.session.on_error(BoothError::CaptureFailed(
                    "Strip capture count mismatch".to_string(),
                ));
                return;
            }
        };
        let store = self.store.clone();
        let effect = self.session.effect;
        cx.spawn_in(window, async move |weak, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let composed = compose_strip_2x2(&pose_array)
                        .map_err(|e| BoothError::CaptureFailed(e.to_string()))?;
                    store.save_image_capture(&composed, CaptureMode::Strip, effect, Utc::now())
                })
                .await;
            let _ = weak.update_in(cx, |this, window, cx| {
                this.on_capture_finished(result, true, window, cx);
            });
        })
        .detach();
    }

    fn start_video_recording(&mut self) {
        let fps = (self.camera_format.fps_num / self.camera_format.fps_den.max(1)).clamp(15, 60);
        let use_real_mic = !self.simulated_camera;
        match ActiveRecording::start(
            self.store.clone(),
            self.camera_format.width,
            self.camera_format.height,
            fps,
            self.session.effect,
            use_real_mic,
        ) {
            Ok(recording) => {
                self.camera.attach_recorder(Some(recording.sink()));
                self.active_recording = Some(recording);
            }
            Err(err) => {
                self.session.on_error(err);
            }
        }
    }

    fn finalize_video_recording(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.camera.attach_recorder(None);
        let Some(recording) = self.active_recording.take() else {
            self.session.state = AppState::Ready;
            return;
        };
        cx.spawn_in(window, async move |weak, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { recording.finalize() })
                .await;
            let _ = weak.update_in(cx, |this, window, cx| {
                this.on_capture_finished(result, true, window, cx);
            });
        })
        .detach();
    }

    fn on_capture_finished(
        &mut self,
        result: std::result::Result<CaptureEntry, BoothError>,
        open_review: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match result {
            Ok(entry) => {
                let id = entry.metadata.id.clone();
                if let Ok(bytes) = std::fs::read(&entry.thumb_path)
                    && let Ok(frame) = VideoFrame::decode_jpeg(&bytes)
                    && let Some(img) = frame.to_render_image()
                    && let Some(old) = self.thumbnails.insert(id.clone(), img)
                {
                    let _ = window.drop_image(old);
                }
                self.captures.insert(0, entry);
                self.session.on_capture_saved(id.clone(), open_review);
                if open_review {
                    self.load_review_media(&id, window);
                }
            }
            Err(err) => {
                self.session.on_error(err);
            }
        }
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    pub fn open_capture_review(
        &mut self,
        capture_id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.session.open_review(capture_id.clone()) {
            self.export_notice = None;
            self.load_review_media(&capture_id, window);
            self.focus_handle.focus(window, cx);
            cx.notify();
        }
    }

    fn step_review_capture(&mut self, delta: isize, window: &mut Window, cx: &mut Context<Self>) {
        let AppState::Review { ref capture_id, .. } = self.session.state else {
            return;
        };
        if self.captures.is_empty() {
            return;
        }
        let Some(idx) = self
            .captures
            .iter()
            .position(|c| &c.metadata.id == capture_id)
        else {
            return;
        };
        let next_idx = (idx as isize + delta).clamp(0, (self.captures.len() - 1) as isize) as usize;
        let next_id = self.captures[next_idx].metadata.id.clone();
        let is_different = next_id != *capture_id;
        if is_different {
            self.open_capture_review(next_id, window, cx);
        }
    }

    fn load_review_media(&mut self, capture_id: &str, window: &mut Window) {
        self.clear_review_media(window);
        let Some(entry) = self.captures.iter().find(|c| c.metadata.id == capture_id) else {
            return;
        };
        match entry.metadata.mode {
            CaptureMode::Photo | CaptureMode::Strip => {
                if let Ok(bytes) = std::fs::read(&entry.media_path)
                    && let Ok(frame) = VideoFrame::decode_jpeg(&bytes)
                    && let Some(image) = frame.to_render_image()
                {
                    self.review_image = Some(image);
                }
            }
            CaptureMode::Video => {
                let player = VideoPlayer::open(
                    entry.media_path.clone(),
                    entry.metadata.duration_ms.unwrap_or(0),
                );
                self.review_player = Some(player);
                self.last_review_frame_seq = 0;
            }
        }
    }

    fn clear_review_media(&mut self, window: &mut Window) {
        if let Some(mut player) = self.review_player.take() {
            player.stop();
        }
        if let Some(old) = self.review_image.take() {
            let _ = window.drop_image(old);
        }
        self.export_notice = None;
    }

    pub fn exit_review(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.clear_review_media(window);
        self.session.back_to_camera(self.camera_ready);
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    pub fn toggle_video_playback(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if let Some(player) = self.review_player.as_ref() {
            player.toggle_play();
            cx.notify();
        }
    }

    pub fn save_review_as(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = self.current_review_entry().cloned() else {
            return;
        };
        let store = self.store.clone();
        let suggested = entry.suggested_export_name();
        let (filter_name, ext) = match entry.metadata.mode {
            CaptureMode::Photo | CaptureMode::Strip => ("JPEG Image", "jpg"),
            CaptureMode::Video => ("MP4 Video", "mp4"),
        };

        cx.spawn_in(window, async move |weak, cx| {
            let notice = cx
                .background_executor()
                .spawn(async move {
                    let chosen = rfd::FileDialog::new()
                        .set_file_name(&suggested)
                        .add_filter(filter_name, &[ext])
                        .save_file();
                    match chosen {
                        Some(dest) => match store.export_capture(&entry, &dest) {
                            Ok(()) => Some(format!(
                                "Saved to {}",
                                dest.file_name().and_then(|n| n.to_str()).unwrap_or("file")
                            )),
                            Err(err) => Some(format!("Save failed: {err}")),
                        },
                        None => None,
                    }
                })
                .await;

            if let Some(text) = notice {
                let _ = weak.update_in(cx, |this, _, cx| {
                    this.export_notice = Some(text);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn request_delete_capture(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.session.request_delete_confirmation();
        cx.notify();
    }

    pub fn cancel_delete_capture(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.session.cancel_delete_confirmation();
        cx.notify();
    }

    pub fn confirm_delete_capture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = self.current_review_entry().cloned() else {
            return;
        };
        self.clear_review_media(window);
        if self.store.delete_capture(&entry).is_ok() {
            if let Some(old_thumb) = self.thumbnails.remove(&entry.metadata.id) {
                let _ = window.drop_image(old_thumb);
            }
            self.captures.retain(|c| c.metadata.id != entry.metadata.id);
        }
        self.session.back_to_camera(self.camera_ready);
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    fn abort_in_flight_capture(&mut self) {
        self.strip_poses.clear();
        self.camera.attach_recorder(None);
        if let Some(rec) = self.active_recording.take() {
            rec.abort();
        }
    }

    fn current_review_entry(&self) -> Option<&CaptureEntry> {
        if let AppState::Review { ref capture_id, .. } = self.session.state {
            self.captures.iter().find(|c| &c.metadata.id == capture_id)
        } else {
            None
        }
    }

    fn render_camera_stage(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut stage = div()
            .relative()
            .flex_1()
            .w_full()
            .overflow_hidden()
            .bg(theme::color_bg())
            .flex()
            .items_center()
            .justify_center();

        if let Some(ref image) = self.live_image {
            stage = stage.child(
                img(ImageSource::Render(image.clone()))
                    .size_full()
                    .object_fit(ObjectFit::Contain),
            );
        } else if matches!(self.session.state, AppState::Preparing) {
            stage = stage.child(
                div()
                    .font_family(theme::FONT_UI)
                    .text_size(px(14.0))
                    .text_color(theme::color_text_secondary())
                    .child("Starting camera…"),
            );
        }

        match &self.session.state {
            AppState::Countdown { remaining_secs } => {
                stage = stage.child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_end()
                        .pb(px(28.0))
                        .gap(px(12.0))
                        .child(render_photo_booth_countdown(*remaining_secs, None))
                        .child(self.render_cancel_pill(cx)),
                );
            }
            AppState::StripSequence {
                pose_index,
                total_poses,
                remaining_secs,
            } => {
                stage = stage.child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_end()
                        .pb(px(28.0))
                        .gap(px(12.0))
                        .child(render_photo_booth_countdown(
                            *remaining_secs,
                            Some((*pose_index, *total_poses)),
                        ))
                        .child(self.render_cancel_pill(cx)),
                );
            }
            AppState::Finalizing { mode } => {
                let label = match mode {
                    CaptureMode::Video => "Saving video…",
                    CaptureMode::Strip => "Composing strip…",
                    CaptureMode::Photo => "Saving photo…",
                };
                stage = stage.child(
                    div()
                        .absolute()
                        .inset_0()
                        .bg(theme::color_scrim())
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .px(px(20.0))
                                .py(px(12.0))
                                .rounded(px(8.0))
                                .bg(theme::color_surface())
                                .border_1()
                                .border_color(theme::color_border())
                                .font_family(theme::FONT_UI)
                                .text_size(px(14.0))
                                .text_color(theme::color_text())
                                .child(label),
                        ),
                );
            }
            AppState::Error(err) => {
                stage = stage.child(self.render_error_overlay(err, cx));
            }
            _ => {}
        }

        if self.session.panel_open {
            stage = stage.child(render_effects_grid_stage(
                self.session.effect,
                &self.effect_previews,
                cx,
            ));
        }

        stage.into_any_element()
    }

    fn render_cancel_pill(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .id("capture-cancel")
            .h(px(32.0))
            .px(px(16.0))
            .rounded_full()
            .bg(theme::color_countdown_scrim())
            .border_1()
            .border_color(gpui::rgba(0xFFFFFF26))
            .flex()
            .items_center()
            .justify_center()
            .font_family(theme::FONT_UI)
            .text_size(px(13.0))
            .font_weight(gpui::FontWeight::MEDIUM)
            .text_color(theme::color_text())
            .cursor_pointer()
            .hover(|s| s.bg(theme::color_surface_hover()))
            .on_click(cx.listener(|this, _, window, cx| {
                this.handle_escape(window, cx);
            }))
            .child("Cancel")
            .into_any_element()
    }

    fn render_error_overlay(&self, err: &BoothError, cx: &mut Context<Self>) -> AnyElement {
        let mut buttons = div().flex().flex_row().items_center().gap(px(8.0));
        let has_settings = err.settings_uri().is_some();

        if has_settings {
            buttons = buttons.child(
                div()
                    .id("error-open-settings")
                    .h(px(34.0))
                    .px(px(14.0))
                    .rounded(px(7.0))
                    .bg(theme::color_text())
                    .flex()
                    .items_center()
                    .justify_center()
                    .font_family(theme::FONT_UI)
                    .text_size(px(13.0))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(theme::color_text_dark())
                    .cursor_pointer()
                    .hover(|s| s.bg(gpui::rgb(0xFFFFFF)))
                    .on_click(cx.listener(|this, _, _, _| {
                        this.open_settings_for_error();
                    }))
                    .child("Open Settings"),
            );
        }

        let retry_btn = if has_settings {
            div()
                .id("error-retry")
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
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(theme::color_text())
                .cursor_pointer()
                .hover(|s| s.bg(theme::button_metal_hover_bg()))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.retry_from_error(window, cx);
                }))
                .child("Retry")
        } else {
            div()
                .id("error-retry")
                .h(px(34.0))
                .px(px(14.0))
                .rounded(px(7.0))
                .bg(theme::color_text())
                .flex()
                .items_center()
                .justify_center()
                .font_family(theme::FONT_UI)
                .text_size(px(13.0))
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(theme::color_text_dark())
                .cursor_pointer()
                .hover(|s| s.bg(gpui::rgb(0xFFFFFF)))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.retry_from_error(window, cx);
                }))
                .child("Retry")
        };

        buttons = buttons.child(retry_btn);

        if !err.is_camera_blocking() && self.camera_ready {
            buttons = buttons.child(
                div()
                    .id("error-dismiss")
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
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(theme::color_text())
                    .cursor_pointer()
                    .hover(|s| s.bg(theme::button_metal_hover_bg()))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.handle_escape(window, cx);
                    }))
                    .child("Cancel"),
            );
        }

        div()
            .absolute()
            .inset_0()
            .bg(theme::color_scrim())
            .flex()
            .items_center()
            .justify_center()
            .p(px(24.0))
            .child(
                div()
                    .max_w(px(420.0))
                    .p(px(24.0))
                    .rounded(px(12.0))
                    .bg(theme::color_surface())
                    .border_1()
                    .border_color(theme::color_border())
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .child(
                        div()
                            .font_family(theme::FONT_UI)
                            .text_size(px(18.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme::color_text())
                            .child(err.title()),
                    )
                    .child(
                        div()
                            .font_family(theme::FONT_UI)
                            .text_size(px(14.0))
                            .text_color(theme::color_text_secondary())
                            .child(err.detail()),
                    )
                    .child(div().pt(px(8.0)).child(buttons)),
            )
            .into_any_element()
    }
}

impl Drop for BoothApp {
    fn drop(&mut self) {
        self.abort_in_flight_capture();
        if let Some(mut player) = self.review_player.take() {
            player.stop();
        }
        self.camera.signal_stop();
    }
}

impl Focusable for BoothApp {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for BoothApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let titlebar = render_titlebar(window);

        let (stage, bottom) = if let AppState::Review {
            ref capture_id,
            confirm_delete,
        } = self.session.state
            && let Some(entry) = self
                .captures
                .iter()
                .find(|c| &c.metadata.id == capture_id)
                .cloned()
        {
            let video_state = self.review_player.as_ref().map(|p| {
                (
                    p.is_playing(),
                    p.position_ms(),
                    p.duration_ms().max(entry.metadata.duration_ms.unwrap_or(0)),
                )
            });
            (
                render_review_viewfinder(
                    &entry,
                    self.review_image.as_ref(),
                    self.export_notice.as_deref(),
                ),
                render_review_bottom_bar(&entry, confirm_delete, video_state, cx),
            )
        } else {
            (
                self.render_camera_stage(cx),
                render_bottom_bar(&self.session, self.captures.len(), self.focused_control, cx),
            )
        };

        let flash_alpha = self.current_flash_alpha();
        let mut stage_container = div()
            .relative()
            .flex_1()
            .w_full()
            .overflow_hidden()
            .flex()
            .flex_col()
            .child(stage);
        if flash_alpha > 0.0 {
            stage_container = stage_container.child(
                div()
                    .absolute()
                    .inset_0()
                    .bg(gpui::white())
                    .opacity(flash_alpha),
            );
        }

        let selected_review_id = match &self.session.state {
            AppState::Review { capture_id, .. } => Some(capture_id.as_str()),
            _ => None,
        };
        let show_filmstrip = !self.captures.is_empty()
            && !self.session.panel_open
            && !self.session.is_busy()
            && !matches!(self.session.state, AppState::Error(_));

        let mut root = div()
            .id("booth-root")
            .key_context("Booth")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|this, _: &TriggerShutter, window, cx| {
                this.trigger_shutter(window, cx);
            }))
            .on_action(cx.listener(|this, _: &EscapeAction, window, cx| {
                this.focused_control = None;
                this.handle_escape(window, cx);
            }))
            .on_action(cx.listener(|this, _: &FocusNextControl, _, cx| {
                this.focus_next_control(cx);
            }))
            .on_action(cx.listener(|this, _: &FocusPrevControl, _, cx| {
                this.focus_prev_control(cx);
            }))
            .on_action(cx.listener(|this, _: &ActivateFocusedControl, window, cx| {
                this.activate_focused_control(window, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectPrevCapture, window, cx| {
                this.step_review_capture(-1, window, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectNextCapture, window, cx| {
                this.step_review_capture(1, window, cx);
            }))
            .size_full()
            .flex()
            .flex_col()
            .bg(theme::color_bg())
            .text_color(theme::color_text())
            .font_family(theme::FONT_UI)
            .child(titlebar)
            .child(stage_container);

        if show_filmstrip {
            root = root.child(render_filmstrip(
                &self.captures,
                &self.thumbnails,
                selected_review_id,
                cx,
            ));
        }

        root.child(bottom)
    }
}
