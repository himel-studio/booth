use crate::frame::VideoFrame;
use crate::media::{MfThreadGuard, pack_u64};
use crate::model::{BoothError, CaptureEntry, CaptureMetadata, CaptureMode, EffectKind};
use crate::storage::{CaptureStore, StagedCapture};
use anyhow::{Result, anyhow};
use chrono::Utc;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use windows::Win32::Media::MediaFoundation::{
    IMFActivate, IMFAttributes, IMFMediaSource, IMFMediaType, IMFSinkWriter, IMFSourceReader,
    MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE, MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_AUDCAP_GUID,
    MF_MT_AUDIO_AVG_BYTES_PER_SECOND, MF_MT_AUDIO_BITS_PER_SAMPLE, MF_MT_AUDIO_BLOCK_ALIGNMENT,
    MF_MT_AUDIO_NUM_CHANNELS, MF_MT_AUDIO_SAMPLES_PER_SECOND, MF_MT_AVG_BITRATE,
    MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE, MF_MT_INTERLACE_MODE,
    MF_MT_MAJOR_TYPE, MF_MT_PIXEL_ASPECT_RATIO, MF_MT_SUBTYPE,
    MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, MF_SOURCE_READER_FIRST_AUDIO_STREAM,
    MF_SOURCE_READERF_ENDOFSTREAM, MF_SOURCE_READERF_ERROR, MFAudioFormat_AAC, MFAudioFormat_PCM,
    MFCreateAttributes, MFCreateMediaType, MFCreateMemoryBuffer, MFCreateSample,
    MFCreateSinkWriterFromURL, MFCreateSourceReaderFromMediaSource, MFEnumDeviceSources,
    MFMediaType_Audio, MFMediaType_Video, MFVideoFormat_H264, MFVideoFormat_RGB32,
    MFVideoInterlace_Progressive,
};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::core::PCWSTR;

const AUDIO_SAMPLE_RATE: u32 = 48_000;
const AUDIO_CHANNELS: u32 = 2;
const AUDIO_BITS_PER_SAMPLE: u32 = 16;
const VIDEO_BITRATE: u32 = 4_000_000;

enum WriterMessage {
    Video {
        bgra: Vec<u8>,
        timestamp_100ns: i64,
    },
    Audio {
        pcm: Vec<u8>,
        timestamp_100ns: i64,
        duration_100ns: i64,
    },
    Finish,
}

#[derive(Clone)]
pub struct RecorderFrameSink {
    tx: SyncSender<WriterMessage>,
    origin: Instant,
    active: Arc<AtomicBool>,
    first_frame: Arc<Mutex<Option<VideoFrame>>>,
}

impl RecorderFrameSink {
    pub fn push_video_frame(&self, frame: &VideoFrame) {
        if !self.active.load(Ordering::Acquire) {
            return;
        }
        if let Ok(mut guard) = self.first_frame.lock()
            && guard.is_none()
        {
            *guard = Some(frame.clone());
        }
        let ts = duration_to_100ns(self.origin.elapsed());
        let _ = self.tx.try_send(WriterMessage::Video {
            bgra: frame.bgra.clone(),
            timestamp_100ns: ts,
        });
    }

    pub fn push_audio_pcm(&self, pcm: Vec<u8>, timestamp_100ns: i64, duration_100ns: i64) {
        if !self.active.load(Ordering::Acquire) {
            return;
        }
        let _ = self.tx.try_send(WriterMessage::Audio {
            pcm,
            timestamp_100ns,
            duration_100ns,
        });
    }
}

pub struct ActiveRecording {
    sink: RecorderFrameSink,
    origin: Instant,
    stop_audio: Arc<AtomicBool>,
    audio_thread: Option<JoinHandle<()>>,
    writer_thread: Option<JoinHandle<Result<u64>>>,
    staged: Option<StagedCapture>,
    store: CaptureStore,
    effect: EffectKind,
    width: u32,
    height: u32,
    frames_written: Arc<AtomicU64>,
    finalized: bool,
}

