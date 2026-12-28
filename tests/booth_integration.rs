use booth::effects::apply_effect;
use booth::frame::{VideoFrame, compose_strip_2x2};
use booth::media::camera::{CameraController, probe_camera_device_count};
use booth::media::classify_camera_hresult;
use booth::media::player::probe_mp4;
use booth::media::recorder::{ActiveRecording, check_microphone_access};
use booth::model::{
    AppState, BoothError, BoothSession, CaptureMode, EffectKind, PanelTab, SessionCommand,
    format_duration_ms,
};
use booth::storage::CaptureStore;
use chrono::Utc;
use std::fs;
use std::thread;
use std::time::Duration;
use tempfile::TempDir;
use windows::Win32::Foundation::E_ACCESSDENIED;
use windows::Win32::Media::MediaFoundation::MF_E_VIDEO_RECORDING_DEVICE_INVALIDATED;

fn asymmetric_color_frame(width: u32, height: u32) -> VideoFrame {
    let mut bgra = vec![0u8; (width as usize) * (height as usize) * 4];
    for y in 0..height {
        for x in 0..width {
            let idx = ((y * width + x) as usize) * 4;
            let (r, g, b) = if x < width / 2 {
                (235u8, 45u8, 45u8)
            } else {
                (35u8, 120u8, 235u8)
            };
            bgra[idx] = b;
            bgra[idx + 1] = g;
            bgra[idx + 2] = r;
            bgra[idx + 3] = 255;
        }
    }
    VideoFrame {
        width,
        height,
        bgra,
        timestamp_100ns: 0,
    }
}

fn pixel_rgb(frame: &VideoFrame, x: u32, y: u32) -> (u8, u8, u8) {
    let idx = ((y * frame.width + x) as usize) * 4;
    (frame.bgra[idx + 2], frame.bgra[idx + 1], frame.bgra[idx])
}

#[test]
fn photo_countdown_produces_one_entry_and_cancel_produces_zero() {
    let temp = TempDir::new().unwrap();
    let store = CaptureStore::new(temp.path().to_path_buf()).unwrap();
    let mut session = BoothSession::new();
    session.on_camera_ready();

    assert_eq!(
        session.trigger_shutter(),
        Some(SessionCommand::StartPhotoCountdown)
    );
    let seq = session.sequence_id;
    assert_eq!(session.state, AppState::Countdown { remaining_secs: 3 });

    assert_eq!(session.advance_one_second(seq), None);
    assert_eq!(session.state, AppState::Countdown { remaining_secs: 2 });
    assert_eq!(
        session.handle_escape(true),
        Some(SessionCommand::CancelCapture)
    );
    assert_eq!(session.state, AppState::Ready);
    assert_eq!(session.advance_one_second(seq), None);
    assert!(store.load_gallery().unwrap().is_empty());

    assert_eq!(
        session.trigger_shutter(),
        Some(SessionCommand::StartPhotoCountdown)
    );
    let seq2 = session.sequence_id;
    assert_eq!(session.advance_one_second(seq2), None);
    assert_eq!(session.advance_one_second(seq2), None);
    assert_eq!(
        session.advance_one_second(seq2),
        Some(SessionCommand::CapturePhotoNow)
    );
    assert_eq!(
        session.state,
        AppState::Finalizing {
            mode: CaptureMode::Photo
        }
    );
    assert_eq!(session.trigger_shutter(), None);

    let frame = apply_effect(&asymmetric_color_frame(320, 180), session.effect);
    let entry = store
        .save_image_capture(&frame, CaptureMode::Photo, session.effect, Utc::now())
        .unwrap();
    session.on_capture_saved(entry.metadata.id.clone(), false);
    assert_eq!(session.state, AppState::Ready);

    let gallery = store.load_gallery().unwrap();
    assert_eq!(gallery.len(), 1);
    assert_eq!(gallery[0].metadata.mode, CaptureMode::Photo);
}

