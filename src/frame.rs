use anyhow::{Result, anyhow};
use gpui::RenderImage;
use image::{Frame, ImageBuffer, Rgb, RgbImage, RgbaImage};
use smallvec::smallvec;
use std::io::Cursor;
use std::sync::Arc;

#[derive(Debug, Clone)]
pub struct VideoFrame {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
    pub timestamp_100ns: i64,
}

impl VideoFrame {
    pub fn new_solid(width: u32, height: u32, b: u8, g: u8, r: u8, a: u8) -> Self {
        let pixels = (width as usize) * (height as usize);
        let mut bgra = Vec::with_capacity(pixels * 4);
        for _ in 0..pixels {
            bgra.extend_from_slice(&[b, g, r, a]);
        }
        Self {
            width,
            height,
            bgra,
            timestamp_100ns: 0,
        }
    }

    pub fn synthetic_test_pattern(width: u32, height: u32, frame_index: u64) -> Self {
        let mut bgra = vec![0u8; (width as usize) * (height as usize) * 4];
        let shift = (frame_index % 120) as u32;
        for y in 0..height {
            for x in 0..width {
                let idx = ((y * width + x) as usize) * 4;
                let nx = ((x + shift * 4) % width) as f32 / width.max(1) as f32;
                let ny = y as f32 / height.max(1) as f32;
                let band = (x * 4 / width.max(1)) as u8;
                let (r, g, b) = match band {
                    0 => ((40.0 + nx * 180.0) as u8, (70.0 + ny * 130.0) as u8, 190u8),
                    1 => ((210.0 - ny * 60.0) as u8, (140.0 + nx * 80.0) as u8, 72u8),
                    2 => ((60.0 + ny * 120.0) as u8, (190.0 - nx * 60.0) as u8, 110u8),
                    _ => (
                        (230.0 - nx * 90.0) as u8,
                        (75.0 + ny * 80.0) as u8,
                        (95.0 + ny * 90.0) as u8,
                    ),
                };
                bgra[idx] = b;
                bgra[idx + 1] = g;
                bgra[idx + 2] = r;
                bgra[idx + 3] = 255;
            }
        }
        Self {
            width,
            height,
            bgra,
            timestamp_100ns: (frame_index as i64) * 333_333,
        }
    }

    pub fn to_render_image(&self) -> Option<Arc<RenderImage>> {
        if self.width == 0 || self.height == 0 {
            return None;
        }
        let expected = (self.width as usize) * (self.height as usize) * 4;
        if self.bgra.len() != expected {
            return None;
        }
        let buffer = RgbaImage::from_raw(self.width, self.height, self.bgra.clone())?;
        Some(Arc::new(RenderImage::new(smallvec![Frame::new(buffer)])))
    }

    pub fn to_rgb_image(&self) -> Result<RgbImage> {
        let expected = (self.width as usize) * (self.height as usize) * 4;
        if self.bgra.len() != expected {
            return Err(anyhow!("invalid BGRA frame length"));
        }
        let mut rgb = Vec::with_capacity((self.width as usize) * (self.height as usize) * 3);
        for chunk in self.bgra.as_chunks::<4>().0 {
            rgb.push(chunk[2]);
            rgb.push(chunk[1]);
            rgb.push(chunk[0]);
        }
        ImageBuffer::<Rgb<u8>, Vec<u8>>::from_raw(self.width, self.height, rgb)
            .ok_or_else(|| anyhow!("failed to build RGB image"))
    }

    pub fn from_rgb_image(img: &RgbImage) -> Self {
        let (width, height) = img.dimensions();
        let mut bgra = Vec::with_capacity((width as usize) * (height as usize) * 4);
        for pixel in img.pixels() {
            bgra.push(pixel[2]);
            bgra.push(pixel[1]);
            bgra.push(pixel[0]);
            bgra.push(255);
        }
        Self {
            width,
            height,
            bgra,
            timestamp_100ns: 0,
        }
    }

