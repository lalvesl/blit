use blit_gui::{
    image::ImageFormat,
    loader::{ImageLoader, ImageSink, ImageSource, LoadError, LoadState, SizeHint},
};
use blit_image_native::{Loader, decode};

mod support;

const RGBA_SEED: u64 = 1;
const GRAY_SEED: u64 = 2;
const JPEG_SEED: u64 = 3;

fn rgba_png() -> Vec<u8> {
    support::png_rgba(4, 2, RGBA_SEED)
}

fn gray_png() -> Vec<u8> {
    support::png_gray(3, 3, GRAY_SEED)
}

fn jpeg() -> Vec<u8> {
    support::jpeg_rgb(16, 16, JPEG_SEED, 90)
}

#[cfg(feature = "svg")]
const SVG: &[u8] = include_bytes!("fixtures/icon.svg");

#[test]
fn png_rgba_keeps_straight_alpha() {
    let image = decode(&rgba_png(), SizeHint::default()).unwrap();
    assert_eq!((image.width, image.height), (4, 2));
    assert_eq!(image.format, ImageFormat::Rgba8);
    assert_eq!(image.pixels, support::rgba_pixels(4, 2, RGBA_SEED));
}

#[test]
fn png_grayscale_stays_luma() {
    let image = decode(&gray_png(), SizeHint::default()).unwrap();
    assert_eq!((image.width, image.height), (3, 3));
    assert_eq!(image.format, ImageFormat::Luma8);
    assert_eq!(image.pixels, support::gray_pixels(3, 3, GRAY_SEED));
}

/// asserts a lossy decode is close to the source pixels on average and per channel
fn assert_close(decoded: &[u8], source: &[u8], mean: f64, worst: i32) {
    assert_eq!(decoded.len(), source.len());
    let mut total = 0u64;
    let mut max = 0;
    for (a, b) in decoded.iter().zip(source) {
        let diff = (i32::from(*a) - i32::from(*b)).abs();
        total += diff as u64;
        max = max.max(diff);
    }
    let average = total as f64 / decoded.len() as f64;
    assert!(average <= mean && max <= worst, "mean {average}, worst {max}");
}

#[test]
fn jpeg_decodes_a_gradient() {
    let image = decode(&jpeg(), SizeHint::default()).unwrap();
    assert_eq!((image.width, image.height), (16, 16));
    assert_eq!(image.format, ImageFormat::Rgb8);
    assert_close(&image.pixels, &support::rgb_pixels(16, 16, JPEG_SEED), 6.0, 60);
    let top = &image.pixels[..3];
    let bottom = &image.pixels[15 * 16 * 3..15 * 16 * 3 + 3];
    assert!(top[0] > 200 && top[2] < 60, "{top:?}");
    assert!(bottom[2] > 200 && bottom[0] < 60, "{bottom:?}");
}

#[test]
fn garbage_is_invalid() {
    assert_eq!(decode(b"not an image", SizeHint::default()), Err(LoadError::Invalid));
    assert_eq!(decode(&rgba_png()[..20], SizeHint::default()), Err(LoadError::Invalid));
}

// 4K images are encoded in the test: the encoders are optimised in the dev
// profile (see the workspace manifest) so this stays in the low seconds
const UHD: (u32, u32) = (3840, 2160);

#[test]
fn uhd_png_decodes_exactly() {
    let started = std::time::Instant::now();
    let bytes = support::png_rgba(UHD.0, UHD.1, 4);
    let encoded = started.elapsed();
    let image = decode(&bytes, SizeHint::default()).unwrap();
    eprintln!("uhd png: encode {encoded:?}, total {:?}", started.elapsed());
    assert_eq!((image.width, image.height), UHD);
    assert_eq!(image.format, ImageFormat::Rgba8);
    assert!(image.pixels == support::rgba_pixels(UHD.0, UHD.1, 4));
}

#[test]
fn uhd_jpeg_decodes_close() {
    let started = std::time::Instant::now();
    let bytes = support::jpeg_rgb(UHD.0, UHD.1, 5, 90);
    let encoded = started.elapsed();
    let image = decode(&bytes, SizeHint::default()).unwrap();
    eprintln!("uhd jpeg: encode {encoded:?}, total {:?}", started.elapsed());
    assert_eq!((image.width, image.height), UHD);
    assert_eq!(image.format, ImageFormat::Rgb8);
    assert_close(&image.pixels, &support::rgb_pixels(UHD.0, UHD.1, 5), 6.0, 60);
}

#[cfg(feature = "svg")]
mod svg {
    use blit::Size;

    use super::*;

    fn hint(width: u32, height: u32) -> SizeHint {
        SizeHint {
            physical: Some(Size::new(width, height)),
        }
    }

    #[test]
    fn rasterises_to_the_hint_keeping_aspect() {
        let image = decode(SVG, hint(80, 80)).unwrap();
        assert_eq!((image.width, image.height), (80, 40));
        assert_eq!(image.format, ImageFormat::Rgba8Premultiplied);
        assert_eq!(&image.pixels[..4], &[255, 0, 0, 255]);
        let natural = decode(SVG, SizeHint::default()).unwrap();
        assert_eq!((natural.width, natural.height), (20, 10));
    }

