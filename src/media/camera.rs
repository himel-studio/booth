use crate::effects::apply_effect;
use crate::frame::VideoFrame;
use crate::media::recorder::RecorderFrameSink;
use crate::media::{MfThreadGuard, classify_camera_hresult, pack_u64, unpack_u64};
use crate::model::{BoothError, EffectKind};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use windows::Win32::Media::MediaFoundation::{
    IMFActivate, IMFAttributes, IMFMediaSource, IMFMediaType, IMFSourceReader,
    MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE, MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
    MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE,
    MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING,
    MF_SOURCE_READER_FIRST_VIDEO_STREAM, MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED,
    MF_SOURCE_READERF_ENDOFSTREAM, MF_SOURCE_READERF_ERROR, MFCreateAttributes, MFCreateMediaType,
    MFCreateSourceReaderFromMediaSource, MFEnumDeviceSources, MFMediaType_Video,
    MFVideoFormat_RGB32,
};
use windows::Win32::System::Com::CoTaskMemFree;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CameraFormat {
    pub width: u32,
    pub height: u32,
    pub fps_num: u32,
    pub fps_den: u32,
}

impl Default for CameraFormat {
    fn default() -> Self {
        Self {
            width: 1280,
            height: 720,
            fps_num: 30,
            fps_den: 1,
        }
    }
}

#[derive(Debug, Clone)]
pub enum CameraStatus {
    Starting,
    Streaming(CameraFormat),
    Failed(BoothError),
}

#[derive(Clone)]
pub struct LatestFrameSlot {
    inner: Arc<Mutex<Option<VideoFrame>>>,
    raw_preview: Arc<Mutex<Option<VideoFrame>>>,
    seq: Arc<AtomicU64>,
}

impl Default for LatestFrameSlot {
    fn default() -> Self {
        Self::new()
    }
}

impl LatestFrameSlot {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(None)),
            raw_preview: Arc::new(Mutex::new(None)),
            seq: Arc::new(AtomicU64::new(0)),
        }
    }

    pub fn publish(&self, processed: VideoFrame, raw_thumb: VideoFrame) {
        if let Ok(mut guard) = self.inner.lock() {
            *guard = Some(processed);
        }
        if let Ok(mut guard) = self.raw_preview.lock() {
            *guard = Some(raw_thumb);
        }
        self.seq.fetch_add(1, Ordering::Release);
    }

    pub fn sequence(&self) -> u64 {
        self.seq.load(Ordering::Acquire)
    }

    pub fn latest_processed(&self) -> Option<VideoFrame> {
        self.inner.lock().ok().and_then(|g| g.clone())
    }

    pub fn latest_raw_preview(&self) -> Option<VideoFrame> {
        self.raw_preview.lock().ok().and_then(|g| g.clone())
    }
}

pub struct CameraController {
    stop_flag: Arc<AtomicBool>,
    effect_code: Arc<AtomicU8>,
    status: Arc<Mutex<CameraStatus>>,
    frames: LatestFrameSlot,
    recorder_sink: Arc<Mutex<Option<RecorderFrameSink>>>,
    worker: Option<JoinHandle<()>>,
}

impl CameraController {
    pub fn start(initial_effect: EffectKind, simulated: bool) -> Self {
        let stop_flag = Arc::new(AtomicBool::new(false));
        let effect_code = Arc::new(AtomicU8::new(effect_to_u8(initial_effect)));
        let status = Arc::new(Mutex::new(CameraStatus::Starting));
        let frames = LatestFrameSlot::new();
        let recorder_sink = Arc::new(Mutex::new(None));

        let worker = {
            let stop_flag = stop_flag.clone();
            let effect_code = effect_code.clone();
            let status = status.clone();
            let frames = frames.clone();
            let recorder_sink = recorder_sink.clone();
            thread::spawn(move || {
                if simulated {
                    run_simulated_loop(stop_flag, effect_code, status, frames, recorder_sink);
                } else {
                    run_media_foundation_loop(
                        stop_flag,
                        effect_code,
                        status,
                        frames,
                        recorder_sink,
                    );
                }
            })
        };

        Self {
            stop_flag,
            effect_code,
            status,
            frames,
            recorder_sink,
            worker: Some(worker),
        }
    }

