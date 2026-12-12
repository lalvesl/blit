use blit::{Corners, LogicalRect, Paint};
use blit_cpu::{PackedPixel, Renderer, Scanline, VecBuffer};
use blit_gui::{
    image::{ImageData, ImageFit, ImageHandle},
    scale::Scales,
    text::TextSystem,
    video::{VideoHandle, VideoMode},
};

use crate::video::{Clips, Placement};

/// bytes in memory are red, green, blue, alpha, which is what canvas `ImageData` takes
pub(crate) type Pixel = PackedPixel<0, 8, 16, 0xff00_0000>;
pub(crate) type Cpu = Renderer<VecBuffer<Pixel>, Scanline>;

/// owns the software renderer, like `DesktopContext<cpu::Backend>` does on the desktop
pub struct WebContext {
    pub(crate) renderer: Cpu,
    /// zoom and text scale, applied from the next frame
    ///
    /// zoom multiplies the device pixel ratio and the text scale multiplies every font size. the browser's own
    /// zoom already changes the device pixel ratio, so this is for zoom inside the page. values are limited to
    /// 0.25 to 8
    pub scales: Scales,
    pub(crate) paste_requested: bool,
    pub(crate) pending_paste: Option<String>,
    pub(crate) clips: Clips,
    pub(crate) placements: Vec<Placement>,
    #[cfg(target_arch = "wasm32")]
    pub(crate) videos: crate::video_dom::Videos,
    #[cfg(target_arch = "wasm32")]
    pub(crate) images: crate::image::WebImageLoader,
    pub(crate) accessibility: bool,
    pub(crate) accessibility_request: Option<bool>,
    #[cfg(target_arch = "wasm32")]
    pub(crate) waker: Option<crate::proxy::Waker>,
}

impl WebContext {
    pub(crate) fn new(text: Box<dyn TextSystem>, config: blit_cpu::RendererConfig) -> Self {
        Self {
            renderer: Renderer::new(VecBuffer::new(1, 1), text, config).strategy(Scanline::default()),
            scales: Scales::IDENTITY,
            paste_requested: false,
            pending_paste: None,
            clips: Clips::default(),
            placements: Vec::new(),
            #[cfg(target_arch = "wasm32")]
            videos: Default::default(),
            #[cfg(target_arch = "wasm32")]
            images: Default::default(),
            accessibility: false,
            accessibility_request: None,
            #[cfg(target_arch = "wasm32")]
            waker: None,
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

    /// starts decoding an image with the browser, the ticket resolves from a later frame
    ///
    /// the browser decodes png, jpeg, gif, webp and the like, and a url is fetched, so it must allow the request
    #[cfg(target_arch = "wasm32")]
    pub fn load_image(
        &mut self,
        source: blit_gui::loader::ImageSource,
        hint: blit_gui::loader::SizeHint,
    ) -> blit_gui::loader::ImageTicket {
        use blit_gui::loader::ImageLoader as _;
        self.images.load(source, hint)
    }

    /// resolves the tickets of finished decodes and returns how many, a frame follows when there were some
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn poll_images(&mut self) -> usize {
        use blit_gui::loader::ImageLoader as _;
        self.images.poll(&mut self.renderer)
    }

    /// a handle that asks for a frame from outside the build, from a closure of the page or a future
    ///
    /// see [`Waker::request_frame`](crate::Waker::request_frame) and the "waking the app from outside" section of
    /// the crate documentation
    #[cfg(target_arch = "wasm32")]
    pub fn waker(&self) -> crate::proxy::Waker {
        self.waker.clone().expect("the host sets the waker when it starts")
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