    #[test]
    fn loader_caches_by_source_and_size() {
        let mut loader = Loader::default();
        let mut sink = Sink::default();
        let bytes: std::rc::Rc<[u8]> = SVG.into();
        let small = loader.load(ImageSource::Bytes(bytes.clone()), hint(40, 40));
        let again = loader.load(ImageSource::Bytes(SVG.into()), hint(40, 40));
        let same_bucket = loader.load(ImageSource::Bytes(bytes.clone()), hint(41, 41));
        let large = loader.load(ImageSource::Bytes(bytes), hint(160, 160));
        assert!(small.same(&again));
        assert!(small.same(&same_bucket));
        assert!(!small.same(&large));
        assert_eq!(loader.cached(), 2);
        wait(&mut loader, &mut sink, 2);
        assert_eq!(small.handle().unwrap().size(), Size::new(48, 24));
        assert_eq!(large.handle().unwrap().size(), Size::new(160, 80));
        let hit = loader.load(ImageSource::Bytes(SVG.into()), hint(40, 40));
        assert!(hit.same(&small));
        assert_eq!(sink.created, 2);
        assert_eq!(loader.poll(&mut sink), 0);
    }

    #[test]
    fn bitmap_ignores_the_hint() {
        let mut loader = Loader::default();
        let first = loader.load(ImageSource::Bytes(rgba_png().into()), hint(10, 10));
        let second = loader.load(ImageSource::Bytes(rgba_png().into()), hint(99, 99));
        assert!(first.same(&second));
    }
}

#[derive(Default)]
struct Sink {
    created: usize,
    next: u32,
}

impl ImageSink for Sink {
    fn create_image(&mut self, data: blit_gui::image::ImageData) -> blit_gui::image::ImageHandle {
        self.created += 1;
        self.next += 1;
        blit_gui::image::ImageHandle::new(self.next.into(), data.size)
    }
}

fn wait(loader: &mut Loader, sink: &mut Sink, count: usize) {
    let mut resolved = 0;
    for _ in 0..500 {
        resolved += loader.poll(sink);
        if resolved >= count {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("loads did not finish");
}

#[test]
fn loader_delivers_through_the_sink() {
    let mut loader = Loader::default();
    let mut sink = Sink::default();
    let ticket = loader.load(ImageSource::Bytes(rgba_png().into()), SizeHint::default());
    assert_eq!(ticket.state(), LoadState::Pending);
    let failed = loader.load(ImageSource::Bytes(b"nope".as_slice().into()), SizeHint::default());
    let missing = loader.load(ImageSource::Url("/no/such/file.png".into()), SizeHint::default());
    wait(&mut loader, &mut sink, 3);
    assert_eq!(ticket.handle().unwrap().size(), blit::Size::new(4, 2));
    assert_eq!(failed.state(), LoadState::Failed(LoadError::Invalid));
    assert_eq!(missing.state(), LoadState::Failed(LoadError::Unavailable));
    assert_eq!(sink.created, 1);
}

#[test]
fn url_sources_read_files_and_trim_drops_unused_entries() {
    let file = support::TempFile::new("gradient.jpg", &jpeg());
    let path = file.0.to_str().unwrap().to_owned();
    let mut loader = Loader::default();
    let mut sink = Sink::default();
    let ticket = loader.load(ImageSource::Url(path), SizeHint::default());
    wait(&mut loader, &mut sink, 1);
    assert!(ticket.handle().is_some());
    loader.trim();
    assert_eq!(loader.cached(), 1);
    drop(ticket);
    loader.trim();
    assert_eq!(loader.cached(), 0);
}

#[test]
fn waker_runs_when_a_result_is_ready() {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    let wakes = Arc::new(AtomicUsize::new(0));
    let mut loader = Loader::new({
        let wakes = wakes.clone();
        move || {
            wakes.fetch_add(1, Ordering::SeqCst);
        }
    });
    let mut sink = Sink::default();
    loader.load(ImageSource::Bytes(rgba_png().into()), SizeHint::default());
    wait(&mut loader, &mut sink, 1);
    assert_eq!(wakes.load(Ordering::SeqCst), 1);
}

#[test]
fn identical_bytes_in_another_buffer_hit_the_cache() {
    let mut loader = Loader::default();
    let first = loader.load(ImageSource::Bytes(rgba_png().into()), SizeHint::default());
    let second = loader.load(ImageSource::Bytes(rgba_png().into()), SizeHint::default());
    let other = loader.load(ImageSource::Bytes(gray_png().into()), SizeHint::default());
    assert!(first.same(&second));
    assert!(!first.same(&other));
}

#[test]
fn many_loads_share_a_bounded_pool() {
    let mut loader = Loader::default();
    let mut sink = Sink::default();
    let tickets: Vec<_> = (0..64)
        .map(|index| {
            let mut bytes = jpeg();
            bytes.extend_from_slice(&[0; 2][..index % 2]);
            bytes.push(index as u8);
            loader.load(ImageSource::Bytes(bytes.into()), SizeHint::default())
        })
        .collect();
    wait(&mut loader, &mut sink, 64);
    assert!(tickets.iter().all(|ticket| ticket.handle().is_some()));
}

#[test]
fn headers_claiming_huge_sizes_are_too_large() {
    let png = support::png_claiming(16_000, 16_000);
    assert_eq!(decode(&png, SizeHint::default()), Err(LoadError::TooLarge));
    let jpeg = support::jpeg_claiming(16_000, 16_000);
    assert_eq!(decode(&jpeg, SizeHint::default()), Err(LoadError::TooLarge));
}