    pub fn encode_jpeg(&self, quality: u8) -> Result<Vec<u8>> {
        let rgb = self.to_rgb_image()?;
        let mut out = Cursor::new(Vec::new());
        let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality);
        encoder.encode_image(&rgb)?;
        Ok(out.into_inner())
    }

    pub fn decode_jpeg(bytes: &[u8]) -> Result<Self> {
        let decoded = image::load_from_memory(bytes)?.to_rgb8();
        Ok(Self::from_rgb_image(&decoded))
    }

    pub fn downscale_to_width(&self, max_width: u32) -> Self {
        if self.width == 0 || self.height == 0 || self.width <= max_width {
            return self.clone();
        }
        let target_w = max_width.max(1);
        let target_h = ((self.height as u64 * target_w as u64) / self.width as u64).max(1) as u32;
        let mut out = vec![0u8; (target_w as usize) * (target_h as usize) * 4];
        for dy in 0..target_h {
            let sy = (dy as u64 * self.height as u64 / target_h as u64) as u32;
            let src_row = (sy as usize) * (self.width as usize) * 4;
            let dst_row = (dy as usize) * (target_w as usize) * 4;
            for dx in 0..target_w {
                let sx = (dx as u64 * self.width as u64 / target_w as u64) as u32;
                let s_idx = src_row + (sx as usize) * 4;
                let d_idx = dst_row + (dx as usize) * 4;
                out[d_idx..d_idx + 4].copy_from_slice(&self.bgra[s_idx..s_idx + 4]);
            }
        }
        Self {
            width: target_w,
            height: target_h,
            bgra: out,
            timestamp_100ns: self.timestamp_100ns,
        }
    }
}

pub fn compose_strip_2x2(poses: &[VideoFrame; 4]) -> Result<VideoFrame> {
    let cell_w = poses[0].width;
    let cell_h = poses[0].height;
    if cell_w == 0 || cell_h == 0 {
        return Err(anyhow!("cannot compose strip from empty frames"));
    }
    let gap = (cell_w / 64).clamp(8, 20);
    let out_w = cell_w * 2 + gap * 3;
    let out_h = cell_h * 2 + gap * 3;
    let mut out = VideoFrame::new_solid(out_w, out_h, 0xF4, 0xF6, 0xF6, 255);

    let offsets = [
        (gap, gap),
        (gap * 2 + cell_w, gap),
        (gap, gap * 2 + cell_h),
        (gap * 2 + cell_w, gap * 2 + cell_h),
    ];

    for (pose, (ox, oy)) in poses.iter().zip(offsets) {
        let fitted = if pose.width == cell_w && pose.height == cell_h {
            pose.clone()
        } else {
            resize_nearest(pose, cell_w, cell_h)
        };
        for y in 0..cell_h {
            let src_start = (y as usize) * (cell_w as usize) * 4;
            let dst_start = (((oy + y) * out_w + ox) as usize) * 4;
            let row_bytes = (cell_w as usize) * 4;
            out.bgra[dst_start..dst_start + row_bytes]
                .copy_from_slice(&fitted.bgra[src_start..src_start + row_bytes]);
        }
    }

    Ok(out)
}

fn resize_nearest(src: &VideoFrame, dst_w: u32, dst_h: u32) -> VideoFrame {
    let mut bgra = vec![0u8; (dst_w as usize) * (dst_h as usize) * 4];
    for y in 0..dst_h {
        let sy = (y as u64 * src.height as u64 / dst_h as u64) as u32;
        for x in 0..dst_w {
            let sx = (x as u64 * src.width as u64 / dst_w as u64) as u32;
            let s_idx = ((sy * src.width + sx) as usize) * 4;
            let d_idx = ((y * dst_w + x) as usize) * 4;
            bgra[d_idx..d_idx + 4].copy_from_slice(&src.bgra[s_idx..s_idx + 4]);
        }
    }
    VideoFrame {
        width: dst_w,
        height: dst_h,
        bgra,
        timestamp_100ns: src.timestamp_100ns,
    }
}
