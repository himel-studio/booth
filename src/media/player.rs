use crate::frame::VideoFrame;
use crate::media::audio_out::WaveAudioOutput;
use crate::media::camera::extract_bgra_frame;
use crate::media::{MfThreadGuard, unpack_u64};
use anyhow::{Result, anyhow};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use windows::Win32::Media::MediaFoundation::{
    IMFAttributes, IMFSourceReader, MF_MT_AUDIO_AVG_BYTES_PER_SECOND, MF_MT_AUDIO_BITS_PER_SAMPLE,
    MF_MT_AUDIO_BLOCK_ALIGNMENT, MF_MT_AUDIO_NUM_CHANNELS, MF_MT_AUDIO_SAMPLES_PER_SECOND,
    MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_SIZE, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE, MF_PD_DURATION,
    MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, MF_SOURCE_READER_ALL_STREAMS,
    MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, MF_SOURCE_READER_FIRST_AUDIO_STREAM,
    MF_SOURCE_READER_FIRST_VIDEO_STREAM, MF_SOURCE_READER_MEDIASOURCE,
    MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED, MF_SOURCE_READERF_ENDOFSTREAM,
    MF_SOURCE_READERF_ERROR, MFAudioFormat_PCM, MFCreateAttributes, MFCreateMediaType,
    MFCreateSourceReaderFromURL, MFMediaType_Audio, MFMediaType_Video, MFVideoFormat_RGB32,
};
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::core::{GUID, PCWSTR};

struct OpenedMp4 {
    reader: IMFSourceReader,
    video_stream_index: u32,
    audio_stream_index: Option<u32>,
    width: u32,
    height: u32,
    stride: i32,
    duration_ms: u64,
}

#[derive(Debug, Clone)]
pub struct Mp4Probe {
    pub width: u32,
    pub height: u32,
    pub duration_ms: u64,
    pub video_frames: u64,
    pub audio_bytes: u64,
    pub first_frame: Option<VideoFrame>,
}

pub fn probe_mp4(path: &Path) -> Result<Mp4Probe> {
    let _mf = MfThreadGuard::init()?;
    let mut opened = open_mp4_reader(path)?;
    let mut video_frames = 0u64;
    let mut audio_bytes = 0u64;
    let mut last_ts_ms = 0u64;
    let mut first_frame: Option<VideoFrame> = None;
    let mut video_eof = false;
    let mut audio_eof = opened.audio_stream_index.is_none();

    while !(video_eof && audio_eof) {
        let mut actual_stream = 0u32;
        let mut flags = 0u32;
        let mut timestamp = 0i64;
        let mut sample = None;
        let res = unsafe {
            opened.reader.ReadSample(
                MF_SOURCE_READER_ALL_STREAMS.0 as u32,
                0,
                Some(&mut actual_stream),
                Some(&mut flags),
                Some(&mut timestamp),
                Some(&mut sample),
            )
        };
        if res.is_err() || (flags & MF_SOURCE_READERF_ERROR.0 as u32) != 0 {
            break;
        }
        if (flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32) != 0
            && actual_stream == opened.video_stream_index
        {
            refresh_video_geometry(&mut opened);
        }
        if (flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32) != 0 {
            if actual_stream == opened.video_stream_index {
                video_eof = true;
            } else if Some(actual_stream) == opened.audio_stream_index {
                audio_eof = true;
            } else {
                break;
            }
            continue;
        }
        if let Some(sample) = sample {
            if timestamp > 0 {
                last_ts_ms = last_ts_ms.max((timestamp / 10_000) as u64);
            }
            if actual_stream == opened.video_stream_index {
                if let Some(frame) = extract_bgra_frame(
                    &sample,
                    opened.width,
                    opened.height,
                    opened.stride,
                    timestamp,
                ) {
                    if first_frame.is_none() {
                        first_frame = Some(frame);
                    }
                    video_frames += 1;
                }
            } else if Some(actual_stream) == opened.audio_stream_index {
                unsafe {
                    if let Ok(buf) = sample.ConvertToContiguousBuffer()
                        && let Ok(len) = buf.GetCurrentLength()
                    {
                        audio_bytes += len as u64;
                    }
                }
            }
        }
    }

    Ok(Mp4Probe {
        width: opened.width,
        height: opened.height,
        duration_ms: opened.duration_ms.max(last_ts_ms),
        video_frames,
        audio_bytes,
        first_frame,
    })
}