#[test]
fn strip_sequence_captures_four_poses_in_reading_order_and_cancel_discards_partial() {
    let temp = TempDir::new().unwrap();
    let store = CaptureStore::new(temp.path().to_path_buf()).unwrap();
    let mut session = BoothSession::new();
    session.on_camera_ready();
    assert!(session.set_mode(CaptureMode::Strip));

    assert_eq!(
        session.trigger_shutter(),
        Some(SessionCommand::StartStripSequence)
    );
    let cancel_seq = session.sequence_id;
    assert_eq!(session.advance_one_second(cancel_seq), None);
    assert_eq!(
        session.advance_one_second(cancel_seq),
        Some(SessionCommand::CaptureStripPose { pose_index: 1 })
    );
    assert_eq!(
        session.handle_escape(true),
        Some(SessionCommand::CancelCapture)
    );
    assert_eq!(session.strip_captured, 0);
    assert_eq!(session.state, AppState::Ready);
    assert!(store.load_gallery().unwrap().is_empty());

    assert_eq!(
        session.trigger_shutter(),
        Some(SessionCommand::StartStripSequence)
    );
    let seq = session.sequence_id;
    let pose_colors = [
        (220u8, 40u8, 40u8),
        (40u8, 200u8, 40u8),
        (40u8, 80u8, 220u8),
        (230u8, 210u8, 40u8),
    ];
    let mut collected = Vec::new();
    for (idx, &(r, g, b)) in pose_colors.iter().enumerate() {
        assert_eq!(session.advance_one_second(seq), None);
        let cmd = session.advance_one_second(seq);
        let frame = VideoFrame::new_solid(160, 90, b, g, r, 255);
        if idx < 3 {
            assert_eq!(
                cmd,
                Some(SessionCommand::CaptureStripPose {
                    pose_index: (idx + 1) as u8
                })
            );
            collected.push(frame);
        } else {
            assert_eq!(cmd, Some(SessionCommand::CompleteStrip));
            collected.push(frame);
        }
    }

    assert_eq!(
        session.state,
        AppState::Finalizing {
            mode: CaptureMode::Strip
        }
    );
    let arr: [VideoFrame; 4] = collected.try_into().unwrap();
    let composed = compose_strip_2x2(&arr).unwrap();
    let entry = store
        .save_image_capture(&composed, CaptureMode::Strip, session.effect, Utc::now())
        .unwrap();
    session.on_capture_saved(entry.metadata.id.clone(), true);

    let decoded = VideoFrame::decode_jpeg(&fs::read(&entry.media_path).unwrap()).unwrap();
    let (mr, mg, mb) = pixel_rgb(&decoded, 0, 0);
    assert!(mr > 230 && mg > 230 && mb > 230);
    let (r1, g1, b1) = pixel_rgb(&decoded, decoded.width / 4, decoded.height / 4);
    let (r2, g2, b2) = pixel_rgb(&decoded, (decoded.width * 3) / 4, decoded.height / 4);
    let (r3, _g3, b3) = pixel_rgb(&decoded, decoded.width / 4, (decoded.height * 3) / 4);
    let (r4, g4, b4) = pixel_rgb(&decoded, (decoded.width * 3) / 4, (decoded.height * 3) / 4);

    assert!(r1 > 180 && g1 < 90 && b1 < 90);
    assert!(g2 > 160 && r2 < 90 && b2 < 90);
    assert!(b3 > 180 && r3 < 90);
    assert!(r4 > 180 && g4 > 170 && b4 < 90);
    assert_eq!(store.load_gallery().unwrap().len(), 1);
}

