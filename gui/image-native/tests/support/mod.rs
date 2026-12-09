//! deterministic test images, encoded at test time from a seeded generator

use std::path::PathBuf;

/// splitmix64, enough for reproducible test pixels
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    pub fn fill(&mut self, bytes: &mut [u8]) {
        for chunk in bytes.chunks_mut(8) {
            let word = self.next().to_le_bytes();
            chunk.copy_from_slice(&word[..chunk.len()]);
        }
    }
}

/// random straight-alpha rgba pixels
pub fn rgba_pixels(width: u32, height: u32, seed: u64) -> Vec<u8> {
    let mut pixels = vec![0; width as usize * height as usize * 4];
    Rng::new(seed).fill(&mut pixels);
    pixels
}

/// random single-channel pixels
pub fn gray_pixels(width: u32, height: u32, seed: u64) -> Vec<u8> {
    let mut pixels = vec![0; width as usize * height as usize];
    Rng::new(seed).fill(&mut pixels);
    pixels
}

/// smooth rgb pixels: red at the top to blue at the bottom, with a seeded
/// green level and a little noise, so lossy coding stays within a tolerance
pub fn rgb_pixels(width: u32, height: u32, seed: u64) -> Vec<u8> {
    let mut rng = Rng::new(seed);
    let green = (rng.next() % 128) as u32;
    let mut pixels = Vec::with_capacity(width as usize * height as usize * 3);
    for y in 0..height {
        let t = if height > 1 { y * 255 / (height - 1) } else { 0 };
        for _ in 0..width {
            let noise = (rng.next() % 5) as i32 - 2;
            let clamp = |value: i32| (value + noise).clamp(0, 255) as u8;
            pixels.extend([clamp(255 - t as i32), clamp(green as i32), clamp(t as i32)]);
        }
    }
    pixels
}

fn png(width: u32, height: u32, color: png::ColorType, pixels: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(color);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(pixels).unwrap();
    writer.finish().unwrap();
    out
}

/// encodes `rgba_pixels(width, height, seed)` as a png
pub fn png_rgba(width: u32, height: u32, seed: u64) -> Vec<u8> {
    png(width, height, png::ColorType::Rgba, &rgba_pixels(width, height, seed))
}

/// encodes `gray_pixels(width, height, seed)` as a png
pub fn png_gray(width: u32, height: u32, seed: u64) -> Vec<u8> {
    png(
        width,
        height,
        png::ColorType::Grayscale,
        &gray_pixels(width, height, seed),
    )
}

/// encodes `rgb_pixels(width, height, seed)` as a jpeg
pub fn jpeg_rgb(width: u32, height: u32, seed: u64, quality: u8) -> Vec<u8> {
    let mut out = Vec::new();
    jpeg_encoder::Encoder::new(&mut out, quality)
        .encode(
            &rgb_pixels(width, height, seed),
            width as u16,
            height as u16,
            jpeg_encoder::ColorType::Rgb,
        )
        .unwrap();
    out
}

/// a file in the temp dir that is removed on drop
pub struct TempFile(pub PathBuf);

impl TempFile {
    pub fn new(name: &str, bytes: &[u8]) -> Self {
        let path = std::env::temp_dir().join(format!("blit-image-native-{}-{name}", std::process::id()));
        std::fs::write(&path, bytes).unwrap();
        Self(path)
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}
