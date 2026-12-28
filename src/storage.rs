use crate::frame::VideoFrame;
use crate::model::{BoothError, CaptureEntry, CaptureMetadata, CaptureMode, EffectKind};
use anyhow::{Context, Result, anyhow};
use chrono::{DateTime, Utc};
use std::fs;
use std::path::{Path, PathBuf};
use uuid::Uuid;

pub const MIN_IMAGE_FREE_BYTES: u64 = 16 * 1024 * 1024;
pub const MIN_VIDEO_FREE_BYTES: u64 = 64 * 1024 * 1024;
const THUMB_MAX_WIDTH: u32 = 320;
const TEMP_PREFIX: &str = ".tmp-";

#[derive(Debug, Clone)]
pub struct CaptureStore {
    root: PathBuf,
    min_free_override: Option<u64>,
}

pub struct StagedCapture {
    pub id: String,
    pub temp_dir: PathBuf,
    pub final_dir: PathBuf,
    pub media_path: PathBuf,
    pub thumb_path: PathBuf,
    pub meta_path: PathBuf,
}

impl CaptureStore {
    pub fn default_windows() -> Result<Self> {
        let local_app_data = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .ok_or_else(|| anyhow!("LOCALAPPDATA environment variable is not set"))?;
        Self::new(local_app_data.join("Booth").join("Captures"))
    }

    pub fn new(root: PathBuf) -> Result<Self> {
        fs::create_dir_all(&root)
            .with_context(|| format!("failed to create captures directory {}", root.display()))?;
        Ok(Self {
            root,
            min_free_override: None,
        })
    }

