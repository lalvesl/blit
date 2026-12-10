//! 2d drawing primitives and display lists for blit

#![no_std]

extern crate alloc;

pub mod blur;
pub mod clear;
pub mod color;
pub mod damage;
pub mod display_list;
pub mod image;
pub mod loader;
pub mod mesh;
pub mod path;
pub mod rectangle;
pub mod scale;
pub mod shadow;
pub mod style;
pub mod text;
pub mod video;

use crate::text::TextSystem;

pub trait Context: blit::Context<Scalar = f32> + blit::HasFrameStore {
    fn text(&mut self) -> &mut dyn TextSystem;

    /// lets the host display `video` itself in `area`, returns false when it cannot
    ///
    /// the [`Video`](video::Video) widget paints the frames of the video as an image
    /// when this returns false
    fn place_video(
        &mut self,
        video: &video::VideoHandle,
        area: blit::LogicalRect,
        fit: image::ImageFit,
        mode: video::VideoMode,
    ) -> bool {
        let _ = (video, area, fit, mode);
        false
    }
}
