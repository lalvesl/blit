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
//! # waking the app from outside
//!
//! a page that draws only when something changed has to be told about changes that are not input: a `fetch` that
//! finishes, a web socket message, an interval of the page. [`run_with_input`] returns a [`WebProxy`], the counterpart
//! of the desktop `EventLoopProxy`: [`WebProxy::send`] hands the app a value and draws a frame,
//! [`WebProxy::request_frame`] only draws one. both are cheap and safe from closures of the browser and from
//! `wasm_bindgen_futures::spawn_local`, and clone freely, but they live on the page's thread (not `Send`).
//! [`run`] apps get a [`Waker`] from [`WebContext::waker`] to do the second
//!
//! ```ignore
//! let proxy = blit_web::run_with_input(
//!     canvas,
//!     WebConfig::default(),
//!     // runs at the start of the frame the proxy asked for, with the values sent since the last frame
//!     { let state = state.clone(); move |text: String| state.borrow_mut().body = Some(text) },
//!     { let state = state.clone(); move |ui| app::build(ui, &state.borrow()) },
//! )?;
//! wasm_bindgen_futures::spawn_local(async move {
//!     let body = fetch_text("/data.json").await; // any future of the page
//!     let _ = proxy.send(body); // the frame follows
//! });
//! ```
//!
//! an app that refreshes itself on a schedule needs no proxy: `ui.timer(Duration)` or `ui.interval(Duration)` in the
//! build wakes the page at the deadline, with no frame between deadlines. use the proxy for what the page learns
//! from outside
//!
//! # text
//!
//! text uses the browser's canvas 2d by default ([`CanvasText`]), which keeps the wasm small and
//! uses the system fonts. register web fonts with [`WebConfig::fonts`] or pass your own
//! [`TextSystem`](blit_gui::text::TextSystem) with [`TextBackend::Custom`]
//!
//! a canvas cannot take text, input methods or open an on-screen keyboard. while a text input is
//! focused, the request it makes through `Tree::text_input` moves a hidden `<textarea>` to its caret and
//! gives it focus, with the keyboard layout of its `InputMode` and the text and selection of the input,
//! and a password uses an `<input type=password>` that is never given its text. input method composition
//! reaches the input as `Input::Composition`
//!
//! # forms
//!
//! a text input that carries `blit::FormMeta` (the `form` setter of the text input widget) gets a real
//! `<input>` or `<textarea>` inside a real `<form>`, one form per group, laid over the drawn field and transparent.
//! browsers see a form with names, `autocomplete` tokens and types, so autofill, password managers and the platform
//! keyboard work, and what a browser fills reaches the field as `Action::SetText`. the app submits a group with
//! `Ui::submit_form`, which submits the form for real so that a password manager offers to save. see RFC 0017
//!
//! # clipboard
//!
//! copying writes `navigator.clipboard`, pasting reads the `paste` event, so both need a user gesture
//!
//! # accessibility
//!
//! a canvas is opaque to screen readers. [`WebConfig::accessibility`] mirrors the semantic tree
//! of the ui (`blit::Semantics`) as transparent dom elements laid over the canvas, with ARIA roles
//! and states, and sends what assistive technology does to them back as `Input::Action`. browsers do
//! not say whether a screen reader is attached, so pick [`Accessibility::OnDemand`], which offers a
//! hidden button to enable it, or switch it with [`WebContext::set_accessibility`] from your own
//! setting. text inputs become real `<input>` elements, a `PASSWORD` node an `<input type=password>`.
//! with the mirror on, a focused node that has a mirror input takes the keyboard and input method
//! itself, so the hidden field is not used for it. editing shortcuts stay with the browser,
//! only enter and escape reach blit as keys

#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

mod access;
mod context;
mod formsync;
mod keys;
mod layout;
mod present;
mod proxy;
mod video;
mod wheel;

#[cfg(target_arch = "wasm32")]
pub use self::proxy::{Waker, WebProxy};
pub use self::{context::WebContext, proxy::Closed};

#[cfg(target_arch = "wasm32")]
mod clipboard;
#[cfg(target_arch = "wasm32")]
mod events;
#[cfg(target_arch = "wasm32")]
mod forms;
#[cfg(target_arch = "wasm32")]
mod host;
#[cfg(target_arch = "wasm32")]
mod image;
#[cfg(target_arch = "wasm32")]
mod ime;
#[cfg(target_arch = "wasm32")]
mod mirror;
#[cfg(target_arch = "wasm32")]
mod preferences;
#[cfg(feature = "frame-stats")]
mod profile;
#[cfg(target_arch = "wasm32")]
mod text;
#[cfg(target_arch = "wasm32")]
mod video_dom;

#[cfg(target_arch = "wasm32")]
pub use self::{
    run::{run, run_with_input},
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
    /// the font file, empty when the font comes from [`FontSource::url`]
    pub data: Vec<u8>,
    /// a url the browser fetches, decodes and caches itself (woff2 works), used instead of `data` when set
    pub url: Option<String>,
    /// draw nothing in this family until it has loaded, or until loading has failed, for icon fonts whose
    /// codepoints the fallback font shows as boxes
    ///
    /// each character of a plain text run in the family is replaced by an em space, so the advance is kept and
    /// nothing is drawn. it does not apply to rich text spans, only to fonts with an index below 64, and it
    /// assumes the characters are in the basic multilingual plane (private use `U+E000..U+F8FF`, 3 bytes in
    /// UTF-8 like the em space). characters outside it are not supported
    pub hide_until_loaded: bool,
    /// a `font-weight` descriptor, such as `400` or `100 900` for a variable font
    pub weight: String,
    pub italic: bool,
}

impl FontSource {
    pub fn new(family: impl Into<String>, data: impl Into<Vec<u8>>) -> Self {
        Self {
            family: family.into(),
            data: data.into(),
            url: None,
            hide_until_loaded: false,
            weight: "normal".into(),
            italic: false,
        }
    }

    /// a font the browser fetches from `url`, text uses the fallback font until it arrives
    ///
    /// a failed fetch is logged to the console once and counts as loaded: text keeps the fallback font and a
    /// [`hide_until_loaded`](FontSource::hide_until_loaded) family is drawn with whatever the browser has for it.
    /// pair it with a `<link rel="preload" as="font" crossorigin>` to start the
    /// download before the wasm runs
    pub fn url(family: impl Into<String>, url: impl Into<String>) -> Self {
        Self {
            url: Some(url.into()),
            ..Self::new(family, Vec::new())
        }
    }

    /// whether text in this family draws nothing until the font has loaded, see [`FontSource::hide_until_loaded`]
    pub fn hide_until_loaded(mut self, hide: bool) -> Self {
        self.hide_until_loaded = hide;
        self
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
    pub accessibility: Accessibility,
    /// the zoom and text scale to start with, see [`WebContext::scales`]
    pub scales: blit_gui::scale::Scales,
}

impl Default for WebConfig {
    fn default() -> Self {
        Self {
            text: TextBackend::default(),
            fonts: Vec::new(),
            background: Color::BLACK,
            renderer: blit_cpu::RendererConfig::default(),
            accessibility: Accessibility::default(),
            scales: blit_gui::scale::Scales::IDENTITY,
        }
    }
}

/// whether the page carries a dom mirror of the semantic tree for assistive technology
///
/// browsers give no reliable signal that a screen reader is attached, so the mirror is off unless
/// the app asks. it costs a dom element per described node and some work each frame
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Accessibility {
    #[default]
    Off,
    /// a visually hidden "Enable accessibility" button before the canvas turns the mirror on when
    /// a screen reader user activates it, the way Flutter does
    OnDemand,
    On,
}
