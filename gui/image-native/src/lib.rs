//! native decoding of png, jpeg and svg for [`blit_gui::loader::ImageLoader`]
//!
//! decoders sit behind the `png`, `jpeg` and `svg` features. Decoding runs on worker threads;
//! [`Loader::poll`] hands the pixels to a renderer on the thread that owns it.

mod decode;
mod loader;
#[cfg(feature = "svg")]
mod svg;

pub use decode::{Decoded, MAX_PIXELS, decode};
pub use loader::Loader;