pub struct VideoPlayer {
    playing: Arc<AtomicBool>,
    stop_flag: Arc<AtomicBool>,
    restart_flag: Arc<AtomicBool>,
    position_ms: Arc<AtomicU64>,
    duration_ms: Arc<AtomicU64>,
    frame_seq: Arc<AtomicU64>,
    current_frame: Arc<Mutex<Option<VideoFrame>>>,
    worker: Option<JoinHandle<()>>,
}

impl VideoPlayer {
    pub fn open(path: PathBuf, fallback_duration_ms: u64) -> Self {
        let playing = Arc::new(AtomicBool::new(true));
        let stop_flag = Arc::new(AtomicBool::new(false));
        let restart_flag = Arc::new(AtomicBool::new(false));
        let position_ms = Arc::new(AtomicU64::new(0));
        let duration_ms = Arc::new(AtomicU64::new(fallback_duration_ms));
        let frame_seq = Arc::new(AtomicU64::new(0));
        let current_frame = Arc::new(Mutex::new(None));

        let worker = {
            let playing = playing.clone();
            let stop_flag = stop_flag.clone();
            let restart_flag = restart_flag.clone();
            let position_ms = position_ms.clone();
            let duration_ms = duration_ms.clone();
            let frame_seq = frame_seq.clone();
            let current_frame = current_frame.clone();
            thread::spawn(move || {
                run_playback_loop(
                    &path,
                    playing,
                    stop_flag,
                    restart_flag,
                    position_ms,
                    duration_ms,
                    frame_seq,
                    current_frame,
                );
            })
        };

        Self {
            playing,
            stop_flag,
            restart_flag,
            position_ms,
            duration_ms,
            frame_seq,
            current_frame,
            worker: Some(worker),
        }
    }

    pub fn is_playing(&self) -> bool {
        self.playing.load(Ordering::Acquire)
    }

    pub fn toggle_play(&self) {
        let was_playing = self.playing.load(Ordering::Acquire);
        if !was_playing {
            let pos = self.position_ms.load(Ordering::Acquire);
            let dur = self.duration_ms.load(Ordering::Acquire);
            if dur > 0 && pos + 80 >= dur {
                self.restart_flag.store(true, Ordering::Release);
            }
            self.playing.store(true, Ordering::Release);
        } else {
            self.playing.store(false, Ordering::Release);
        }
    }

    pub fn position_ms(&self) -> u64 {
        self.position_ms.load(Ordering::Acquire)
    }

    pub fn duration_ms(&self) -> u64 {
        self.duration_ms.load(Ordering::Acquire)
    }

    pub fn frame_sequence(&self) -> u64 {
        self.frame_seq.load(Ordering::Acquire)
    }

    pub fn current_frame(&self) -> Option<VideoFrame> {
        self.current_frame.lock().ok().and_then(|g| g.clone())
    }