    pub fn set_effect(&self, effect: EffectKind) {
        self.effect_code
            .store(effect_to_u8(effect), Ordering::Release);
    }

    pub fn status(&self) -> CameraStatus {
        self.status
            .lock()
            .map(|s| s.clone())
            .unwrap_or(CameraStatus::Starting)
    }

    pub fn frames(&self) -> &LatestFrameSlot {
        &self.frames
    }

    pub fn attach_recorder(&self, sink: Option<RecorderFrameSink>) {
        if let Ok(mut guard) = self.recorder_sink.lock() {
            *guard = sink;
        }
    }

    pub fn stop(&mut self) {
        self.stop_flag.store(true, Ordering::Release);
        self.attach_recorder(None);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }

    pub fn signal_stop(&mut self) {
        self.stop_flag.store(true, Ordering::Release);
        self.attach_recorder(None);
        let _ = self.worker.take();
    }
}

impl Drop for CameraController {
    fn drop(&mut self) {
        self.signal_stop();
    }
}

fn effect_to_u8(effect: EffectKind) -> u8 {
    match effect {
        EffectKind::Original => 0,
        EffectKind::Contrast => 1,
        EffectKind::Halftone => 2,
        EffectKind::Mirror => 3,
        EffectKind::Sepia => 4,
        EffectKind::Thermal => 5,
        EffectKind::XRay => 6,
        EffectKind::Twirl => 7,
        EffectKind::Bulge => 8,
    }
}

fn u8_to_effect(code: u8) -> EffectKind {
    match code {
        1 => EffectKind::Contrast,
        2 => EffectKind::Halftone,
        3 => EffectKind::Mirror,
        4 => EffectKind::Sepia,
        5 => EffectKind::Thermal,
        6 => EffectKind::XRay,
        7 => EffectKind::Twirl,
        8 => EffectKind::Bulge,
        _ => EffectKind::Original,
    }
}

fn set_status(slot: &Arc<Mutex<CameraStatus>>, next: CameraStatus) {
    if let Ok(mut guard) = slot.lock() {
        *guard = next;
    }
}

fn run_simulated_loop(
    stop_flag: Arc<AtomicBool>,
    effect_code: Arc<AtomicU8>,
    status: Arc<Mutex<CameraStatus>>,
    frames: LatestFrameSlot,
    recorder_sink: Arc<Mutex<Option<RecorderFrameSink>>>,
) {
    let format = CameraFormat::default();
    set_status(&status, CameraStatus::Streaming(format));
    let mut index = 0u64;
    let interval = Duration::from_millis(33);
    while !stop_flag.load(Ordering::Acquire) {
        let tick_start = Instant::now();
        let raw = VideoFrame::synthetic_test_pattern(format.width, format.height, index);
        let effect = u8_to_effect(effect_code.load(Ordering::Acquire));
        let processed = apply_effect(&raw, effect);
        if let Ok(guard) = recorder_sink.lock()
            && let Some(sink) = guard.as_ref()
        {
            sink.push_video_frame(&processed);
        }
        let raw_thumb = raw.downscale_to_width(240);
        frames.publish(processed, raw_thumb);
        index = index.wrapping_add(1);
        let elapsed = tick_start.elapsed();
        if elapsed < interval {
            thread::sleep(interval - elapsed);
        }
    }
}