impl ActiveRecording {
    pub fn start(
        store: CaptureStore,
        width: u32,
        height: u32,
        fps: u32,
        effect: EffectKind,
        use_real_microphone: bool,
    ) -> std::result::Result<Self, BoothError> {
        if use_real_microphone {
            check_microphone_access()?;
        }

        let created_at = Utc::now();
        let staged = store.begin_staged(CaptureMode::Video, created_at)?;
        let mp4_path = staged.media_path.clone();

        let (tx, rx) = mpsc::sync_channel::<WriterMessage>(64);
        let origin = Instant::now();
        let active = Arc::new(AtomicBool::new(true));
        let stop_audio = Arc::new(AtomicBool::new(false));
        let first_frame = Arc::new(Mutex::new(None));
        let frames_written = Arc::new(AtomicU64::new(0));

        let (init_tx, init_rx) = mpsc::channel::<std::result::Result<(), BoothError>>();
        let writer_frames = frames_written.clone();
        let writer_thread = thread::spawn(move || {
            run_sink_writer_thread(
                &mp4_path,
                width,
                height,
                fps.max(1),
                rx,
                init_tx,
                writer_frames,
            )
        });

        match init_rx.recv() {
            Ok(Ok(())) => {}
            Ok(Err(err)) => {
                store.abort_staged(staged);
                let _ = writer_thread.join();
                return Err(err);
            }
            Err(_) => {
                store.abort_staged(staged);
                let _ = writer_thread.join();
                return Err(BoothError::CaptureFailed(
                    "Video encoder failed to initialize".to_string(),
                ));
            }
        }

        let sink = RecorderFrameSink {
            tx,
            origin,
            active,
            first_frame,
        };

        let audio_thread = if use_real_microphone {
            let audio_sink = sink.clone();
            let stop_flag = stop_audio.clone();
            let (mic_tx, mic_rx) = mpsc::channel::<std::result::Result<(), BoothError>>();
            let handle = thread::spawn(move || {
                run_microphone_capture_thread(audio_sink, origin, stop_flag, mic_tx);
            });
            match mic_rx.recv() {
                Ok(Ok(())) => Some(handle),
                Ok(Err(err)) => {
                    sink.active.store(false, Ordering::Release);
                    stop_audio.store(true, Ordering::Release);
                    let _ = sink.tx.send(WriterMessage::Finish);
                    let _ = handle.join();
                    let _ = writer_thread.join();
                    store.abort_staged(staged);
                    return Err(err);
                }
                Err(_) => {
                    sink.active.store(false, Ordering::Release);
                    stop_audio.store(true, Ordering::Release);
                    let _ = sink.tx.send(WriterMessage::Finish);
                    let _ = handle.join();
                    let _ = writer_thread.join();
                    store.abort_staged(staged);
                    return Err(BoothError::MicrophoneBlocked);
                }
            }
        } else {
            None
        };

        Ok(Self {
            sink,
            origin,
            stop_audio,
            audio_thread,
            writer_thread: Some(writer_thread),
            staged: Some(staged),
            store,
            effect,
            width,
            height,
            frames_written,
            finalized: false,
        })
    }

    pub fn sink(&self) -> RecorderFrameSink {
        self.sink.clone()
    }

    pub fn elapsed_ms(&self) -> u64 {
        self.origin.elapsed().as_millis() as u64
    }

    pub fn finalize(mut self) -> std::result::Result<CaptureEntry, BoothError> {
        self.finalized = true;
        let elapsed_ms = self.elapsed_ms().max(100);
        self.sink.active.store(false, Ordering::Release);
        self.stop_audio.store(true, Ordering::Release);

        if let Some(handle) = self.audio_thread.take() {
            let _ = handle.join();
        }
        let _ = self.sink.tx.send(WriterMessage::Finish);

        let writer_result = self
            .writer_thread
            .take()
            .map(|h| h.join())
            .transpose()
            .map_err(|_| BoothError::CaptureFailed("Video writer thread panicked".to_string()))?;

        let staged = self
            .staged
            .take()
            .ok_or_else(|| BoothError::CaptureFailed("Missing staged capture".to_string()))?;

        match writer_result {
            Some(Ok(_written)) if self.frames_written.load(Ordering::Acquire) > 0 => {
                let thumb_frame = self
                    .sink
                    .first_frame
                    .lock()
                    .ok()
                    .and_then(|g| g.clone())
                    .unwrap_or_else(|| {
                        VideoFrame::new_solid(self.width, self.height, 0x12, 0x11, 0x10, 255)
                    });
                if let Err(err) = CaptureStore::write_thumbnail(&staged.thumb_path, &thumb_frame) {
                    self.store.abort_staged(staged);
                    return Err(BoothError::CaptureFailed(format!(
                        "Failed to write video thumbnail: {err}"
                    )));
                }
                let metadata = CaptureMetadata {
                    id: staged.id.clone(),
                    mode: CaptureMode::Video,
                    effect: self.effect,
                    created_at: Utc::now(),
                    duration_ms: Some(elapsed_ms),
                    width: self.width,
                    height: self.height,
                };
                self.store.commit_staged(staged, metadata)
            }
            Some(Ok(_)) => {
                self.store.abort_staged(staged);
                Err(BoothError::CaptureFailed(
                    "No video frames were captured".to_string(),
                ))
            }
            Some(Err(err)) => {
                self.store.abort_staged(staged);
                Err(BoothError::CaptureFailed(format!(
                    "Failed to finalize MP4: {err}"
                )))
            }
            None => {
                self.store.abort_staged(staged);
                Err(BoothError::CaptureFailed(
                    "Video writer exited unexpectedly".to_string(),
                ))
            }
        }
    }