    pub fn with_simulated_free_bytes(mut self, free_bytes: u64) -> Self {
        self.min_free_override = Some(free_bytes);
        self
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn available_free_bytes(&self) -> Result<u64> {
        if let Some(simulated) = self.min_free_override {
            return Ok(simulated);
        }
        query_free_disk_bytes(&self.root)
    }

    pub fn ensure_space_for(&self, mode: CaptureMode) -> std::result::Result<(), BoothError> {
        let required = match mode {
            CaptureMode::Photo | CaptureMode::Strip => MIN_IMAGE_FREE_BYTES,
            CaptureMode::Video => MIN_VIDEO_FREE_BYTES,
        };
        match self.available_free_bytes() {
            Ok(free) if free >= required => Ok(()),
            Ok(_) => Err(BoothError::InsufficientSpace),
            Err(_) => Ok(()),
        }
    }

    pub fn begin_staged(
        &self,
        mode: CaptureMode,
        created_at: DateTime<Utc>,
    ) -> std::result::Result<StagedCapture, BoothError> {
        self.ensure_space_for(mode)?;
        let uuid = Uuid::new_v4();
        let short_id = &uuid.simple().to_string()[..8];
        let id = format!("{}_{}", created_at.format("%Y%m%d_%H%M%S_%3f"), short_id);
        let temp_dir = self.root.join(format!("{TEMP_PREFIX}{uuid}"));
        let final_dir = self.root.join(&id);
        fs::create_dir_all(&temp_dir)
            .map_err(|e| BoothError::CaptureFailed(format!("failed to create staging dir: {e}")))?;

        let ext = match mode {
            CaptureMode::Photo | CaptureMode::Strip => "jpg",
            CaptureMode::Video => "mp4",
        };
        Ok(StagedCapture {
            id,
            media_path: temp_dir.join(format!("capture.{ext}")),
            thumb_path: temp_dir.join("thumb.jpg"),
            meta_path: temp_dir.join("meta.json"),
            temp_dir,
            final_dir,
        })
    }

    pub fn commit_staged(
        &self,
        staged: StagedCapture,
        metadata: CaptureMetadata,
    ) -> std::result::Result<CaptureEntry, BoothError> {
        let media_meta = fs::metadata(&staged.media_path).map_err(|e| {
            let _ = fs::remove_dir_all(&staged.temp_dir);
            BoothError::CaptureFailed(format!("capture file missing: {e}"))
        })?;
        if media_meta.len() == 0 {
            let _ = fs::remove_dir_all(&staged.temp_dir);
            return Err(BoothError::CaptureFailed(
                "capture file is empty".to_string(),
            ));
        }

        let meta_json = serde_json::to_vec_pretty(&metadata).map_err(|e| {
            let _ = fs::remove_dir_all(&staged.temp_dir);
            BoothError::CaptureFailed(format!("failed to serialize metadata: {e}"))
        })?;
        fs::write(&staged.meta_path, meta_json).map_err(|e| {
            let _ = fs::remove_dir_all(&staged.temp_dir);
            BoothError::CaptureFailed(format!("failed to write metadata: {e}"))
        })?;

        fs::rename(&staged.temp_dir, &staged.final_dir).map_err(|e| {
            let _ = fs::remove_dir_all(&staged.temp_dir);
            BoothError::CaptureFailed(format!("failed to finalize capture directory: {e}"))
        })?;

        let ext = match metadata.mode {
            CaptureMode::Photo | CaptureMode::Strip => "jpg",
            CaptureMode::Video => "mp4",
        };
        Ok(CaptureEntry {
            media_path: staged.final_dir.join(format!("capture.{ext}")),
            thumb_path: staged.final_dir.join("thumb.jpg"),
            dir_path: staged.final_dir,
            metadata,
        })
    }

    pub fn abort_staged(&self, staged: StagedCapture) {
        let _ = fs::remove_dir_all(&staged.temp_dir);
    }

    pub fn save_image_capture(
        &self,
        frame: &VideoFrame,
        mode: CaptureMode,
        effect: EffectKind,
        created_at: DateTime<Utc>,
    ) -> std::result::Result<CaptureEntry, BoothError> {
        let staged = self.begin_staged(mode, created_at)?;
        let jpeg = frame.encode_jpeg(92).map_err(|e| {
            let _ = fs::remove_dir_all(&staged.temp_dir);
            BoothError::CaptureFailed(format!("failed to encode JPEG: {e}"))
        })?;
        let thumb_frame = frame.downscale_to_width(THUMB_MAX_WIDTH);
        let thumb_jpeg = thumb_frame.encode_jpeg(84).map_err(|e| {
            let _ = fs::remove_dir_all(&staged.temp_dir);
            BoothError::CaptureFailed(format!("failed to encode thumbnail: {e}"))
        })?;

        if let Err(e) = fs::write(&staged.media_path, &jpeg) {
            let _ = fs::remove_dir_all(&staged.temp_dir);
            return Err(BoothError::CaptureFailed(format!(
                "failed to save photo: {e}"
            )));
        }
        if let Err(e) = fs::write(&staged.thumb_path, &thumb_jpeg) {
            let _ = fs::remove_dir_all(&staged.temp_dir);
            return Err(BoothError::CaptureFailed(format!(
                "failed to save thumbnail: {e}"
            )));
        }

        let metadata = CaptureMetadata {
            id: staged.id.clone(),
            mode,
            effect,
            created_at,
            duration_ms: None,
            width: frame.width,
            height: frame.height,
        };
        self.commit_staged(staged, metadata)
    }

    pub fn write_thumbnail(path: &Path, frame: &VideoFrame) -> Result<()> {
        let thumb = frame.downscale_to_width(THUMB_MAX_WIDTH);
        let bytes = thumb.encode_jpeg(84)?;
        fs::write(path, bytes)?;
        Ok(())
    }

    pub fn load_gallery(&self) -> Result<Vec<CaptureEntry>> {
        if !self.root.exists() {
            return Ok(Vec::new());
        }
        let mut entries = Vec::new();
        for item in fs::read_dir(&self.root)? {
            let Ok(dir_entry) = item else {
                continue;
            };
            let path = dir_entry.path();
            if !path.is_dir() {
                continue;
            }
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if name.starts_with(TEMP_PREFIX) {
                let _ = fs::remove_dir_all(&path);
                continue;
            }
            if let Some(entry) = load_complete_entry(&path) {
                entries.push(entry);
            }
        }
        entries.sort_by_key(|a| std::cmp::Reverse(a.metadata.created_at));
        Ok(entries)
    }

    pub fn export_capture(&self, entry: &CaptureEntry, destination: &Path) -> Result<()> {
        fs::copy(&entry.media_path, destination).with_context(|| {
            format!(
                "failed to export {} to {}",
                entry.media_path.display(),
                destination.display()
            )
        })?;
        Ok(())
    }

    pub fn delete_capture(&self, entry: &CaptureEntry) -> Result<()> {
        if entry.dir_path.exists() {
            fs::remove_dir_all(&entry.dir_path).with_context(|| {
                format!("failed to delete capture {}", entry.dir_path.display())
            })?;
        }
        Ok(())
    }
}

fn load_complete_entry(dir: &Path) -> Option<CaptureEntry> {
    let meta_path = dir.join("meta.json");
    let raw = fs::read(&meta_path).ok()?;
    let metadata: CaptureMetadata = serde_json::from_slice(&raw).ok()?;
    let ext = match metadata.mode {
        CaptureMode::Photo | CaptureMode::Strip => "jpg",
        CaptureMode::Video => "mp4",
    };
    let media_path = dir.join(format!("capture.{ext}"));
    let thumb_path = dir.join("thumb.jpg");

    let media_ok = fs::metadata(&media_path)
        .map(|m| m.is_file() && m.len() > 0)
        .unwrap_or(false);
    let thumb_ok = fs::metadata(&thumb_path)
        .map(|m| m.is_file() && m.len() > 0)
        .unwrap_or(false);

    if !media_ok || !thumb_ok {
        return None;
    }

    Some(CaptureEntry {
        metadata,
        dir_path: dir.to_path_buf(),
        media_path,
        thumb_path,
    })
}

fn query_free_disk_bytes(path: &Path) -> Result<u64> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    use windows::core::PCWSTR;

    let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
    wide.push(0);
    let mut free_bytes_available = 0u64;
    unsafe {
        GetDiskFreeSpaceExW(
            PCWSTR(wide.as_ptr()),
            Some(&mut free_bytes_available),
            None,
            None,
        )?;
    }
    Ok(free_bytes_available)
}