fn run_media_foundation_loop(
    stop_flag: Arc<AtomicBool>,
    effect_code: Arc<AtomicU8>,
    status: Arc<Mutex<CameraStatus>>,
    frames: LatestFrameSlot,
    recorder_sink: Arc<Mutex<Option<RecorderFrameSink>>>,
) {
    let _mf = match MfThreadGuard::init() {
        Ok(guard) => guard,
        Err(err) => {
            set_status(
                &status,
                CameraStatus::Failed(BoothError::CameraUnavailable(err.to_string())),
            );
            return;
        }
    };

    let (reader, mut format, mut stride) = match open_default_camera_reader() {
        Ok(opened) => opened,
        Err(err) => {
            set_status(&status, CameraStatus::Failed(err));
            return;
        }
    };

    set_status(&status, CameraStatus::Streaming(format));

    let video_stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
    let mut consecutive_empty = 0u32;
    let mut frame_counter = 0u64;

    while !stop_flag.load(Ordering::Acquire) {
        let mut flags = 0u32;
        let mut timestamp = 0i64;
        let mut sample = None;

        let read_res = unsafe {
            reader.ReadSample(
                video_stream,
                0,
                None,
                Some(&mut flags),
                Some(&mut timestamp),
                Some(&mut sample),
            )
        };

        if let Err(err) = read_res {
            let booth_err = classify_camera_hresult(err.code(), &err.message());
            set_status(&status, CameraStatus::Failed(booth_err));
            return;
        }

        if (flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32) != 0 {
            unsafe {
                if let Ok(active) = reader.GetCurrentMediaType(video_stream) {
                    if let Ok(packed_size) = active.GetUINT64(&MF_MT_FRAME_SIZE) {
                        let (w, h) = unpack_u64(packed_size);
                        if w > 0 && h > 0 {
                            format.width = w;
                            format.height = h;
                            set_status(&status, CameraStatus::Streaming(format));
                        }
                    }
                    if let Ok(s) = active.GetUINT32(&MF_MT_DEFAULT_STRIDE) {
                        stride = s as i32;
                    }
                }
            }
        }

        if (flags & (MF_SOURCE_READERF_ERROR.0 as u32 | MF_SOURCE_READERF_ENDOFSTREAM.0 as u32))
            != 0
        {
            set_status(
                &status,
                CameraStatus::Failed(BoothError::CameraDisconnected),
            );
            return;
        }

        let Some(sample) = sample else {
            consecutive_empty += 1;
            if consecutive_empty > 150 {
                set_status(
                    &status,
                    CameraStatus::Failed(BoothError::CameraDisconnected),
                );
                return;
            }
            thread::sleep(Duration::from_millis(5));
            continue;
        };
        consecutive_empty = 0;

        if let Some(raw) =
            extract_bgra_frame(&sample, format.width, format.height, stride, timestamp)
        {
            let effect = u8_to_effect(effect_code.load(Ordering::Acquire));
            let processed = apply_effect(&raw, effect);
            if let Ok(guard) = recorder_sink.lock()
                && let Some(sink) = guard.as_ref()
            {
                sink.push_video_frame(&processed);
            }
            let raw_thumb = if frame_counter.is_multiple_of(2) {
                raw.downscale_to_width(240)
            } else if let Some(prev) = frames.latest_raw_preview() {
                prev
            } else {
                raw.downscale_to_width(240)
            };
            frames.publish(processed, raw_thumb);
            frame_counter = frame_counter.wrapping_add(1);
        }
    }
}

pub fn probe_camera_device_count() -> Result<u32, BoothError> {
    let _mf = MfThreadGuard::init().map_err(|e| BoothError::CameraUnavailable(e.to_string()))?;
    unsafe {
        let mut attrs: Option<IMFAttributes> = None;
        MFCreateAttributes(&mut attrs, 1)
            .map_err(|e| classify_camera_hresult(e.code(), &e.message()))?;
        let attrs =
            attrs.ok_or_else(|| BoothError::CameraUnavailable("missing attributes".into()))?;
        attrs
            .SetGUID(
                &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
                &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
            )
            .map_err(|e| classify_camera_hresult(e.code(), &e.message()))?;

        let mut raw_devices: *mut Option<IMFActivate> = std::ptr::null_mut();
        let mut count = 0u32;
        MFEnumDeviceSources(&attrs, &mut raw_devices, &mut count)
            .map_err(|e| classify_camera_hresult(e.code(), &e.message()))?;

        if !raw_devices.is_null() {
            let slice = std::slice::from_raw_parts_mut(raw_devices, count as usize);
            for slot in slice.iter_mut() {
                let _ = slot.take();
            }
            CoTaskMemFree(Some(raw_devices as *const _));
        }
        Ok(count)
    }
}