#[test]
fn all_four_effects_are_reflected_in_saved_files() {
    assert_eq!(EffectKind::GRID_3X3[4], EffectKind::Original);

    let temp = TempDir::new().unwrap();
    let store = CaptureStore::new(temp.path().to_path_buf()).unwrap();
    let source = asymmetric_color_frame(320, 180);

    for effect in EffectKind::ALL {
        let processed = apply_effect(&source, effect);
        let entry = store
            .save_image_capture(&processed, CaptureMode::Photo, effect, Utc::now())
            .unwrap();
        let decoded = VideoFrame::decode_jpeg(&fs::read(&entry.media_path).unwrap()).unwrap();
        let left = pixel_rgb(&decoded, 40, 90);
        let right = pixel_rgb(&decoded, 280, 90);

        match effect {
            EffectKind::Original => {
                assert!(left.0 > 180 && left.2 < 100);
                assert!(right.2 > 180 && right.0 < 100);
            }
            EffectKind::Mirror => {
                assert!(left.2 > 180 && left.0 < 100);
                assert!(right.0 > 180 && right.2 < 100);
            }
            EffectKind::Contrast => {
                assert!((left.0 as i32 - left.1 as i32).abs() <= 8);
                assert!((left.1 as i32 - left.2 as i32).abs() <= 8);
                assert!((right.0 as i32 - right.1 as i32).abs() <= 8);
            }
            EffectKind::Halftone => {
                let mut distinct_bright = 0u32;
                let mut distinct_dark = 0u32;
                for x in (0..decoded.width).step_by(2) {
                    let (r, g, b) = pixel_rgb(&decoded, x, 90);
                    let avg = (r as u32 + g as u32 + b as u32) / 3;
                    if avg > 190 {
                        distinct_bright += 1;
                    } else if avg < 70 {
                        distinct_dark += 1;
                    }
                }
                assert!(distinct_bright > 5 && distinct_dark > 5);
            }
            EffectKind::Sepia => {
                assert!(left.0 > left.1 && left.1 > left.2);
                assert!(right.0 > right.1 && right.1 > right.2);
            }
            EffectKind::Thermal => {
                assert!(right.0 > right.2 && right.0 > 130);
                let cold = apply_effect(&VideoFrame::new_solid(16, 16, 0, 0, 0, 255), effect);
                let hot = apply_effect(&VideoFrame::new_solid(16, 16, 255, 255, 255, 255), effect);
                let cold_px = pixel_rgb(&cold, 8, 8);
                let hot_px = pixel_rgb(&hot, 8, 8);
                assert!(cold_px.2 > cold_px.0 && cold_px.2 > 60);
                assert!(hot_px.0 > 240 && hot_px.1 > 240 && hot_px.2 > 220);
            }
            EffectKind::XRay => {
                assert!(left.2 > left.1 && left.1 > left.0);
                assert!(right.2 > right.1 && right.1 > right.0);
            }
            EffectKind::Twirl => {
                assert!(left.0 > 180 && left.2 < 100);
                assert!(right.2 > 180 && right.0 < 100);
                let swirled = pixel_rgb(&decoded, 150, 90);
                assert!(swirled.2 > 150 && swirled.0 < 120);
            }
            EffectKind::Bulge => {
                assert!(left.0 > 180 && left.2 < 100);
                assert!(right.2 > 180 && right.0 < 100);
                let mut bullseye = VideoFrame::new_solid(320, 180, 80, 30, 20, 255);
                for y in 70..110u32 {
                    for x in 140..180u32 {
                        let idx = ((y * 320 + x) as usize) * 4;
                        bullseye.bgra[idx] = 60;
                        bullseye.bgra[idx + 1] = 230;
                        bullseye.bgra[idx + 2] = 30;
                        bullseye.bgra[idx + 3] = 255;
                    }
                }
                let bulged = apply_effect(&bullseye, effect);
                let expanded = pixel_rgb(&bulged, 190, 90);
                let outer = pixel_rgb(&bulged, 40, 90);
                assert!(expanded.1 > 180 && expanded.0 < 90);
                assert!(outer.2 > 60 && outer.1 < 60);
            }
        }
    }

    assert_eq!(store.load_gallery().unwrap().len(), 9);
}

#[test]
fn mode_and_effect_persist_across_review_and_panel_escape() {
    let mut session = BoothSession::new();
    session.on_camera_ready();
    assert!(session.set_mode(CaptureMode::Video));
    assert!(session.set_effect(EffectKind::Halftone));

    session.toggle_panel(PanelTab::Effects);
    assert!(session.panel_open);
    session.handle_escape(true);
    assert!(!session.panel_open);

    assert!(session.open_review("cap_1".to_string()));
    session.request_delete_confirmation();
    session.handle_escape(true);
    assert_eq!(
        session.state,
        AppState::Review {
            capture_id: "cap_1".to_string(),
            confirm_delete: false,
        }
    );
    session.handle_escape(true);
    assert_eq!(session.state, AppState::Ready);
    assert_eq!(session.mode, CaptureMode::Video);
    assert_eq!(session.effect, EffectKind::Halftone);
}

