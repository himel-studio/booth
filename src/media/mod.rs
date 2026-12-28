pub mod audio_out;
pub mod camera;
pub mod player;
pub mod recorder;
pub mod shutter_sound;

use crate::model::BoothError;
use anyhow::Result;
use std::os::windows::ffi::OsStrExt;
use windows::Win32::Foundation::E_ACCESSDENIED;
use windows::Win32::Media::MediaFoundation::{
    MF_E_HW_MFT_FAILED_START_STREAMING, MF_E_NO_CAPTURE_DEVICES_AVAILABLE,
    MF_E_VIDEO_RECORDING_DEVICE_INVALIDATED, MF_VERSION, MFSTARTUP_FULL, MFShutdown, MFStartup,
};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HRESULT, PCWSTR};

pub struct MfThreadGuard {
    com_initialized: bool,
    mf_started: bool,
}

impl MfThreadGuard {
    pub fn init() -> Result<Self> {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let com_initialized = hr.is_ok();
        unsafe { MFStartup(MF_VERSION, MFSTARTUP_FULL)? };
        Ok(Self {
            com_initialized,
            mf_started: true,
        })
    }
}

impl Drop for MfThreadGuard {
    fn drop(&mut self) {
        if self.mf_started {
            let _ = unsafe { MFShutdown() };
        }
        if self.com_initialized {
            unsafe { CoUninitialize() };
        }
    }
}

#[inline]
pub fn pack_u64(high: u32, low: u32) -> u64 {
    ((high as u64) << 32) | (low as u64)
}

#[inline]
pub fn unpack_u64(value: u64) -> (u32, u32) {
    ((value >> 32) as u32, (value & 0xFFFF_FFFF) as u32)
}

pub fn classify_camera_hresult(code: HRESULT, message: &str) -> BoothError {
    if code == E_ACCESSDENIED {
        BoothError::CameraPermissionDenied
    } else if code == MF_E_VIDEO_RECORDING_DEVICE_INVALIDATED {
        BoothError::CameraDisconnected
    } else if code == MF_E_NO_CAPTURE_DEVICES_AVAILABLE {
        BoothError::CameraUnavailable("No camera device detected".to_string())
    } else if code == MF_E_HW_MFT_FAILED_START_STREAMING {
        BoothError::CameraUnavailable("Camera could not start streaming".to_string())
    } else {
        BoothError::CameraUnavailable(message.to_string())
    }
}

pub fn is_access_denied(err: &windows::core::Error) -> bool {
    err.code() == E_ACCESSDENIED
}

pub fn open_windows_settings(uri: &str) -> Result<()> {
    let mut wide_uri: Vec<u16> = std::ffi::OsStr::new(uri).encode_wide().collect();
    wide_uri.push(0);
    let mut wide_open: Vec<u16> = std::ffi::OsStr::new("open").encode_wide().collect();
    wide_open.push(0);
    unsafe {
        ShellExecuteW(
            None,
            PCWSTR(wide_open.as_ptr()),
            PCWSTR(wide_uri.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
    Ok(())
}