    pub fn abort(mut self) {
        self.finalized = true;
        self.sink.active.store(false, Ordering::Release);
        self.stop_audio.store(true, Ordering::Release);
        let _ = self.sink.tx.send(WriterMessage::Finish);
        if let Some(handle) = self.audio_thread.take() {
            let _ = handle.join();
        }
        if let Some(handle) = self.writer_thread.take() {
            let _ = handle.join();
        }
        if let Some(staged) = self.staged.take() {
            self.store.abort_staged(staged);
        }
    }
}

impl Drop for ActiveRecording {
    fn drop(&mut self) {
        if !self.finalized {
            self.sink.active.store(false, Ordering::Release);
            self.stop_audio.store(true, Ordering::Release);
            let _ = self.sink.tx.send(WriterMessage::Finish);
            if let Some(handle) = self.audio_thread.take() {
                let _ = handle.join();
            }
            if let Some(handle) = self.writer_thread.take() {
                let _ = handle.join();
            }
            if let Some(staged) = self.staged.take() {
                self.store.abort_staged(staged);
            }
        }
    }
}

pub fn check_microphone_access() -> std::result::Result<(), BoothError> {
    let _mf = MfThreadGuard::init().map_err(|_| BoothError::MicrophoneBlocked)?;
    let _reader = open_default_microphone_reader()?;
    Ok(())
}

fn open_default_microphone_reader() -> std::result::Result<IMFSourceReader, BoothError> {
    unsafe {
        let mut attrs: Option<IMFAttributes> = None;
        MFCreateAttributes(&mut attrs, 1).map_err(|_| BoothError::MicrophoneBlocked)?;
        let attrs = attrs.ok_or(BoothError::MicrophoneBlocked)?;
        attrs
            .SetGUID(
                &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
                &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_AUDCAP_GUID,
            )
            .map_err(|_| BoothError::MicrophoneBlocked)?;

        let mut raw_devices: *mut Option<IMFActivate> = std::ptr::null_mut();
        let mut count = 0u32;
        MFEnumDeviceSources(&attrs, &mut raw_devices, &mut count)
            .map_err(|_| BoothError::MicrophoneBlocked)?;

        if count == 0 || raw_devices.is_null() {
            if !raw_devices.is_null() {
                CoTaskMemFree(Some(raw_devices as *const _));
            }
            return Err(BoothError::MicrophoneBlocked);
        }

        let mut source: Option<IMFMediaSource> = None;
        let slice = std::slice::from_raw_parts_mut(raw_devices, count as usize);
        for slot in slice.iter_mut() {
            if let Some(activate) = slot.take()
                && source.is_none()
                && let Ok(activated) = activate.ActivateObject::<IMFMediaSource>()
            {
                source = Some(activated);
            }
        }
        CoTaskMemFree(Some(raw_devices as *const _));

        let source = source.ok_or(BoothError::MicrophoneBlocked)?;
        let reader = MFCreateSourceReaderFromMediaSource(&source, None)
            .map_err(|_| BoothError::MicrophoneBlocked)?;

        let pcm_type = create_pcm_audio_type().map_err(|_| BoothError::MicrophoneBlocked)?;
        let stream = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
        reader
            .SetCurrentMediaType(stream, None, &pcm_type)
            .map_err(|_| BoothError::MicrophoneBlocked)?;

        Ok(reader)
    }
}

