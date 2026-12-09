use blit_gui::{
    image::ImageFormat,
    loader::{LoadError, SizeHint},
};
use resvg::{tiny_skia, usvg};

use crate::Decoded;

/// the longest side a rasterised svg may have
const MAX_SIDE: f32 = 8192.0;

/// rasterises svg at the hinted physical size, keeping its aspect ratio, or at its own size without a hint
///
/// text is not rendered because no fonts are loaded
pub(crate) fn rasterize(bytes: &[u8], hint: SizeHint) -> Result<Decoded, LoadError> {
    let tree = usvg::Tree::from_data(bytes, &usvg::Options::default(), &usvg::Resolvers::default())
        .map_err(|_| LoadError::Invalid)?;
    let natural = tree.size();
    let mut scale = match hint.physical {
        Some(size) => (size.width as f32 / natural.width()).min(size.height as f32 / natural.height()),
        None => 1.0,
    };
    scale = scale.min(MAX_SIDE / natural.width().max(natural.height()));
    let width = (natural.width() * scale).ceil().max(1.0) as u32;
    let height = (natural.height() * scale).ceil().max(1.0) as u32;
    let mut pixmap = tiny_skia::Pixmap::new(width, height).ok_or(LoadError::Invalid)?;
    let transform = tiny_skia::Transform::from_scale(width as f32 / natural.width(), height as f32 / natural.height());
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    Ok(Decoded {
        width,
        height,
        format: ImageFormat::Rgba8Premultiplied,
        pixels: pixmap.take(),
    })
}