#[test]
fn recovery_handles_space_errors_incomplete_temp_dirs_and_device_errors() {
    let temp = TempDir::new().unwrap();
    let store = CaptureStore::new(temp.path().to_path_buf()).unwrap();
    let frame = asymmetric_color_frame(160, 90);

    let saved = store
        .save_image_capture(&frame, CaptureMode::Photo, EffectKind::Original, Utc::now())
        .unwrap();

    let incomplete_temp = temp.path().join(".tmp-crashed-recording");
    fs::create_dir_all(&incomplete_temp).unwrap();
    fs::write(incomplete_temp.join("capture.mp4"), b"partial").unwrap();

    let broken_dir = temp.path().join("broken_entry");
    fs::create_dir_all(&broken_dir).unwrap();
    fs::write(broken_dir.join("meta.json"), b"{not valid json").unwrap();

    let reloaded = CaptureStore::new(temp.path().to_path_buf())
        .unwrap()
        .load_gallery()
        .unwrap();
    assert_eq!(reloaded.len(), 1);
    assert_eq!(reloaded[0].metadata.id, saved.metadata.id);
    assert!(!incomplete_temp.exists());

    let export_target = temp.path().join("exported.jpg");
    store.export_capture(&saved, &export_target).unwrap();
    assert!(fs::metadata(&export_target).unwrap().len() > 0);

    let low_space_store = store.clone().with_simulated_free_bytes(1024);
    assert_eq!(
        low_space_store.save_image_capture(
            &frame,
            CaptureMode::Photo,
            EffectKind::Original,
            Utc::now()
        ),
        Err(BoothError::InsufficientSpace)
    );

    store.delete_capture(&saved).unwrap();
    assert!(store.load_gallery().unwrap().is_empty());

    assert_eq!(
        classify_camera_hresult(E_ACCESSDENIED, "denied"),
        BoothError::CameraPermissionDenied
    );
    assert_eq!(
        classify_camera_hresult(MF_E_VIDEO_RECORDING_DEVICE_INVALIDATED, "unplugged"),
        BoothError::CameraDisconnected
    );
    assert_eq!(
        BoothError::CameraPermissionDenied.settings_uri(),
        Some("ms-settings:privacy-webcam")
    );
    assert_eq!(
        BoothError::MicrophoneBlocked.settings_uri(),
        Some("ms-settings:privacy-microphone")
    );
    assert_eq!(format_duration_ms(65_000), "01:05");
}