fn run_microphone_capture_thread(
    sink: RecorderFrameSink,
    origin: Instant,
    stop_flag: Arc<AtomicBool>,
    ready_tx: mpsc::Sender<std::result::Result<(), BoothError>>,
) {
    let _mf = match MfThreadGuard::init() {
        Ok(g) => g,
        Err(_) => {
            let _ = ready_tx.send(Err(BoothError::MicrophoneBlocked));
            return;
        }
    };

    let reader = match open_default_microphone_reader() {
        Ok(r) => r,
        Err(e) => {
            let _ = ready_tx.send(Err(e));
            return;
        }
    };
    let _ = ready_tx.send(Ok(()));

    let stream = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
    let bytes_per_sec = (AUDIO_SAMPLE_RATE * AUDIO_CHANNELS * (AUDIO_BITS_PER_SAMPLE / 8)) as u64;
    let mut cumulative_audio_100ns: Option<i64> = None;

    while !stop_flag.load(Ordering::Acquire) {
        let mut flags = 0u32;
        let mut sample = None;
        let res = unsafe {
            reader.ReadSample(stream, 0, None, Some(&mut flags), None, Some(&mut sample))
        };
        if res.is_err()
            || (flags & (MF_SOURCE_READERF_ERROR.0 as u32 | MF_SOURCE_READERF_ENDOFSTREAM.0 as u32))
                != 0
        {
            break;
        }
        let Some(sample) = sample else {
            thread::sleep(Duration::from_millis(2));
            continue;
        };

        let pcm = unsafe {
            let Ok(buf) = sample.ConvertToContiguousBuffer() else {
                continue;
            };
            let mut ptr: *mut u8 = std::ptr::null_mut();
            let mut len = 0u32;
            if buf.Lock(&mut ptr, None, Some(&mut len)).is_err() {
                continue;
            }
            let data = if !ptr.is_null() && len > 0 {
                std::slice::from_raw_parts(ptr, len as usize).to_vec()
            } else {
                Vec::new()
            };
            let _ = buf.Unlock();
            data
        };

        if pcm.is_empty() {
            continue;
        }

        let dur_100ns = ((pcm.len() as u128 * 10_000_000u128) / bytes_per_sec as u128) as i64;
        let now_100ns = duration_to_100ns(origin.elapsed());
        let ts_100ns = match cumulative_audio_100ns {
            None => {
                let start = (now_100ns - dur_100ns).max(0);
                cumulative_audio_100ns = Some(start + dur_100ns);
                start
            }
            Some(next_expected) => {
                let ts = if (now_100ns - next_expected).abs() > 2_000_000 {
                    now_100ns.max(next_expected)
                } else {
                    next_expected
                };
                cumulative_audio_100ns = Some(ts + dur_100ns);
                ts
            }
        };

        sink.push_audio_pcm(pcm, ts_100ns, dur_100ns.max(1));
    }
}

fn run_sink_writer_thread(
    output_path: &Path,
    width: u32,
    height: u32,
    fps: u32,
    rx: mpsc::Receiver<WriterMessage>,
    init_tx: mpsc::Sender<std::result::Result<(), BoothError>>,
    frames_written: Arc<AtomicU64>,
) -> Result<u64> {
    let _mf = match MfThreadGuard::init() {
        Ok(g) => g,
        Err(err) => {
            let _ = init_tx.send(Err(BoothError::CaptureFailed(err.to_string())));
            return Err(err);
        }
    };

    let (writer, video_stream, audio_stream) =
        match create_mp4_sink_writer(output_path, width, height, fps) {
            Ok(w) => w,
            Err(err) => {
                let _ = init_tx.send(Err(BoothError::CaptureFailed(err.to_string())));
                return Err(err);
            }
        };

    let _ = init_tx.send(Ok(()));

    let frame_duration = (10_000_000i64 / (fps.max(1) as i64)).max(1);
    let mut last_video_ts: i64 = -1;
    let mut last_audio_ts: i64 = -1;
    let mut count = 0u64;

    while let Ok(msg) = rx.recv() {
        match msg {
            WriterMessage::Video {
                bgra,
                timestamp_100ns,
            } => {
                let ts = if timestamp_100ns <= last_video_ts {
                    last_video_ts + 10_000
                } else {
                    timestamp_100ns
                };
                if write_sample(&writer, video_stream, &bgra, ts, frame_duration).is_ok() {
                    last_video_ts = ts;
                    count += 1;
                    frames_written.store(count, Ordering::Release);
                }
            }
            WriterMessage::Audio {
                pcm,
                timestamp_100ns,
                duration_100ns,
            } => {
                let ts = if timestamp_100ns <= last_audio_ts {
                    last_audio_ts + 1
                } else {
                    timestamp_100ns
                };
                if write_sample(&writer, audio_stream, &pcm, ts, duration_100ns).is_ok() {
                    last_audio_ts = ts;
                }
            }
            WriterMessage::Finish => break,
        }
    }

    if count > 0 {
        unsafe { writer.Finalize()? };
    }
    Ok(count)
}

