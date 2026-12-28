use crate::frame::VideoFrame;
use crate::model::EffectKind;

const BAYER_4X4: [[u8; 4]; 4] = [
    [15, 135, 45, 165],
    [195, 75, 225, 105],
    [60, 180, 30, 150],
    [240, 120, 210, 90],
];

pub fn apply_effect(frame: &VideoFrame, effect: EffectKind) -> VideoFrame {
    match effect {
        EffectKind::Original => frame.clone(),
        EffectKind::Contrast => apply_contrast(frame),
        EffectKind::Halftone => apply_halftone(frame),
        EffectKind::Mirror => apply_mirror(frame),
        EffectKind::Sepia => apply_sepia(frame),
        EffectKind::Thermal => apply_thermal(frame),
        EffectKind::XRay => apply_xray(frame),
        EffectKind::Twirl => apply_twirl(frame),
        EffectKind::Bulge => apply_bulge(frame),
    }
}

fn apply_contrast(frame: &VideoFrame) -> VideoFrame {
    let mut bgra = vec![0u8; frame.bgra.len()];
    for (src, dst) in frame
        .bgra
        .as_chunks::<4>()
        .0
        .iter()
        .zip(bgra.as_chunks_mut::<4>().0.iter_mut())
    {
        let luma = luma_u8(src[2], src[1], src[0]) as f32 / 255.0;
        let centered = (luma - 0.5) * 2.4 + 0.5;
        let clamped = centered.clamp(0.0, 1.0);
        let curved = clamped * clamped * (3.0 - 2.0 * clamped);
        let v = (curved * 255.0).round() as u8;
        dst[0] = v;
        dst[1] = v;
        dst[2] = v;
        dst[3] = 255;
    }
    VideoFrame {
        width: frame.width,
        height: frame.height,
        bgra,
        timestamp_100ns: frame.timestamp_100ns,
    }
}

fn apply_halftone(frame: &VideoFrame) -> VideoFrame {
    let w = frame.width as usize;
    let h = frame.height as usize;
    let mut bgra = vec![0u8; frame.bgra.len()];
    let cell = if w >= 640 { 4usize } else { 2usize };

    for y in 0..h {
        let by = (y / cell) & 3;
        let row = y * w * 4;
        for x in 0..w {
            let idx = row + x * 4;
            let luma = luma_u8(frame.bgra[idx + 2], frame.bgra[idx + 1], frame.bgra[idx]);
            let bx = (x / cell) & 3;
            let threshold = BAYER_4X4[by][bx];
            let (r, g, b) = if luma >= threshold {
                (0xF5u8, 0xF5u8, 0xF2u8)
            } else {
                (0x10u8, 0x11u8, 0x12u8)
            };
            bgra[idx] = b;
            bgra[idx + 1] = g;
            bgra[idx + 2] = r;
            bgra[idx + 3] = 255;
        }
    }

    VideoFrame {
        width: frame.width,
        height: frame.height,
        bgra,
        timestamp_100ns: frame.timestamp_100ns,
    }
}

fn apply_mirror(frame: &VideoFrame) -> VideoFrame {
    let w = frame.width as usize;
    let h = frame.height as usize;
    let mut bgra = vec![0u8; frame.bgra.len()];
    for y in 0..h {
        let row = y * w * 4;
        for x in 0..w {
            let src_idx = row + x * 4;
            let dst_idx = row + (w - 1 - x) * 4;
            bgra[dst_idx..dst_idx + 4].copy_from_slice(&frame.bgra[src_idx..src_idx + 4]);
        }
    }
    VideoFrame {
        width: frame.width,
        height: frame.height,
        bgra,
        timestamp_100ns: frame.timestamp_100ns,
    }
}