fn open_default_camera_reader() -> Result<(IMFSourceReader, CameraFormat, i32), BoothError> {
    unsafe {
        let mut attrs: Option<IMFAttributes> = None;
        MFCreateAttributes(&mut attrs, 1)
            .map_err(|e| classify_camera_hresult(e.code(), &e.message()))?;
        let attrs =
            attrs.ok_or_else(|| BoothError::CameraUnavailable("missing attributes".into()))?;
        attrs
            .SetGUID(
                &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
                &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
            )
            .map_err(|e| classify_camera_hresult(e.code(), &e.message()))?;

        let mut raw_devices: *mut Option<IMFActivate> = std::ptr::null_mut();
        let mut count = 0u32;
        MFEnumDeviceSources(&attrs, &mut raw_devices, &mut count)
            .map_err(|e| classify_camera_hresult(e.code(), &e.message()))?;

        if count == 0 || raw_devices.is_null() {
            if !raw_devices.is_null() {
                CoTaskMemFree(Some(raw_devices as *const _));
            }
            return Err(BoothError::CameraUnavailable(
                "No video capture device found".to_string(),
            ));
        }

        let mut activated_source: Option<IMFMediaSource> = None;
        let mut last_err: Option<BoothError> = None;
        let slice = std::slice::from_raw_parts_mut(raw_devices, count as usize);
        for slot in slice.iter_mut() {
            if let Some(activate) = slot.take()
                && activated_source.is_none()
            {
                match activate.ActivateObject::<IMFMediaSource>() {
                    Ok(source) => activated_source = Some(source),
                    Err(e) => last_err = Some(classify_camera_hresult(e.code(), &e.message())),
                }
            }
        }
        CoTaskMemFree(Some(raw_devices as *const _));

        let source = match activated_source {
            Some(s) => s,
            None => {
                return Err(last_err.unwrap_or_else(|| {
                    BoothError::CameraUnavailable("Could not activate camera".to_string())
                }));
            }
        };

        let mut reader_attrs: Option<IMFAttributes> = None;
        MFCreateAttributes(&mut reader_attrs, 2)
            .map_err(|e| classify_camera_hresult(e.code(), &e.message()))?;
        let reader_attrs = reader_attrs
            .ok_or_else(|| BoothError::CameraUnavailable("missing reader attrs".into()))?;
        let _ = reader_attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1);
        let _ = reader_attrs.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1);

        let reader = MFCreateSourceReaderFromMediaSource(&source, &reader_attrs)
            .map_err(|e| classify_camera_hresult(e.code(), &e.message()))?;

        let chosen = negotiate_best_native_format(&reader);
        let video_stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;

        let target_type: IMFMediaType =
            MFCreateMediaType().map_err(|e| classify_camera_hresult(e.code(), &e.message()))?;
        target_type
            .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
            .map_err(|e| classify_camera_hresult(e.code(), &e.message()))?;
        target_type
            .SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)
            .map_err(|e| classify_camera_hresult(e.code(), &e.message()))?;
        if let Some(fmt) = chosen {
            let _ = target_type.SetUINT64(&MF_MT_FRAME_SIZE, pack_u64(fmt.width, fmt.height));
            let _ = target_type.SetUINT64(&MF_MT_FRAME_RATE, pack_u64(fmt.fps_num, fmt.fps_den));
        }

        if reader
            .SetCurrentMediaType(video_stream, None, &target_type)
            .is_err()
        {
            let fallback: IMFMediaType =
                MFCreateMediaType().map_err(|e| classify_camera_hresult(e.code(), &e.message()))?;
            fallback
                .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
                .map_err(|e| classify_camera_hresult(e.code(), &e.message()))?;
            fallback
                .SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)
                .map_err(|e| classify_camera_hresult(e.code(), &e.message()))?;
            reader
                .SetCurrentMediaType(video_stream, None, &fallback)
                .map_err(|e| classify_camera_hresult(e.code(), &e.message()))?;
        }

        let active = reader
            .GetCurrentMediaType(video_stream)
            .map_err(|e| classify_camera_hresult(e.code(), &e.message()))?;
        let packed_size = active
            .GetUINT64(&MF_MT_FRAME_SIZE)
            .map_err(|e| classify_camera_hresult(e.code(), &e.message()))?;
        let (width, height) = unpack_u64(packed_size);
        let (fps_num, fps_den) = active
            .GetUINT64(&MF_MT_FRAME_RATE)
            .map(unpack_u64)
            .unwrap_or((30, 1));
        let stride = active
            .GetUINT32(&MF_MT_DEFAULT_STRIDE)
            .map(|v| v as i32)
            .unwrap_or((width * 4) as i32);

        Ok((
            reader,
            CameraFormat {
                width,
                height,
                fps_num: fps_num.max(1),
                fps_den: fps_den.max(1),
            },
            stride,
        ))
    }
}

