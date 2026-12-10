use blit::{Corners, LogicalRect, Paint};
use blit_cpu::{PackedPixel, Renderer, Scanline, VecBuffer};
use blit_gui::{
    image::{ImageData, ImageFit, ImageHandle},
    text::TextSystem,
    video::{VideoHandle, VideoMode},
};

use crate::video::{Clips, Placement};

/// bytes in memory are red, green, blue, alpha, which is what canvas `ImageData` takes
pub(crate) type Pixel = PackedPixel<0, 8, 16, 0xff00_0000>;
pub(crate) type Cpu = Renderer<VecBuffer<Pixel>, Scanline>;

/// what a focused text widget tells the browser, so it can open the right on-screen keyboard
/// and place the input method's candidate window
///
/// pass it to [`WebContext::text_field`] from every build in which a text widget holds focus
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextField {
    /// the widget's area in logical pixels
    pub area: LogicalRect,
    /// the caret in logical pixels, the widget's area when unknown
    pub caret: Option<LogicalRect>,
    pub mode: InputMode,
    pub enter: EnterKey,
}

impl TextField {
    pub fn new(area: LogicalRect) -> Self {
        Self {
            area,
            caret: None,
            mode: InputMode::Text,
            enter: EnterKey::Enter,
        }
    }

    pub fn caret(mut self, caret: LogicalRect) -> Self {
        self.caret = Some(caret);
        self
    }

    pub fn mode(mut self, mode: InputMode) -> Self {
        self.mode = mode;
        self
    }

    pub fn enter(mut self, enter: EnterKey) -> Self {
        self.enter = enter;
        self
    }
}

/// the `inputmode` hint, which picks the on-screen keyboard layout
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InputMode {
    #[default]
    Text,
    /// digits only
    Numeric,
    /// digits and a decimal separator
    Decimal,
    Tel,
    Email,
    Url,
    Search,
}

impl InputMode {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Numeric => "numeric",
            Self::Decimal => "decimal",
            Self::Tel => "tel",
            Self::Email => "email",
            Self::Url => "url",
            Self::Search => "search",
        }
    }
}

/// the `enterkeyhint` hint, which labels the on-screen keyboard's enter key
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EnterKey {
    #[default]
    Enter,
    Done,
    Go,
    Next,
    Previous,
    Search,
    Send,
}

impl EnterKey {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Enter => "enter",
            Self::Done => "done",
            Self::Go => "go",
            Self::Next => "next",
            Self::Previous => "previous",
            Self::Search => "search",
            Self::Send => "send",
        }
    }
}

/// owns the software renderer, like `DesktopContext<cpu::Backend>` does on the desktop
pub struct WebContext {
    pub(crate) renderer: Cpu,
    pub(crate) paste_requested: bool,
    pub(crate) pending_paste: Option<String>,
    pub(crate) field: Option<TextField>,
    pub(crate) clips: Clips,
    pub(crate) placements: Vec<Placement>,
    #[cfg(target_arch = "wasm32")]
    pub(crate) videos: crate::video_dom::Videos,
    pub(crate) accessibility: bool,
    pub(crate) accessibility_request: Option<bool>,
}

impl WebContext {
    pub(crate) fn new(text: Box<dyn TextSystem>, config: blit_cpu::RendererConfig) -> Self {
        Self {
            renderer: Renderer::new(VecBuffer::new(1, 1), text, config).strategy(Scanline::default()),
            paste_requested: false,
            pending_paste: None,
            field: None,
            clips: Clips::default(),
            placements: Vec::new(),
            #[cfg(target_arch = "wasm32")]
            videos: Default::default(),
            accessibility: false,
            accessibility_request: None,
        }
    }

    pub fn create_image(&mut self, data: ImageData) -> ImageHandle {
        self.renderer.create_image(data)
    }

    /// starts a clip, `Ui::paint` closures reach this through the host
    pub(crate) fn push_clip(&mut self, area: LogicalRect, radius: Corners<f32>) {
        self.clips.push(area, radius);
        self.renderer.push_clip(area, radius);
    }

    pub(crate) fn pop_clip(&mut self) {
        self.clips.pop();
        self.renderer.pop_clip();
    }

    /// reports the focused text widget to the browser
    ///
    /// the browser keeps a hidden text area focused for as long as builds report a field, and
    /// releases it, closing the on-screen keyboard, on the first build that does not
    pub fn text_field(&mut self, field: TextField) {
        self.field = Some(field);
    }

    /// whether the dom mirror of the semantic tree is on, see [`Accessibility`](crate::Accessibility)
    pub fn accessibility(&self) -> bool {
        self.accessibility
    }

    /// turns the dom mirror on or off, effective from the next frame
    pub fn set_accessibility(&mut self, enabled: bool) {
        self.accessibility_request = Some(enabled);
    }
}

impl blit::Context for WebContext {
    type Scalar = f32;
}

impl blit::HasFrameStore for WebContext {
    fn store(&self) -> &blit::FrameStore {
        self.renderer.store()
    }

    fn store_mut(&mut self) -> blit::FrameStoreMut<'_> {
        self.renderer.store_mut()
    }
}

impl blit_widget::Context for WebContext {
    const SLOP: f32 = 6.0;
    const MOUSE_SLOP: f32 = 2.0;
}

impl blit_widget::Clipboard for WebContext {
    fn copy(&mut self, text: &str) {
        #[cfg(target_arch = "wasm32")]
        crate::clipboard::write(text);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = text;
    }

    fn request_paste(&mut self) {
        self.paste_requested = true;
    }

    fn paste(&self) -> Option<&str> {
        self.pending_paste.as_deref()
    }
}

impl<T> Paint<T> for WebContext
where
    Cpu: Paint<T>,
{
    fn paint(&mut self, bounds: LogicalRect, command: &T) {
        self.renderer.paint(bounds, command);
    }
}

impl blit_gui::Context for WebContext {
    fn text(&mut self) -> &mut dyn TextSystem {
        self.renderer.text()
    }

    fn place_video(&mut self, video: &VideoHandle, area: LogicalRect, fit: ImageFit, mode: VideoMode) -> bool {
        self.placements.push(Placement {
            video: video.clone(),
            area,
            clip: self.clips.visible(area),
            fit,
            mode,
        });
        mode == VideoMode::Overlay
    }
}