#[test]
fn media_foundation_encodes_and_decodes_mp4_with_h264_and_aac() {
    let temp = TempDir::new().unwrap();
    let store = CaptureStore::new(temp.path().to_path_buf()).unwrap();
    let width = 1280u32;
    let height = 720u32;
    let recording =
        ActiveRecording::start(store.clone(), width, height, 30, EffectKind::Mirror, false)
            .expect("MP4 sink writer should initialize");

    let sink = recording.sink();
    let mut base = vec![0u8; (width as usize) * (height as usize) * 4];
    for y in 0..height {
        for x in 0..width {
            let idx = ((y * width + x) as usize) * 4;
            let (r, g, b) = match (x < width / 2, y < height / 2) {
                (true, true) => (220u8, 40u8, 40u8),
                (false, true) => (40u8, 200u8, 40u8),
                (true, false) => (40u8, 60u8, 220u8),
                (false, false) => (230u8, 210u8, 40u8),
            };
            base[idx] = b;
            base[idx + 1] = g;
            base[idx + 2] = r;
            base[idx + 3] = 255;
        }
    }
    let raw_frame = VideoFrame {
        width,
        height,
        bgra: base,
        timestamp_100ns: 0,
    };
    let mirrored = apply_effect(&raw_frame, EffectKind::Mirror);

    let samples_per_chunk = 1600usize;
    let mut phase = 0.0f32;
    for idx in 0..45u64 {
        sink.push_video_frame(&mirrored);

        let mut pcm = Vec::with_capacity(samples_per_chunk * 4);
        for _ in 0..samples_per_chunk {
            let sample = ((phase.sin() * 6000.0) as i16).to_le_bytes();
            pcm.extend_from_slice(&sample);
            pcm.extend_from_slice(&sample);
            phase += 2.0 * std::f32::consts::PI * 440.0 / 48_000.0;
        }
        let ts = (idx as i64) * 333_333;
        sink.push_audio_pcm(pcm, ts, 333_333);
        thread::sleep(Duration::from_millis(20));
    }

    let entry = recording.finalize().expect("MP4 should finalize cleanly");
    assert_eq!(entry.metadata.mode, CaptureMode::Video);
    assert_eq!(entry.metadata.effect, EffectKind::Mirror);
    assert!(fs::metadata(&entry.media_path).unwrap().len() > 1000);
    assert!(fs::metadata(&entry.thumb_path).unwrap().len() > 100);

    let probe = probe_mp4(&entry.media_path).expect("saved MP4 should decode via Media Foundation");
    assert_eq!(probe.width, width);
    assert_eq!(probe.height, height);
    assert!(
        probe.video_frames >= 15,
        "expected >=15 video frames, got {} (audio_bytes={}, dur={}ms)",
        probe.video_frames,
        probe.audio_bytes,
        probe.duration_ms
    );
    assert!(probe.audio_bytes > 0);
    assert!(probe.duration_ms >= 400);

    let decoded = probe.first_frame.expect("decoded first frame should exist");
    let tl = pixel_rgb(&decoded, width / 4, height / 4);
    let tr = pixel_rgb(&decoded, (width * 3) / 4, height / 4);
    let bl = pixel_rgb(&decoded, width / 4, (height * 3) / 4);
    let br = pixel_rgb(&decoded, (width * 3) / 4, (height * 3) / 4);
    assert!(
        tl.1 > 150 && tl.0 < 100,
        "top-left should be green after mirror: {tl:?}"
    );
    assert!(
        tr.0 > 170 && tr.1 < 100,
        "top-right should be red after mirror: {tr:?}"
    );
    assert!(
        bl.0 > 170 && bl.1 > 160 && bl.2 < 100,
        "bottom-left should be yellow after mirror: {bl:?}"
    );
    assert!(
        br.2 > 170 && br.0 < 100,
        "bottom-right should be blue after mirror: {br:?}"
    );
}

#[test]
fn real_windows_media_foundation_hardware_probe_and_mic_recording() {
    let cam_result = probe_camera_device_count();
    println!("Media Foundation camera probe: {cam_result:?}");

    if matches!(cam_result, Ok(n) if n > 0) {
        let mut cam = CameraController::start(EffectKind::Original, false);
        thread::sleep(Duration::from_millis(1200));
        let st = cam.status();
        let seq = cam.frames().sequence();
        let sample_px = cam
            .frames()
            .latest_processed()
            .map(|f| (f.width, f.height, pixel_rgb(&f, f.width / 2, f.height / 2)));
        println!("Live camera status={st:?}, frames_received={seq}, center_pixel={sample_px:?}");
        cam.signal_stop();
    }

    let mic_result = check_microphone_access();
    println!("Media Foundation microphone probe: {mic_result:?}");

    if mic_result.is_ok() {
        let temp = TempDir::new().unwrap();
        let store = CaptureStore::new(temp.path().to_path_buf()).unwrap();
        let recording = ActiveRecording::start(store, 1280, 720, 30, EffectKind::Original, true)
            .expect("real microphone recording should start");

        let sink = recording.sink();
        let frame = VideoFrame::synthetic_test_pattern(1280, 720, 0);
        for _ in 0..45 {
            sink.push_video_frame(&frame);
            thread::sleep(Duration::from_millis(33));
        }

        let entry = recording.finalize().expect("real mic MP4 should finalize");
        let probe = probe_mp4(&entry.media_path).expect("real mic MP4 should decode");
        println!(
            "Real mic MP4 decoded: {}x{}, frames={}, audio_bytes={}, dur={}ms",
            probe.width, probe.height, probe.video_frames, probe.audio_bytes, probe.duration_ms
        );
        assert_eq!(probe.width, 1280);
        assert_eq!(probe.height, 720);
        assert!(probe.video_frames >= 20);
        assert!(probe.audio_bytes > 0);
    }
}