fn create_mp4_sink_writer(
    path: &Path,
    width: u32,
    height: u32,
    fps: u32,
) -> Result<(IMFSinkWriter, u32, u32)> {
    unsafe {
        let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
        wide.push(0);

        let mut attrs: Option<IMFAttributes> = None;
        MFCreateAttributes(&mut attrs, 1)?;
        let attrs = attrs.ok_or_else(|| anyhow!("failed to create sink writer attributes"))?;
        let _ = attrs.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1);

        let writer = MFCreateSinkWriterFromURL(PCWSTR(wide.as_ptr()), None, &attrs)?;

        let video_out = MFCreateMediaType()?;
        video_out.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        video_out.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)?;
        video_out.SetUINT32(&MF_MT_AVG_BITRATE, VIDEO_BITRATE)?;
        video_out.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        video_out.SetUINT64(&MF_MT_FRAME_SIZE, pack_u64(width, height))?;
        video_out.SetUINT64(&MF_MT_FRAME_RATE, pack_u64(fps, 1))?;
        video_out.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack_u64(1, 1))?;
        let video_stream = writer.AddStream(&video_out)?;

        let video_in = MFCreateMediaType()?;
        video_in.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        video_in.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
        video_in.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        video_in.SetUINT64(&MF_MT_FRAME_SIZE, pack_u64(width, height))?;
        video_in.SetUINT64(&MF_MT_FRAME_RATE, pack_u64(fps, 1))?;
        video_in.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack_u64(1, 1))?;
        video_in.SetUINT32(&MF_MT_DEFAULT_STRIDE, width * 4)?;
        writer.SetInputMediaType(video_stream, &video_in, None)?;

        let audio_out = MFCreateMediaType()?;
        audio_out.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        audio_out.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_AAC)?;
        audio_out.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, AUDIO_BITS_PER_SAMPLE)?;
        audio_out.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, AUDIO_SAMPLE_RATE)?;
        audio_out.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, AUDIO_CHANNELS)?;
        audio_out.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 16_000)?;
        let audio_stream = writer.AddStream(&audio_out)?;

        let audio_in = create_pcm_audio_type()?;
        writer.SetInputMediaType(audio_stream, &audio_in, None)?;

        writer.BeginWriting()?;
        Ok((writer, video_stream, audio_stream))
    }
}

unsafe fn create_pcm_audio_type() -> Result<IMFMediaType> {
    let block_align = AUDIO_CHANNELS * (AUDIO_BITS_PER_SAMPLE / 8);
    let avg_bytes_per_sec = AUDIO_SAMPLE_RATE * block_align;
    let media_type = unsafe { MFCreateMediaType()? };
    unsafe {
        media_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        media_type.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)?;
        media_type.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, AUDIO_CHANNELS)?;
        media_type.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, AUDIO_SAMPLE_RATE)?;
        media_type.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, AUDIO_BITS_PER_SAMPLE)?;
        media_type.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, block_align)?;
        media_type.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, avg_bytes_per_sec)?;
    }
    Ok(media_type)
}

fn write_sample(
    writer: &IMFSinkWriter,
    stream_index: u32,
    bytes: &[u8],
    timestamp_100ns: i64,
    duration_100ns: i64,
) -> Result<()> {
    unsafe {
        let buffer = MFCreateMemoryBuffer(bytes.len() as u32)?;
        let mut dst: *mut u8 = std::ptr::null_mut();
        buffer.Lock(&mut dst, None, None)?;
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), dst, bytes.len());
        buffer.Unlock()?;
        buffer.SetCurrentLength(bytes.len() as u32)?;

        let sample = MFCreateSample()?;
        sample.AddBuffer(&buffer)?;
        sample.SetSampleTime(timestamp_100ns)?;
        sample.SetSampleDuration(duration_100ns)?;
        writer.WriteSample(stream_index, &sample)?;
    }
    Ok(())
}

#[inline]
fn duration_to_100ns(d: Duration) -> i64 {
    (d.as_nanos() / 100) as i64
}
