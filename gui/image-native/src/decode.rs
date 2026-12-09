use blit_gui::{
    image::{ImageData, ImageFormat, ImagePixels},
    loader::{LoadError, SizeHint},
};

/// pixels of a decoded image
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decoded {
    pub width: u32,
    pub height: u32,
    pub format: ImageFormat,
    pub pixels: Vec<u8>,
}

impl Decoded {
    pub fn into_image_data(self) -> ImageData {
        ImageData::new(
            ImagePixels::Owned(self.pixels.into()),
            self.format,
            self.width,
            self.height,
        )
    }
}

const PNG: &[u8] = &[0x89, b'P', b'N', b'G'];
const JPEG: &[u8] = &[0xff, 0xd8, 0xff];

/// returns true when the bytes look like svg text
pub(crate) fn is_svg(bytes: &[u8]) -> bool {
    let head = &bytes[..bytes.len().min(1024)];
    let head = head.trim_ascii_start();
    head.starts_with(b"<svg")
        || head.starts_with(b"<?xml")
        || head.starts_with(b"<!--")
        || head.starts_with(b"<!DOCTYPE svg")
}

/// decodes encoded bytes, detecting png, jpeg and svg by content
///
/// `hint` only affects svg, which is scaled to fit inside its physical size
pub fn decode(bytes: &[u8], hint: SizeHint) -> Result<Decoded, LoadError> {
    if bytes.starts_with(PNG) {
        png(bytes)
    } else if bytes.starts_with(JPEG) {
        jpeg(bytes)
    } else if is_svg(bytes) {
        svg(bytes, hint)
    } else {
        Err(LoadError::Invalid)
    }
}

#[cfg(not(feature = "png"))]
fn png(_: &[u8]) -> Result<Decoded, LoadError> {
    Err(LoadError::Unsupported)
}

#[cfg(not(feature = "jpeg"))]
fn jpeg(_: &[u8]) -> Result<Decoded, LoadError> {
    Err(LoadError::Unsupported)
}

#[cfg(not(feature = "svg"))]
fn svg(_: &[u8], _: SizeHint) -> Result<Decoded, LoadError> {
    Err(LoadError::Unsupported)
}

#[cfg(feature = "svg")]
fn svg(bytes: &[u8], hint: SizeHint) -> Result<Decoded, LoadError> {
    crate::svg::rasterize(bytes, hint)
}

#[cfg(feature = "png")]
fn png(bytes: &[u8]) -> Result<Decoded, LoadError> {
    use zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions};
    use zune_png::PngDecoder;

    let options = DecoderOptions::default().png_set_strip_to_8bit(true);
    let mut decoder = PngDecoder::new_with_options(ZCursor::new(bytes), options);
    let pixels = decoder.decode_raw().map_err(|_| LoadError::Invalid)?;
    let (width, height) = decoder.dimensions().ok_or(LoadError::Invalid)?;
    let (format, pixels) = match decoder.colorspace().ok_or(LoadError::Invalid)? {
        ColorSpace::Luma => (ImageFormat::Luma8, pixels),
        ColorSpace::LumaA => (
            ImageFormat::Rgba8,
            pixels
                .chunks_exact(2)
                .flat_map(|pixel| [pixel[0], pixel[0], pixel[0], pixel[1]])
                .collect(),
        ),
        ColorSpace::RGB => (ImageFormat::Rgb8, pixels),
        ColorSpace::RGBA => (ImageFormat::Rgba8, pixels),
        _ => return Err(LoadError::Unsupported),
    };
    Ok(Decoded {
        width: width as u32,
        height: height as u32,
        format,
        pixels,
    })
}

#[cfg(feature = "jpeg")]
fn jpeg(bytes: &[u8]) -> Result<Decoded, LoadError> {
    use zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions};
    use zune_jpeg::JpegDecoder;

    let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGB);
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(bytes), options);
    let pixels = decoder.decode().map_err(|_| LoadError::Invalid)?;
    let info = decoder.info().ok_or(LoadError::Invalid)?;
    Ok(Decoded {
        width: u32::from(info.width),
        height: u32::from(info.height),
        format: ImageFormat::Rgb8,
        pixels,
    })
}