unsafe fn negotiate_best_native_format(reader: &IMFSourceReader) -> Option<CameraFormat> {
    let stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
    let mut best: Option<(i64, CameraFormat)> = None;
    let mut idx = 0u32;

    while let Ok(media_type) = unsafe { reader.GetNativeMediaType(stream, idx) } {
        idx += 1;
        if let Ok(packed_size) = unsafe { media_type.GetUINT64(&MF_MT_FRAME_SIZE) } {
            let (w, h) = unpack_u64(packed_size);
            if w == 0 || h == 0 {
                continue;
            }
            let (fps_num, fps_den) = unsafe { media_type.GetUINT64(&MF_MT_FRAME_RATE) }
                .map(unpack_u64)
                .unwrap_or((30, 1));
            let fps = if fps_den > 0 {
                fps_num as f64 / fps_den as f64
            } else {
                30.0
            };

            let res_penalty = ((w as i64 - 1280).abs() + (h as i64 - 720).abs()) * 10;
            let fps_penalty = ((fps - 30.0).abs() * 50.0) as i64;
            let over_penalty = if w > 1920 || h > 1080 { 50_000 } else { 0 };
            let score = -(res_penalty + fps_penalty + over_penalty);

            let fmt = CameraFormat {
                width: w,
                height: h,
                fps_num: fps_num.max(1),
                fps_den: fps_den.max(1),
            };
            if best.map(|(s, _)| score > s).unwrap_or(true) {
                best = Some((score, fmt));
            }
        }
    }

    best.map(|(_, fmt)| fmt)
}

pub fn extract_bgra_frame(
    sample: &windows::Win32::Media::MediaFoundation::IMFSample,
    width: u32,
    height: u32,
    stride: i32,
    timestamp_100ns: i64,
) -> Option<VideoFrame> {
    unsafe {
        let buffer = sample.ConvertToContiguousBuffer().ok()?;
        let mut ptr: *mut u8 = std::ptr::null_mut();
        let mut current_len = 0u32;
        buffer.Lock(&mut ptr, None, Some(&mut current_len)).ok()?;

        let row_bytes = (width as usize) * 4;
        let abs_stride = stride.unsigned_abs() as usize;
        let effective_stride = if abs_stride >= row_bytes {
            abs_stride
        } else {
            row_bytes
        };
        let required = effective_stride.saturating_mul(height as usize);
        let result = if !ptr.is_null() && (current_len as usize) >= required {
            let src = std::slice::from_raw_parts(ptr, current_len as usize);
            let mut bgra = vec![0u8; row_bytes * (height as usize)];
            let bottom_up = stride < 0;
            for y in 0..(height as usize) {
                let src_y = if bottom_up {
                    (height as usize - 1) - y
                } else {
                    y
                };
                let s_off = src_y * effective_stride;
                let d_off = y * row_bytes;
                bgra[d_off..d_off + row_bytes].copy_from_slice(&src[s_off..s_off + row_bytes]);
                for px in bgra[d_off..d_off + row_bytes].as_chunks_mut::<4>().0 {
                    px[3] = 255;
                }
            }
            Some(VideoFrame {
                width,
                height,
                bgra,
                timestamp_100ns,
            })
        } else {
            None
        };

        let _ = buffer.Unlock();
        result
    }
}
