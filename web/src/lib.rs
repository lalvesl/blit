//! runs blit in a browser
//!
//! the counterpart of `blit-desktop`: it owns a canvas, the frame loop, input and presentation.
//! call [`run`] with the canvas, a [`WebConfig`] and a closure that builds the ui
//!
//! # page
//!
//! the page sizes the canvas with css and this crate matches its pixel buffer to it, so give it a
//! size that does not depend on its own width and height, such as `width: 100vw; height: 100vh`
//!
//! # frames
//!
//! a frame is drawn with `requestAnimationFrame` while something animates or input is waiting,
//! with a `setTimeout` until the next blit timer otherwise, and not at all when idle. the cpu
//! renderer draws into a buffer and the damaged part of it is copied to the canvas
//!
//! # text
//!
//! text uses the browser's canvas 2d by default ([`CanvasText`]), which keeps the wasm small and
//! uses the system fonts. register web fonts with [`WebConfig::fonts`] or pass your own
//! [`TextSystem`](blit_gui::text::TextSystem) with [`TextBackend::Custom`]
//!
//! a canvas cannot take text, input methods or open an on-screen keyboard. while a text widget is
//! focused, report it with [`WebContext::text_field`] and a hidden `<textarea>` takes focus at the
//! caret. input method composition is committed when it ends, there is no preedit display yet
//!
//! # clipboard
//!
//! copying writes `navigator.clipboard`, pasting reads the `paste` event, so both need a user gesture

#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

mod context;
mod keys;
mod layout;
mod video;

pub use self::context::{EnterKey, InputMode, TextField, WebContext};

#[cfg(target_arch = "wasm32")]
mod clipboard;
#[cfg(target_arch = "wasm32")]
mod events;
#[cfg(target_arch = "wasm32")]
mod host;
#[cfg(target_arch = "wasm32")]
mod ime;
#[cfg(target_arch = "wasm32")]
mod text;
#[cfg(target_arch = "wasm32")]
mod video_dom;

#[cfg(target_arch = "wasm32")]
pub use self::{
    run::run,
    text::{CanvasText, Epoch},
};
#[cfg(target_arch = "wasm32")]
mod run;

use blit_gui::{color::Color, text::TextSystem};

/// how [`run`] draws text
#[derive(Default)]
pub enum TextBackend {
    /// the browser's canvas 2d text
    #[default]
    Canvas,
    Custom(Box<dyn TextSystem>),
}

/// a web font, registered with a `FontFace` and used by the [`FontId`](blit_gui::text::FontId) of its index
pub struct FontSource {
    pub family: String,
    pub data: Vec<u8>,
    /// a `font-weight` descriptor, such as `400` or `100 900` for a variable font
    pub weight: String,
    pub italic: bool,
}

impl FontSource {
    pub fn new(family: impl Into<String>, data: impl Into<Vec<u8>>) -> Self {
        Self {
            family: family.into(),
            data: data.into(),
            weight: "normal".into(),
            italic: false,
        }
    }

    pub fn weight(mut self, weight: impl Into<String>) -> Self {
        self.weight = weight.into();
        self
    }

    pub fn italic(mut self, italic: bool) -> Self {
        self.italic = italic;
        self
    }
}

pub struct WebConfig {
    pub text: TextBackend,
    /// fonts to register, text with a later [`FontId`](blit_gui::text::FontId) than these uses the system font
    pub fonts: Vec<FontSource>,
    /// the color of the canvas before the ui paints
    pub background: Color,
    pub renderer: blit_cpu::RendererConfig,
}

impl Default for WebConfig {
    fn default() -> Self {
        Self {
            text: TextBackend::default(),
            fonts: Vec::new(),
            background: Color::BLACK,
            renderer: blit_cpu::RendererConfig::default(),
        }
    }
}
