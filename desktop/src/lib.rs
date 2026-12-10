//! runs blit in a native window
//!
//! supports wayland on linux, macos, and windows
//!
//! implement [`Application`] and pass it to [`run`]
//!
//! use [`Session::pump`] when the application owns its loop
//!
//! pick a renderer with a feature
//!
//! - `cpu` renders on the cpu with [`cpu::Backend`]
//! - `wgpu` renders with wgpu with [`wgpu::Backend`]
//!
//! the default `accesskit` feature exposes the semantic tree to screen readers while one is attached.
//! on linux it pulls in a D-Bus stack (`zbus` and `atspi`, through `accesskit_unix`) that every
//! build of the crate then compiles; depend on this crate with `default-features = false` to leave
//! it out
//!
//! # custom context
//!
//! wrap [`DesktopContext`] in your own struct, implement [`AsMut<DesktopContext<G>>`](AsMut) and
//! [`blit::Context`], and forward the [`blit`](blit#context) capability traits your widgets use

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
compile_error!("blit-desktop currently supports Linux, macOS, and Windows only");

pub use blit_executor::{Borrow, Project, TaskCx, TaskId, TaskScope};
pub use winit;

pub use self::{
    context::DesktopContext,
    event_loop::{Session, run},
    zoom::ZoomControls,
};
pub use blit_gui::scale::Scales;

#[cfg(feature = "accesskit")]
mod access;
mod clipboard;
mod context;
#[cfg(feature = "cpu")]
pub mod cpu;
mod event_loop;
mod zoom;
#[cfg(feature = "wgpu")]
pub mod wgpu;

use std::{error::Error, fmt, time::Instant};

use blit::{LogicalRect, Rect};
use blit_gui::{
    image::{ImageData, ImageError, ImageHandle},
    style::BorderRadius,
};
use blit_profile::FrameProfiler;
use winit::{
    dpi::PhysicalSize,
    event_loop::{EventLoopClosed, EventLoopProxy as WinitEventLoopProxy},
};

/// lends a graphics backend to an [`ImageLoader`](blit_gui::loader::ImageLoader)
pub struct GraphicsSink<'a, G: ?Sized>(pub &'a mut G);

impl<G: GraphicsBackend + ?Sized> blit_gui::loader::ImageSink for GraphicsSink<'_, G> {
    fn create_image(&mut self, data: ImageData) -> ImageHandle {
        self.0.create_image(data)
    }
}

pub type GraphicsError = Box<dyn Error>;

pub trait GraphicsBackend: blit_gui::Context + 'static {
    fn create_image(&mut self, data: ImageData) -> ImageHandle;

    /// replaces all pixels of an image, keeping its handle
    ///
    /// size, format and texture rectangle must match the original
    /// static pixels are copied to owned storage by the cpu backend
    fn update_image(&mut self, image: &ImageHandle, data: ImageData) -> Result<(), ImageError>;

    /// replaces the pixels inside `region`, given in source pixel coordinates
    fn update_image_region(
        &mut self,
        image: &ImageHandle,
        region: Rect<u32>,
        pixels: &[u8],
        stride_bytes: usize,
    ) -> Result<(), ImageError>;

    fn resize(&mut self, size: PhysicalSize<u32>) -> Result<(), GraphicsError>;

    fn set_scale(&mut self, scale: f32);

    fn push_clip(&mut self, area: LogicalRect, radius: BorderRadius);

    fn pop_clip(&mut self);

    /// registers backend specific stages with the frame profiler
    fn register_profiler(&mut self, _profiler: &mut FrameProfiler) {}

    /// clears pending inputs before a new frame
    fn reset_frame(&mut self);

    /// returns whether a frame was presented
    ///
    /// request a redraw before returning false to retry without new input
    fn render(&mut self, profiler: &mut FrameProfiler, started_at: Instant) -> Result<bool, GraphicsError>;
}

/// sends application input to the desktop event loop
pub struct EventLoopProxy<T: 'static> {
    inner: WinitEventLoopProxy<event_loop::Event<T>>,
}

impl<T> Clone for EventLoopProxy<T> {
    fn clone(&self) -> Self {
        Self {
            inner: self.inner.clone(),
        }
    }
}

impl<T> EventLoopProxy<T> {
    pub fn send_event(&self, input: T) -> Result<(), EventLoopClosed<T>> {
        self.inner
            .send_event(event_loop::Event::Input(input))
            .map_err(|error| match error.0 {
                event_loop::Event::Input(input) => EventLoopClosed(input),
                event_loop::Event::TasksReady | event_loop::Event::Paste(_) => unreachable!(),
                #[cfg(feature = "accesskit")]
                event_loop::Event::Access(_) => unreachable!(),
            })
    }
}

pub trait Application: Sized + 'static {
    type Input: Send + 'static;
    type Graphics: GraphicsBackend;
    type Context: blit::Context<Scalar = f32> + AsMut<DesktopContext<Self::Graphics>>;

    /// receives a value sent through the [`EventLoopProxy`]
    fn input(&mut self, input: Self::Input);

    /// builds the ui for a frame
    fn build(&mut self, ui: blit::Ui<'_, Self::Context>);
}

#[derive(Debug)]
pub enum RunError {
    EventLoop(winit::error::EventLoopError),
    Window(winit::error::OsError),
    Graphics(GraphicsError),
}

impl fmt::Display for RunError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EventLoop(error) => error.fmt(formatter),
            Self::Window(error) => error.fmt(formatter),
            Self::Graphics(error) => error.fmt(formatter),
        }
    }
}

impl Error for RunError {}

impl From<winit::error::EventLoopError> for RunError {
    fn from(error: winit::error::EventLoopError) -> Self {
        Self::EventLoop(error)
    }
}

impl From<winit::error::OsError> for RunError {
    fn from(error: winit::error::OsError) -> Self {
        Self::Window(error)
    }
}

impl From<GraphicsError> for RunError {
    fn from(error: GraphicsError) -> Self {
        Self::Graphics(error)
    }
}