    pub fn stop(&mut self) {
        self.stop_flag.store(true, Ordering::Release);
        self.playing.store(false, Ordering::Release);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for VideoPlayer {
    fn drop(&mut self) {
        self.stop();
    }
}

#[allow(clippy::too_many_arguments)]
fn run_playback_loop(
    path: &Path,
    playing: Arc<AtomicBool>,
    stop_flag: Arc<AtomicBool>,
    restart_flag: Arc<AtomicBool>,
    position_ms: Arc<AtomicU64>,
    duration_ms: Arc<AtomicU64>,
    frame_seq: Arc<AtomicU64>,
    current_frame: Arc<Mutex<Option<VideoFrame>>>,
) {
    let Ok(_mf) = MfThreadGuard::init() else {
        return;
    };
    let Ok(mut opened) = open_mp4_reader(path) else {
        return;
    };
    if opened.duration_ms > 0 {
        duration_ms.store(opened.duration_ms, Ordering::Release);
    }

    let mut audio_out = if opened.audio_stream_index.is_some() {
        WaveAudioOutput::open(48_000, 2, 16).ok()
    } else {
        None
    };

    let mut clock_origin = Instant::now();
    let mut base_media_ms = 0u64;
    let mut was_playing = true;
    let mut video_eof = false;
    let mut audio_eof = opened.audio_stream_index.is_none();

    while !stop_flag.load(Ordering::Acquire) {
        if restart_flag.swap(false, Ordering::AcqRel) {
            if let Some(audio) = audio_out.as_mut() {
                audio.reset();
            }
            let zero = PROPVARIANT::from(0i64);
            let _ = unsafe { opened.reader.SetCurrentPosition(&GUID::zeroed(), &zero) };
            position_ms.store(0, Ordering::Release);
            base_media_ms = 0;
            clock_origin = Instant::now();
            video_eof = false;
            audio_eof = opened.audio_stream_index.is_none();
        }

        let is_playing = playing.load(Ordering::Acquire);
        if !is_playing {
            if was_playing {
                if let Some(audio) = audio_out.as_mut() {
                    audio.reset();
                }
                base_media_ms = position_ms.load(Ordering::Acquire);
                was_playing = false;
            }
            thread::sleep(Duration::from_millis(16));
            continue;
        }

        if !was_playing {
            clock_origin = Instant::now();
            was_playing = true;
        }

        if video_eof && audio_eof {
            let dur = duration_ms.load(Ordering::Acquire);
            if dur > 0 {
                position_ms.store(dur, Ordering::Release);
            }
            playing.store(false, Ordering::Release);
            was_playing = false;
            thread::sleep(Duration::from_millis(16));
            continue;
        }

        let mut actual_stream = 0u32;
        let mut flags = 0u32;
        let mut timestamp = 0i64;
        let mut sample = None;
        let read_res = unsafe {
            opened.reader.ReadSample(
                MF_SOURCE_READER_ALL_STREAMS.0 as u32,
                0,
                Some(&mut actual_stream),
                Some(&mut flags),
                Some(&mut timestamp),
                Some(&mut sample),
            )
        };
        if read_res.is_err() || (flags & MF_SOURCE_READERF_ERROR.0 as u32) != 0 {
            video_eof = true;
            audio_eof = true;
            continue;
        }
        if (flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32) != 0
            && actual_stream == opened.video_stream_index
        {
            refresh_video_geometry(&mut opened);
        }
        if (flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32) != 0 {
            if actual_stream == opened.video_stream_index {
                video_eof = true;
            } else if Some(actual_stream) == opened.audio_stream_index {
                audio_eof = true;
            } else {
                video_eof = true;
                audio_eof = true;
            }
            continue;
        }

        let Some(sample) = sample else {
            continue;
        };

        if actual_stream == opened.video_stream_index {
            let sample_ms = (timestamp.max(0) / 10_000) as u64;
            let elapsed_ms = base_media_ms + (clock_origin.elapsed().as_millis() as u64);
            if sample_ms > elapsed_ms {
                let wait = (sample_ms - elapsed_ms).min(100);
                let wake_at = Instant::now() + Duration::from_millis(wait);
                while Instant::now() < wake_at
                    && playing.load(Ordering::Acquire)
                    && !stop_flag.load(Ordering::Acquire)
                {
                    thread::sleep(Duration::from_millis(4));
                }
            }

            if let Some(frame) = extract_bgra_frame(
                &sample,
                opened.width,
                opened.height,
                opened.stride,
                timestamp,
            ) {
                if let Ok(mut guard) = current_frame.lock() {
                    *guard = Some(frame);
                }
                position_ms.store(sample_ms, Ordering::Release);
                frame_seq.fetch_add(1, Ordering::Release);
            }
        } else if Some(actual_stream) == opened.audio_stream_index
            && let Some(audio) = audio_out.as_mut()
        {
            unsafe {
                if let Ok(buf) = sample.ConvertToContiguousBuffer() {
                    let mut ptr: *mut u8 = std::ptr::null_mut();
                    let mut len = 0u32;
                    if buf.Lock(&mut ptr, None, Some(&mut len)).is_ok() {
                        if !ptr.is_null() && len > 0 {
                            let pcm = std::slice::from_raw_parts(ptr, len as usize).to_vec();
                            audio.write_pcm(pcm);
                        }
                        let _ = buf.Unlock();
                    }
                }
            }
        }
    }
}

fn refresh_video_geometry(opened: &mut OpenedMp4) {
    unsafe {
        if let Ok(mt) = opened.reader.GetCurrentMediaType(opened.video_stream_index) {
            if let Ok(packed) = mt.GetUINT64(&MF_MT_FRAME_SIZE) {
                let (w, h) = unpack_u64(packed);
                if w > 0 && h > 0 {
                    opened.width = w;
                    opened.height = h;
                }
            }
            if let Ok(raw_stride) = mt.GetUINT32(&MF_MT_DEFAULT_STRIDE) {
                opened.stride = raw_stride as i32;
            }
        }
    }
}

fn open_mp4_reader(path: &Path) -> Result<OpenedMp4> {
    unsafe {
        let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
        wide.push(0);

        let mut attrs: Option<IMFAttributes> = None;
        MFCreateAttributes(&mut attrs, 2)?;
        let attrs = attrs.ok_or_else(|| anyhow!("missing reader attributes"))?;
        let _ = attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1);
        let _ = attrs.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1);

        let reader = MFCreateSourceReaderFromURL(PCWSTR(wide.as_ptr()), &attrs)?;

        let mut video_stream_index: Option<u32> = None;
        let mut audio_stream_index: Option<u32> = None;
        for idx in 0..8u32 {
            let Ok(mt) = reader.GetNativeMediaType(idx, 0) else {
                break;
            };
            if let Ok(major) = mt.GetGUID(&MF_MT_MAJOR_TYPE) {
                if major == MFMediaType_Video && video_stream_index.is_none() {
                    video_stream_index = Some(idx);
                } else if major == MFMediaType_Audio && audio_stream_index.is_none() {
                    audio_stream_index = Some(idx);
                }
            }
        }

        let video_idx = video_stream_index.unwrap_or(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32);
        let video_type = MFCreateMediaType()?;
        video_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        video_type.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
        reader.SetCurrentMediaType(video_idx, None, &video_type)?;

        let current_video = reader.GetCurrentMediaType(video_idx)?;
        let (width, height) = unpack_u64(current_video.GetUINT64(&MF_MT_FRAME_SIZE)?);
        let stride = current_video
            .GetUINT32(&MF_MT_DEFAULT_STRIDE)
            .map(|v| v as i32)
            .unwrap_or((width * 4) as i32);

        let audio_idx = audio_stream_index.and_then(|idx| {
            let audio_type = MFCreateMediaType().ok()?;
            audio_type
                .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)
                .ok()?;
            audio_type
                .SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)
                .ok()?;
            audio_type.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2).ok()?;
            audio_type
                .SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, 48_000)
                .ok()?;
            audio_type
                .SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)
                .ok()?;
            audio_type.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 4).ok()?;
            audio_type
                .SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 192_000)
                .ok()?;
            reader.SetCurrentMediaType(idx, None, &audio_type).ok()?;
            Some(idx)
        });
        let _ = MF_SOURCE_READER_FIRST_AUDIO_STREAM;

        let duration_ms = reader
            .GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)
            .ok()
            .and_then(|prop| {
                i64::try_from(&prop)
                    .ok()
                    .or_else(|| u64::try_from(&prop).ok().map(|v| v as i64))
            })
            .map(|v| (v.max(0) / 10_000) as u64)
            .unwrap_or(0);

        Ok(OpenedMp4 {
            reader,
            video_stream_index: video_idx,
            audio_stream_index: audio_idx,
            width,
            height,
            stride,
            duration_ms,
        })
    }
}
