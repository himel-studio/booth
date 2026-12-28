use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CaptureMode {
    Photo,
    Strip,
    Video,
}

impl CaptureMode {
    pub const ALL: [Self; 3] = [Self::Photo, Self::Strip, Self::Video];

    pub fn label(self) -> &'static str {
        match self {
            Self::Photo => "Photo",
            Self::Strip => "Strip",
            Self::Video => "Video",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EffectKind {
    Original,
    Contrast,
    Halftone,
    Mirror,
    Sepia,
    Thermal,
    XRay,
    Twirl,
    Bulge,
}

impl EffectKind {
    pub const ALL: [Self; 9] = [
        Self::Original,
        Self::Contrast,
        Self::Halftone,
        Self::Mirror,
        Self::Sepia,
        Self::Thermal,
        Self::XRay,
        Self::Twirl,
        Self::Bulge,
    ];

    pub const GRID_3X3: [Self; 9] = [
        Self::Sepia,
        Self::Contrast,
        Self::Thermal,
        Self::XRay,
        Self::Original,
        Self::Mirror,
        Self::Halftone,
        Self::Twirl,
        Self::Bulge,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Original => "Normal",
            Self::Contrast => "B&W",
            Self::Halftone => "Comic",
            Self::Mirror => "Mirror",
            Self::Sepia => "Sepia",
            Self::Thermal => "Thermal",
            Self::XRay => "X-Ray",
            Self::Twirl => "Twirl",
            Self::Bulge => "Bulge",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Original => "effect-normal",
            Self::Contrast => "effect-bw",
            Self::Halftone => "effect-comic",
            Self::Mirror => "effect-mirror",
            Self::Sepia => "effect-sepia",
            Self::Thermal => "effect-thermal",
            Self::XRay => "effect-xray",
            Self::Twirl => "effect-twirl",
            Self::Bulge => "effect-bulge",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelTab {
    Effects,
    Captures,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaptureMetadata {
    pub id: String,
    pub mode: CaptureMode,
    pub effect: EffectKind,
    pub created_at: DateTime<Utc>,
    pub duration_ms: Option<u64>,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaptureEntry {
    pub metadata: CaptureMetadata,
    pub dir_path: PathBuf,
    pub media_path: PathBuf,
    pub thumb_path: PathBuf,
}

impl CaptureEntry {
    pub fn file_extension(&self) -> &'static str {
        match self.metadata.mode {
            CaptureMode::Photo | CaptureMode::Strip => "jpg",
            CaptureMode::Video => "mp4",
        }
    }

    pub fn suggested_export_name(&self) -> String {
        let stamp = self.metadata.created_at.format("%Y%m%d_%H%M%S");
        let prefix = match self.metadata.mode {
            CaptureMode::Photo => "Booth_Photo",
            CaptureMode::Strip => "Booth_Strip",
            CaptureMode::Video => "Booth_Video",
        };
        format!("{prefix}_{stamp}.{}", self.file_extension())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BoothError {
    CameraPermissionDenied,
    CameraUnavailable(String),
    CameraDisconnected,
    MicrophoneBlocked,
    InsufficientSpace,
    CaptureFailed(String),
}

impl BoothError {
    pub fn title(&self) -> &'static str {
        match self {
            Self::CameraPermissionDenied => "Allow camera access to use Booth",
            Self::CameraUnavailable(_) => "No camera available",
            Self::CameraDisconnected => "Camera disconnected",
            Self::MicrophoneBlocked => "Allow microphone access to record video",
            Self::InsufficientSpace => "Not enough storage space",
            Self::CaptureFailed(_) => "Capture could not be saved",
        }
    }

    pub fn detail(&self) -> String {
        match self {
            Self::CameraPermissionDenied => {
                "Enable camera permission in Windows Settings, then retry.".to_string()
            }
            Self::CameraUnavailable(_) => "Connect a camera and retry.".to_string(),
            Self::CameraDisconnected => "Reconnect your camera and retry to continue.".to_string(),
            Self::MicrophoneBlocked => {
                "Enable microphone permission in Windows Settings before recording video."
                    .to_string()
            }
            Self::InsufficientSpace => {
                "Free up space on your drive before capturing again.".to_string()
            }
            Self::CaptureFailed(reason) => reason.clone(),
        }
    }

    pub fn settings_uri(&self) -> Option<&'static str> {
        match self {
            Self::CameraPermissionDenied => Some("ms-settings:privacy-webcam"),
            Self::MicrophoneBlocked => Some("ms-settings:privacy-microphone"),
            _ => None,
        }
    }

    pub fn is_camera_blocking(&self) -> bool {
        matches!(
            self,
            Self::CameraPermissionDenied | Self::CameraUnavailable(_) | Self::CameraDisconnected
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppState {
    Preparing,
    Ready,
    Countdown {
        remaining_secs: u8,
    },
    StripSequence {
        pose_index: u8,
        total_poses: u8,
        remaining_secs: u8,
    },
    Recording {
        elapsed_ms: u64,
    },
    Finalizing {
        mode: CaptureMode,
    },
    Review {
        capture_id: String,
        confirm_delete: bool,
    },
    Error(BoothError),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionCommand {
    StartPhotoCountdown,
    StartStripSequence,
    CaptureStripPose { pose_index: u8 },
    CapturePhotoNow,
    CompleteStrip,
    StartVideoRecording,
    StopVideoRecording,
    CancelCapture,
    RetryDevice,
}

#[derive(Debug, Clone)]
pub struct BoothSession {
    pub mode: CaptureMode,
    pub effect: EffectKind,
    pub state: AppState,
    pub panel_open: bool,
    pub panel_tab: PanelTab,
    pub sequence_id: u64,
    pub strip_captured: u8,
}

impl Default for BoothSession {
    fn default() -> Self {
        Self::new()
    }
}

impl BoothSession {
    pub const PHOTO_COUNTDOWN_SECS: u8 = 3;
    pub const STRIP_POSE_COUNT: u8 = 4;
    pub const STRIP_INTERVAL_SECS: u8 = 2;

    pub fn new() -> Self {
        Self {
            mode: CaptureMode::Photo,
            effect: EffectKind::Original,
            state: AppState::Preparing,
            panel_open: false,
            panel_tab: PanelTab::Effects,
            sequence_id: 0,
            strip_captured: 0,
        }
    }

    pub fn can_change_mode(&self) -> bool {
        matches!(self.state, AppState::Ready | AppState::Preparing)
    }

    pub fn can_trigger_shutter(&self) -> bool {
        matches!(self.state, AppState::Ready | AppState::Recording { .. })
    }

    pub fn is_busy(&self) -> bool {
        matches!(
            self.state,
            AppState::Countdown { .. }
                | AppState::StripSequence { .. }
                | AppState::Recording { .. }
                | AppState::Finalizing { .. }
        )
    }

    pub fn set_mode(&mut self, mode: CaptureMode) -> bool {
        if !self.can_change_mode() {
            return false;
        }
        self.mode = mode;
        true
    }

    pub fn set_effect(&mut self, effect: EffectKind) -> bool {
        if matches!(self.state, AppState::Finalizing { .. }) {
            return false;
        }
        self.effect = effect;
        true
    }

    pub fn toggle_panel(&mut self, tab: PanelTab) {
        if matches!(
            self.state,
            AppState::Countdown { .. }
                | AppState::StripSequence { .. }
                | AppState::Recording { .. }
                | AppState::Finalizing { .. }
        ) {
            return;
        }
        if self.panel_open && self.panel_tab == tab {
            self.panel_open = false;
        } else {
            self.panel_open = true;
            self.panel_tab = tab;
        }
    }

    pub fn on_camera_ready(&mut self) {
        if matches!(self.state, AppState::Preparing | AppState::Error(_)) {
            self.state = AppState::Ready;
        }
    }

    pub fn on_error(&mut self, error: BoothError) {
        self.sequence_id = self.sequence_id.wrapping_add(1);
        self.strip_captured = 0;
        self.panel_open = false;
        self.state = AppState::Error(error);
    }

    pub fn trigger_shutter(&mut self) -> Option<SessionCommand> {
        match self.state {
            AppState::Ready => {
                self.panel_open = false;
                self.sequence_id = self.sequence_id.wrapping_add(1);
                match self.mode {
                    CaptureMode::Photo => {
                        self.state = AppState::Countdown {
                            remaining_secs: Self::PHOTO_COUNTDOWN_SECS,
                        };
                        Some(SessionCommand::StartPhotoCountdown)
                    }
                    CaptureMode::Strip => {
                        self.strip_captured = 0;
                        self.state = AppState::StripSequence {
                            pose_index: 1,
                            total_poses: Self::STRIP_POSE_COUNT,
                            remaining_secs: Self::STRIP_INTERVAL_SECS,
                        };
                        Some(SessionCommand::StartStripSequence)
                    }
                    CaptureMode::Video => {
                        self.state = AppState::Recording { elapsed_ms: 0 };
                        Some(SessionCommand::StartVideoRecording)
                    }
                }
            }
            AppState::Recording { .. } => {
                self.state = AppState::Finalizing {
                    mode: CaptureMode::Video,
                };
                Some(SessionCommand::StopVideoRecording)
            }
            _ => None,
        }
    }

    pub fn advance_one_second(&mut self, seq_id: u64) -> Option<SessionCommand> {
        if seq_id != self.sequence_id {
            return None;
        }
        match self.state {
            AppState::Countdown { remaining_secs } => {
                if remaining_secs > 1 {
                    self.state = AppState::Countdown {
                        remaining_secs: remaining_secs - 1,
                    };
                    None
                } else {
                    self.state = AppState::Finalizing {
                        mode: CaptureMode::Photo,
                    };
                    Some(SessionCommand::CapturePhotoNow)
                }
            }
            AppState::StripSequence {
                pose_index,
                total_poses,
                remaining_secs,
            } => {
                if remaining_secs > 1 {
                    self.state = AppState::StripSequence {
                        pose_index,
                        total_poses,
                        remaining_secs: remaining_secs - 1,
                    };
                    None
                } else {
                    self.strip_captured = pose_index;
                    if pose_index >= total_poses {
                        self.state = AppState::Finalizing {
                            mode: CaptureMode::Strip,
                        };
                        Some(SessionCommand::CompleteStrip)
                    } else {
                        self.state = AppState::StripSequence {
                            pose_index: pose_index + 1,
                            total_poses,
                            remaining_secs: Self::STRIP_INTERVAL_SECS,
                        };
                        Some(SessionCommand::CaptureStripPose { pose_index })
                    }
                }
            }
            _ => None,
        }
    }

    pub fn update_recording_elapsed(&mut self, elapsed_ms: u64) {
        if let AppState::Recording {
            elapsed_ms: ref mut current,
        } = self.state
        {
            *current = elapsed_ms;
        }
    }

    pub fn on_capture_saved(&mut self, capture_id: String, open_review: bool) {
        self.strip_captured = 0;
        if open_review {
            self.panel_open = false;
            self.state = AppState::Review {
                capture_id,
                confirm_delete: false,
            };
        } else {
            self.state = AppState::Ready;
        }
    }

    pub fn open_review(&mut self, capture_id: String) -> bool {
        if self.is_busy() {
            return false;
        }
        self.panel_open = false;
        self.state = AppState::Review {
            capture_id,
            confirm_delete: false,
        };
        true
    }

    pub fn request_delete_confirmation(&mut self) {
        if let AppState::Review {
            ref mut confirm_delete,
            ..
        } = self.state
        {
            *confirm_delete = true;
        }
    }

    pub fn cancel_delete_confirmation(&mut self) {
        if let AppState::Review {
            ref mut confirm_delete,
            ..
        } = self.state
        {
            *confirm_delete = false;
        }
    }

    pub fn back_to_camera(&mut self, camera_ready: bool) {
        self.panel_open = false;
        if camera_ready {
            self.state = AppState::Ready;
        } else {
            self.state = AppState::Preparing;
        }
    }

    pub fn handle_escape(&mut self, camera_ready: bool) -> Option<SessionCommand> {
        if self.panel_open {
            self.panel_open = false;
            return None;
        }
        match self.state {
            AppState::Countdown { .. } | AppState::StripSequence { .. } => {
                self.sequence_id = self.sequence_id.wrapping_add(1);
                self.strip_captured = 0;
                self.state = AppState::Ready;
                Some(SessionCommand::CancelCapture)
            }
            AppState::Review {
                confirm_delete: true,
                ..
            } => {
                self.cancel_delete_confirmation();
                None
            }
            AppState::Review {
                confirm_delete: false,
                ..
            } => {
                self.back_to_camera(camera_ready);
                None
            }
            AppState::Error(BoothError::MicrophoneBlocked)
            | AppState::Error(BoothError::InsufficientSpace)
            | AppState::Error(BoothError::CaptureFailed(_)) => {
                if camera_ready {
                    self.state = AppState::Ready;
                }
                None
            }
            _ => None,
        }
    }

    pub fn retry_from_error(&mut self) -> Option<SessionCommand> {
        if let AppState::Error(_) = self.state {
            self.state = AppState::Preparing;
            return Some(SessionCommand::RetryDevice);
        }
        None
    }
}

pub fn format_duration_ms(ms: u64) -> String {
    let total_secs = ms / 1000;
    let mins = total_secs / 60;
    let secs = total_secs % 60;
    format!("{mins:02}:{secs:02}")
}
