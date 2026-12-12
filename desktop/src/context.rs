use std::sync::Arc;

use blit::{LogicalRect, Paint, Sides};
use blit_gui::{scale::Scales, text::TextSystem};
use blit_profile::FrameProfiler;
use winit::window::Window;

use crate::{GraphicsBackend, ZoomControls, clipboard::Clipboard};

pub struct DesktopContext<G> {
    pub profiler: FrameProfiler,
    pub graphics: G,
    pub window: Arc<Window>,
    /// set by the window close request or by the app to exit after the frame
    /// clear inside [`Application::build`](crate::Application::build) to cancel closing
    pub quit: bool,
    /// zoom and text scale applied before the next frame
    /// zoom multiplies the window scale factor and text scale multiplies every font size
    pub scales: Scales,
    /// keyboard bindings that change the zoom
    pub zoom_controls: ZoomControls,
    /// logical insets of the window covered by notches, rounded corners and system bars
    /// zero where the platform reports nothing, which is every platform on winit 0.30
    /// hosts that learn the insets from the platform, such as through jni on android, write them here
    pub safe_area: Sides<f32>,
    /// logical height of the window covered by the on-screen keyboard, zero when hidden or unknown
    pub keyboard_inset: f32,
    /// what the latest frame cost, by phase, see [`blit::stats::FrameStats`]
    ///
    /// the clock is an `Instant`, `raster_ns` is the graphics backend's whole `render`, presenting included, and the
    /// commands, damage and presented pixels are not filled
    #[cfg(feature = "frame-stats")]
    pub frame_stats: blit::stats::FrameStats,
    pub(crate) clipboard: Option<Clipboard>,
    pub(crate) paste_requested: bool,
    pub(crate) pending_paste: Option<String>,
    pub(crate) preferences_dirty: bool,
}

impl<G: GraphicsBackend> DesktopContext<G> {
    /// shows or hides the on-screen keyboard on android and ios
    ///
    /// call with true when a text input gains focus and with false when it loses it
    /// winit maps it to `set_ime_allowed`, which raises the keyboard on mobile and enables ime on desktop
    pub fn set_soft_keyboard(&self, visible: bool) {
        self.window.set_ime_allowed(visible);
    }

    pub fn new(window: Arc<Window>, graphics: G) -> Self {
        let clipboard = Clipboard::new(window.clone());
        #[cfg(target_os = "linux")]
        if clipboard.is_none() {
            static WARNED: std::sync::Once = std::sync::Once::new();
            WARNED.call_once(|| eprintln!("blit-desktop: clipboard is unavailable, only wayland sessions have one"));
        }
        Self {
            profiler: FrameProfiler::default(),
            graphics,
            window,
            quit: false,
            scales: Scales::IDENTITY,
            zoom_controls: ZoomControls::DEFAULT,
            safe_area: Sides::default(),
            keyboard_inset: 0.0,
            #[cfg(feature = "frame-stats")]
            frame_stats: Default::default(),
            clipboard,
            paste_requested: false,
            pending_paste: None,
            preferences_dirty: false,
        }
    }
}

impl<G> DesktopContext<G> {
    /// asks the host to call [`Application::preferences`](crate::Application::preferences) again
    ///
    /// use it after changing state that function reads, such as an in-app reduced motion toggle.
    /// the new preferences apply to the build after the current one
    pub fn refresh_preferences(&mut self) {
        self.preferences_dirty = true;
    }
}

impl<G: GraphicsBackend> blit::Context for DesktopContext<G> {
    type Scalar = f32;
}

impl<G: GraphicsBackend> blit::HasFrameStore for DesktopContext<G> {
    fn store(&self) -> &blit::FrameStore {
        self.graphics.store()
    }

    fn store_mut(&mut self) -> blit::FrameStoreMut<'_> {
        self.graphics.store_mut()
    }
}

impl<G: GraphicsBackend> blit_widget::Context for DesktopContext<G> {
    const SLOP: f32 = 6.0;
    const MOUSE_SLOP: f32 = 2.0;
}

impl<G: GraphicsBackend> blit_widget::Clipboard for DesktopContext<G> {
    fn copy(&mut self, text: &str) {
        if let Some(clipboard) = &mut self.clipboard {
            clipboard.copy(text);
        }
    }

    fn request_paste(&mut self) {
        self.paste_requested = true;
    }

    fn paste(&self) -> Option<&str> {
        self.pending_paste.as_deref()
    }
}

impl<G: GraphicsBackend + Paint<T>, T> Paint<T> for DesktopContext<G> {
    fn paint(&mut self, bounds: LogicalRect, command: &T) {
        self.graphics.paint(bounds, command);
    }
}

impl<G> AsMut<DesktopContext<G>> for DesktopContext<G> {
    fn as_mut(&mut self) -> &mut DesktopContext<G> {
        self
    }
}

impl<G: GraphicsBackend> blit_gui::Context for DesktopContext<G> {
    fn text(&mut self) -> &mut dyn TextSystem {
        self.graphics.text()
    }
}