fn apply_sepia(frame: &VideoFrame) -> VideoFrame {
    let mut bgra = vec![0u8; frame.bgra.len()];
    for (src, dst) in frame
        .bgra
        .as_chunks::<4>()
        .0
        .iter()
        .zip(bgra.as_chunks_mut::<4>().0.iter_mut())
    {
        let r = src[2] as f32;
        let g = src[1] as f32;
        let b = src[0] as f32;
        let nr = (0.393 * r + 0.769 * g + 0.189 * b)
            .clamp(0.0, 255.0)
            .round() as u8;
        let ng = (0.349 * r + 0.686 * g + 0.168 * b)
            .clamp(0.0, 255.0)
            .round() as u8;
        let nb = (0.272 * r + 0.534 * g + 0.131 * b)
            .clamp(0.0, 255.0)
            .round() as u8;
        dst[0] = nb;
        dst[1] = ng;
        dst[2] = nr;
        dst[3] = 255;
    }
    VideoFrame {
        width: frame.width,
        height: frame.height,
        bgra,
        timestamp_100ns: frame.timestamp_100ns,
    }
}

fn apply_thermal(frame: &VideoFrame) -> VideoFrame {
    const STOPS: [(f32, f32, f32); 5] = [
        (12.0, 16.0, 96.0),
        (110.0, 20.0, 170.0),
        (225.0, 42.0, 48.0),
        (250.0, 185.0, 32.0),
        (255.0, 252.0, 235.0),
    ];

    let mut bgra = vec![0u8; frame.bgra.len()];
    for (src, dst) in frame
        .bgra
        .as_chunks::<4>()
        .0
        .iter()
        .zip(bgra.as_chunks_mut::<4>().0.iter_mut())
    {
        let t = luma_u8(src[2], src[1], src[0]) as f32 / 255.0;
        let scaled = (t * 4.0).clamp(0.0, 4.0);
        let idx = (scaled.floor() as usize).min(3);
        let frac = scaled - idx as f32;
        let c0 = STOPS[idx];
        let c1 = STOPS[idx + 1];
        let r = (c0.0 + (c1.0 - c0.0) * frac).clamp(0.0, 255.0).round() as u8;
        let g = (c0.1 + (c1.1 - c0.1) * frac).clamp(0.0, 255.0).round() as u8;
        let b = (c0.2 + (c1.2 - c0.2) * frac).clamp(0.0, 255.0).round() as u8;
        dst[0] = b;
        dst[1] = g;
        dst[2] = r;
        dst[3] = 255;
    }
    VideoFrame {
        width: frame.width,
        height: frame.height,
        bgra,
        timestamp_100ns: frame.timestamp_100ns,
    }
}

fn apply_xray(frame: &VideoFrame) -> VideoFrame {
    let mut bgra = vec![0u8; frame.bgra.len()];
    for (src, dst) in frame
        .bgra
        .as_chunks::<4>()
        .0
        .iter()
        .zip(bgra.as_chunks_mut::<4>().0.iter_mut())
    {
        let inv = 1.0 - (luma_u8(src[2], src[1], src[0]) as f32 / 255.0);
        let curved = inv * inv * (3.0 - 2.0 * inv);
        let v = curved * 255.0;
        let r = (v * 0.45).clamp(0.0, 255.0).round() as u8;
        let g = (v * 0.88).clamp(0.0, 255.0).round() as u8;
        let b = v.clamp(0.0, 255.0).round() as u8;
        dst[0] = b;
        dst[1] = g;
        dst[2] = r;
        dst[3] = 255;
    }
    VideoFrame {
        width: frame.width,
        height: frame.height,
        bgra,
        timestamp_100ns: frame.timestamp_100ns,
    }
}

fn apply_twirl(frame: &VideoFrame) -> VideoFrame {
    let w = frame.width as usize;
    let h = frame.height as usize;
    if w == 0 || h == 0 {
        return frame.clone();
    }
    let cx = w as f32 * 0.5;
    let cy = h as f32 * 0.5;
    let radius = 0.46 * (w.min(h) as f32);
    if radius <= 0.0 {
        return frame.clone();
    }
    let mut bgra = vec![0u8; frame.bgra.len()];
    for y in 0..h {
        let dy = y as f32 - cy;
        let row = y * w * 4;
        for x in 0..w {
            let dx = x as f32 - cx;
            let dist = (dx * dx + dy * dy).sqrt();
            let dst_idx = row + x * 4;
            if dist < radius {
                let factor = 1.0 - dist / radius;
                let angle = 2.4 * factor * factor;
                let (sin_a, cos_a) = angle.sin_cos();
                let sx = cx + dx * cos_a - dy * sin_a;
                let sy = cy + dx * sin_a + dy * cos_a;
                let px = sample_bilinear(frame, sx, sy);
                bgra[dst_idx..dst_idx + 4].copy_from_slice(&px);
            } else {
                bgra[dst_idx..dst_idx + 4].copy_from_slice(&frame.bgra[dst_idx..dst_idx + 4]);
                bgra[dst_idx + 3] = 255;
            }
        }
    }
    VideoFrame {
        width: frame.width,
        height: frame.height,
        bgra,
        timestamp_100ns: frame.timestamp_100ns,
    }
}

