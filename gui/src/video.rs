//! video frames and playback state shared between the app and the host

use alloc::rc::Rc;
use core::cell::Cell;

use blit::{Content, Paint, Size, Ui};

use crate::{
    Context,
    image::{Image, ImageFit, ImageHandle, measure},
};

/// how a host that can show video on its own presents it
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VideoMode {
    /// the host places its own video surface over the widget's area, such as a `<video>` element
    ///
    /// it is cheap and hardware decoded, but blit cannot paint over it and it is clipped to a
    /// rectangle with rounded corners. hosts without such a surface use [`Composited`](Self::Composited)
    #[default]
    Overlay,
    /// frames are copied into the image of the handle and composited like any other image,
    /// which keeps layering and clipping exact at the cost of a copy per frame
    Composited,
}

blit::builder! {
    /// video drawn into a layout area, sized like an [`Image`] of the frame size
    #[derive(Clone, Debug)]
    pub struct Video {
        new(#[into] source: VideoHandle),
        fit: ImageFit = ImageFit::Contain,
        mode: VideoMode = VideoMode::Overlay,
    }
}

impl<C: Context> Content<C> for Video
where
    C: Paint<Image, Scalar = f32>,
{
    fn insert(self, ui: &mut Ui<'_, C>) {
        let pixels = self.source.size();
        let contain = self.fit == ImageFit::Contain;
        ui.measure(move |_, constraints| measure(pixels, None, contain, constraints));
        let image = Image::new(&self.source.image).fit(self.fit);
        ui.paint(move |cx, area| {
            let context = cx.context_mut();
            if !context.place_video(&self.source, area, self.fit, self.mode) {
                context.paint(area, &image);
            }
        });
    }
}

#[derive(Debug, Default)]
struct VideoState {
    playing: Cell<bool>,
    muted: Cell<bool>,
    looping: Cell<bool>,
    volume: Cell<f32>,
    seek: Cell<Option<f64>>,
    revision: Cell<u32>,
    position: Cell<f64>,
    duration: Cell<Option<f64>>,
    ended: Cell<bool>,
}

/// a video the app controls and the host feeds
///
/// the app calls the control methods, the host applies them before its next frame and reports
/// the time back. nothing wakes the host, so ask for a frame after a control from outside a build.
/// on hosts that cannot show video on their own, the app decodes and pushes frames into
/// [`image`](Self::image) with the renderer's `update_image`
#[derive(Clone, Debug)]
pub struct VideoHandle {
    image: ImageHandle,
    state: Rc<VideoState>,
}

impl PartialEq for VideoHandle {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.state, &other.state)
    }
}

impl From<&VideoHandle> for VideoHandle {
    fn from(video: &VideoHandle) -> Self {
        video.clone()
    }
}

impl VideoHandle {
    /// a paused, unmuted video at full volume whose frames go through `image`
    pub fn new(image: ImageHandle) -> Self {
        let state = VideoState::default();
        state.volume.set(1.0);
        Self {
            image,
            state: Rc::new(state),
        }
    }

    /// the image that holds the current frame, its size is the frame size of the widget
    pub fn image(&self) -> &ImageHandle {
        &self.image
    }

    pub fn size(&self) -> Size<u32> {
        self.image.size()
    }

    pub fn play(&self) {
        self.set_playing(true);
    }

    pub fn pause(&self) {
        self.set_playing(false);
    }

    pub fn set_playing(&self, playing: bool) {
        if playing && self.state.ended.get() {
            self.state.seek.set(Some(0.0));
        }
        self.state.playing.set(playing);
        self.touch();
    }

    /// whether playback is requested, it can differ from what the host shows until its next frame
    pub fn is_playing(&self) -> bool {
        self.state.playing.get()
    }

    /// jumps to `seconds` from the start
    pub fn seek(&self, seconds: f64) {
        let seconds = if seconds.is_finite() { seconds.max(0.0) } else { 0.0 };
        self.state.seek.set(Some(seconds));
        self.state.position.set(seconds);
        self.state.ended.set(false);
        self.touch();
    }

    pub fn set_muted(&self, muted: bool) {
        self.state.muted.set(muted);
        self.touch();
    }

    pub fn is_muted(&self) -> bool {
        self.state.muted.get()
    }

    /// sets the volume from 0 to 1
    pub fn set_volume(&self, volume: f32) {
        self.state
            .volume
            .set(if volume.is_nan() { 1.0 } else { volume.clamp(0.0, 1.0) });
        self.touch();
    }

    pub fn volume(&self) -> f32 {
        self.state.volume.get()
    }

    pub fn set_looping(&self, looping: bool) {
        self.state.looping.set(looping);
        self.touch();
    }

    pub fn is_looping(&self) -> bool {
        self.state.looping.get()
    }

    /// the playback position in seconds as the host last reported it
    pub fn position(&self) -> f64 {
        self.state.position.get()
    }

    /// the length in seconds, `None` until the host knows it or when the stream has no end
    pub fn duration(&self) -> Option<f64> {
        self.state.duration.get()
    }

    /// whether playback reached the end and was not restarted
    pub fn is_ended(&self) -> bool {
        self.state.ended.get()
    }

    /// returns true when no other clone of the handle exists
    pub fn is_uniquely_owned(&self) -> bool {
        Rc::strong_count(&self.state) == 1
    }

    /// counts the controls applied so far, so a host can tell whether anything changed
    pub fn revision(&self) -> u32 {
        self.state.revision.get()
    }

    /// takes the pending seek, for the host
    pub fn take_seek(&self) -> Option<f64> {
        self.state.seek.take()
    }

    /// records the time of the video, for the host
    pub fn report(&self, position: f64, duration: Option<f64>, ended: bool) {
        self.state.position.set(position);
        self.state.duration.set(duration);
        self.state.ended.set(ended);
    }

    fn touch(&self) {
        self.state.revision.set(self.state.revision.get().wrapping_add(1));
    }
}
