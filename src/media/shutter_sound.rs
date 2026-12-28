use crate::media::audio_out::WaveAudioOutput;
use std::f32::consts::TAU;
use std::thread;
use std::time::Duration;

const SAMPLE_RATE: u32 = 44_100;

pub fn play_countdown_tick() {
    let _ = thread::Builder::new().spawn(|| {
        let Ok(mut output) = WaveAudioOutput::open(SAMPLE_RATE, 1, 16) else {
            return;
        };
        let count = (SAMPLE_RATE as usize * 60) / 1000;
        let mut pcm = Vec::with_capacity(count * 2);
        let attack_samples = (SAMPLE_RATE as f32 * 0.004).max(1.0);
        for i in 0..count {
            let t = i as f32 / SAMPLE_RATE as f32;
            let progress = i as f32 / count as f32;
            let attack = (i as f32 / attack_samples).min(1.0);
            let release = (1.0 - progress).powf(1.6);
            let env = attack * release;
            let wave = (TAU * 880.0 * t).sin();
            let sample = (wave * env * 12_000.0).clamp(i16::MIN as f32, i16::MAX as f32) as i16;
            pcm.extend_from_slice(&sample.to_le_bytes());
        }
        output.write_pcm(pcm);
        thread::sleep(Duration::from_millis(90));
    });
}

pub fn play_shutter_click() {
    let _ = thread::Builder::new().spawn(|| {
        let Ok(mut output) = WaveAudioOutput::open(SAMPLE_RATE, 1, 16) else {
            return;
        };
        let count = (SAMPLE_RATE as usize * 85) / 1000;
        let mut pcm = Vec::with_capacity(count * 2);
        let attack_samples = (SAMPLE_RATE as f32 * 0.0015).max(1.0);
        let mut lcg = 0x5EED_CAFEu32;
        for i in 0..count {
            let t = i as f32 / SAMPLE_RATE as f32;
            lcg = lcg.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let noise = ((lcg >> 16) as f32 / 32_768.0) - 1.0;
            let noise_env = (-t * 95.0).exp();
            let thump = (TAU * 220.0 * t).sin() * (-t * 48.0).exp();
            let attack = (i as f32 / attack_samples).min(1.0);
            let mixed = attack * (noise * noise_env * 0.55 + thump * 0.65);
            let sample = (mixed * 16_000.0).clamp(i16::MIN as f32, i16::MAX as f32) as i16;
            pcm.extend_from_slice(&sample.to_le_bytes());
        }
        output.write_pcm(pcm);
        thread::sleep(Duration::from_millis(120));
    });
}