fn apply_bulge(frame: &VideoFrame) -> VideoFrame {
    let w = frame.width as usize;
    let h = frame.height as usize;
    if w == 0 || h == 0 {
        return frame.clone();
    }
    let cx = w as f32 * 0.5;
    let cy = h as f32 * 0.5;
    let radius = 0.48 * (w.min(h) as f32);
    if radius <= 0.0 {
        return frame.clone();
    }
    let mut bgra = vec![0u8; frame.bgra.len()];
    for y in 0..h {
        let dy = y as f32 - cy;
        let row = y * w * 4;
        for x in 0..w {
            let dx = x as f32 - cx;
            let dist = (dx * dx + dy * dy).sqrt();
            let dst_idx = row + x * 4;
            if dist < radius && dist > 0.0 {
                let rn = dist / radius;
                let scale = rn.powf(1.65) / rn;
                let sx = cx + dx * scale;
                let sy = cy + dy * scale;
                let px = sample_bilinear(frame, sx, sy);
                bgra[dst_idx..dst_idx + 4].copy_from_slice(&px);
            } else {
                bgra[dst_idx..dst_idx + 4].copy_from_slice(&frame.bgra[dst_idx..dst_idx + 4]);
                bgra[dst_idx + 3] = 255;
            }
        }
    }
    VideoFrame {
        width: frame.width,
        height: frame.height,
        bgra,
        timestamp_100ns: frame.timestamp_100ns,
    }
}

#[inline]
fn sample_bilinear(frame: &VideoFrame, sx: f32, sy: f32) -> [u8; 4] {
    let w = frame.width as usize;
    let h = frame.height as usize;
    let max_x = (w - 1) as f32;
    let max_y = (h - 1) as f32;
    let x = sx.clamp(0.0, max_x);
    let y = sy.clamp(0.0, max_y);
    let x0 = x.floor() as usize;
    let y0 = y.floor() as usize;
    let x1 = (x0 + 1).min(w - 1);
    let y1 = (y0 + 1).min(h - 1);
    let fx = x - x0 as f32;
    let fy = y - y0 as f32;

    let i00 = (y0 * w + x0) * 4;
    let i10 = (y0 * w + x1) * 4;
    let i01 = (y1 * w + x0) * 4;
    let i11 = (y1 * w + x1) * 4;

    let w00 = (1.0 - fx) * (1.0 - fy);
    let w10 = fx * (1.0 - fy);
    let w01 = (1.0 - fx) * fy;
    let w11 = fx * fy;

    let b = frame.bgra[i00] as f32 * w00
        + frame.bgra[i10] as f32 * w10
        + frame.bgra[i01] as f32 * w01
        + frame.bgra[i11] as f32 * w11;
    let g = frame.bgra[i00 + 1] as f32 * w00
        + frame.bgra[i10 + 1] as f32 * w10
        + frame.bgra[i01 + 1] as f32 * w01
        + frame.bgra[i11 + 1] as f32 * w11;
    let r = frame.bgra[i00 + 2] as f32 * w00
        + frame.bgra[i10 + 2] as f32 * w10
        + frame.bgra[i01 + 2] as f32 * w01
        + frame.bgra[i11 + 2] as f32 * w11;

    [
        b.clamp(0.0, 255.0).round() as u8,
        g.clamp(0.0, 255.0).round() as u8,
        r.clamp(0.0, 255.0).round() as u8,
        255,
    ]
}

#[inline]
fn luma_u8(r: u8, g: u8, b: u8) -> u8 {
    ((77u32 * r as u32 + 150u32 * g as u32 + 29u32 * b as u32) >> 8) as u8
}
