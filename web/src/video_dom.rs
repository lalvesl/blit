//! `<video>` elements behind [`VideoHandle`]s, placed over the canvas or copied into images

use std::{cell::RefCell, fmt::Write as _, rc::Weak};

use blit::Size;
use blit_gui::{
    image::{ImageData, ImageFit, ImageFormat, ImagePixels},
    video::{VideoHandle, VideoMode},
};
use wasm_bindgen::{JsCast, prelude::*};
use web_sys::{HtmlCanvasElement, HtmlVideoElement, OffscreenCanvas, OffscreenCanvasRenderingContext2d};

use crate::{
    context::WebContext,
    host::{Host, request},
    video::Placement,
};

/// events after which the time, length or state of the element changed
const EVENTS: [&str; 9] = [
    "loadedmetadata",
    "durationchange",
    "timeupdate",
    "play",
    "pause",
    "ended",
    "seeked",
    "volumechange",
    "error",
];

pub(crate) struct Entry {
    id: u32,
    handle: VideoHandle,
    element: HtmlVideoElement,
    attached: bool,
    /// the last control revision sent to the element
    revision: Option<u32>,
    /// the css last written, which spares the style writes of a video that stays put
    style: String,
    copy: Option<Readback>,
    wanted: bool,
    armed: bool,
    listeners: Vec<(&'static str, Closure<dyn FnMut()>)>,
}

/// reads a frame back from the element
struct Readback {
    context: OffscreenCanvasRenderingContext2d,
}

#[derive(Default)]
pub(crate) struct Videos {
    entries: Vec<Entry>,
    next: u32,
}

impl WebContext {
    /// shows `element` as a video of `size` pixels, returning the handle widgets and controls use
    ///
    /// `size` is the size of the frames in [`VideoMode::Composited`], where the video is scaled to
    /// it, and of the widget's natural size in both modes. the element is moved into the page next
    /// to the canvas and removed when the last clone of the handle is dropped. the page sets its
    /// source, for example `element.set_src(url)` or a stream, and the host forwards
    /// [`VideoHandle`] controls to it. browsers only start playback with sound after a user
    /// gesture, a muted video can start any time
    pub fn create_video(&mut self, element: HtmlVideoElement, size: Size<u32>) -> VideoHandle {
        let size = Size::new(size.width.max(1), size.height.max(1));
        let black = [0x00u8, 0x00, 0x00, 0xff].repeat((size.width * size.height) as usize);
        let image = self.create_image(ImageData::new(
            ImagePixels::Owned(black.into()),
            ImageFormat::Rgba8Premultiplied,
            size.width,
            size.height,
        ));
        let handle = VideoHandle::new(image);
        let id = self.videos.next;
        self.videos.next += 1;
        self.videos.entries.push(Entry {
            id,
            handle: handle.clone(),
            element,
            attached: false,
            revision: None,
            style: String::new(),
            copy: None,
            wanted: false,
            armed: false,
            listeners: Vec::new(),
        });
        handle
    }
}

/// what [`sync`] needs from the host
pub(crate) struct Env<'a> {
    pub canvas: &'a HtmlCanvasElement,
    pub shared: &'a Weak<RefCell<Host>>,
    /// physical pixels per logical pixel
    pub scale: f32,
    /// physical pixels per css pixel
    pub pixels_per_css: f64,
}

/// brings the elements in line with the frame that was just painted
pub(crate) fn sync(context: &mut WebContext, env: &Env) {
    let placements = std::mem::take(&mut context.placements);
    context.clips.clear();
    let videos = &mut context.videos;
    videos.entries.retain(|entry| {
        let keep = !entry.handle.is_uniquely_owned();
        if !keep {
            entry.element.remove();
        }
        keep
    });
    let canvas = env.canvas.get_bounding_client_rect();
    let to_css = f64::from(env.scale) / env.pixels_per_css;
    for index in 0..videos.entries.len() {
        let placement = placements
            .iter()
            .find(|placement| placement.video == videos.entries[index].handle);
        let entry = &mut videos.entries[index];
        if !entry.attached {
            attach(entry, env);
        }
        control(entry);
        let style = match placement {
            Some(placement) if placement.mode == VideoMode::Overlay => overlay_style(placement, &canvas, to_css),
            _ => HIDDEN.to_owned(),
        };
        if style != entry.style {
            let _ = entry.element.set_attribute("style", &style);
            entry.style = style;
        }
        entry.wanted = placement.is_some_and(|placement| placement.mode == VideoMode::Composited);
        report(entry);
    }
    for index in 0..context.videos.entries.len() {
        let entry = &context.videos.entries[index];
        if entry.wanted && !entry.armed {
            let id = entry.id;
            if entry.element.ready_state() >= 2 {
                copy_frame(context, id);
            }
            arm(context, id, env.shared);
        }
    }
}

const HIDDEN: &str = "position:fixed;left:0;top:0;width:2px;height:2px;visibility:hidden;pointer-events:none";

/// moves the element next to the canvas and listens for what wakes the frame loop
fn attach(entry: &mut Entry, env: &Env) {
    entry.attached = true;
    let element = &entry.element;
    let _ = element.set_attribute("playsinline", "");
    let _ = element.set_attribute("preload", "auto");
    let _ = element.set_attribute("style", HIDDEN);
    entry.style = HIDDEN.to_owned();
    if let Some(parent) = env.canvas.parent_node() {
        let _ = parent.append_child(element);
    }
    for name in EVENTS {
        let shared = env.shared.clone();
        let listener = Closure::<dyn FnMut()>::new(move || {
            if let Some(host) = shared.upgrade() {
                host.borrow_mut().request_frame();
                request(&host);
            }
        });
        let _ = element.add_event_listener_with_callback(name, listener.as_ref().unchecked_ref());
        entry.listeners.push((name, listener));
    }
}

/// applies the controls that changed since the last frame
fn control(entry: &mut Entry) {
    let (handle, element) = (&entry.handle, &entry.element);
    if element.ended() && !handle.is_looping() && handle.is_playing() {
        handle.pause();
    }
    let revision = handle.revision();
    if entry.revision == Some(revision) {
        return;
    }
    entry.revision = Some(revision);
    element.set_muted(handle.is_muted());
    element.set_volume(f64::from(handle.volume()));
    element.set_loop(handle.is_looping());
    if let Some(seconds) = handle.take_seek() {
        element.set_current_time(seconds);
    }
    if handle.is_playing() {
        // a promise that rejects when the browser blocks playback, the element stays paused
        if let Ok(promise) = element.play() {
            let ignore = Closure::once(|_: JsValue| {});
            let _ = promise.catch(&ignore);
            ignore.forget();
        }
    } else {
        let _ = element.pause();
    }
}

fn report(entry: &Entry) {
    let element = &entry.element;
    let duration = element.duration();
    let position = element.current_time();
    entry.handle.report(
        if position.is_finite() { position } else { 0.0 },
        duration.is_finite().then_some(duration),
        element.ended(),
    );
}

/// the css that puts the element over `placement`, cut to its visible part
fn overlay_style(placement: &Placement, canvas: &web_sys::DomRect, to_css: f64) -> String {
    let Some(clip) = placement.clip else {
        return HIDDEN.to_owned();
    };
    let css = |value: f32| f64::from(value) * to_css;
    let area = placement.area;
    let fit = match placement.fit {
        ImageFit::Fill => "fill",
        ImageFit::Contain => "contain",
        ImageFit::Cover => "cover",
    };
    let mut style = format!(
        "position:fixed;margin:0;padding:0;border:0;pointer-events:none;object-fit:{fit};left:{:.3}px;top:{:.3}px;width:{:.3}px;height:{:.3}px",
        canvas.left() + css(area.x),
        canvas.top() + css(area.y),
        css(area.width),
        css(area.height),
    );
    let (top, left) = (clip.rect.y - area.y, clip.rect.x - area.x);
    let right = area.x + area.width - (clip.rect.x + clip.rect.width);
    let bottom = area.y + area.height - (clip.rect.y + clip.rect.height);
    let radius = clip.radius;
    let rounded = [
        radius.top_left,
        radius.top_right,
        radius.bottom_right,
        radius.bottom_left,
    ]
    .iter()
    .any(|corner| *corner > 0.0);
    if rounded || [top, left, right, bottom].iter().any(|edge| *edge > 0.0) {
        let _ = write!(
            style,
            ";clip-path:inset({:.3}px {:.3}px {:.3}px {:.3}px",
            css(top.max(0.0)),
            css(right.max(0.0)),
            css(bottom.max(0.0)),
            css(left.max(0.0)),
        );
        if rounded {
            let _ = write!(
                style,
                " round {:.3}px {:.3}px {:.3}px {:.3}px",
                css(radius.top_left),
                css(radius.top_right),
                css(radius.bottom_right),
                css(radius.bottom_left),
            );
        }
        style.push(')');
    }
    style
}

/// asks for the next presented frame of the element, or an animation frame where that is unknown
fn arm(context: &mut WebContext, id: u32, shared: &Weak<RefCell<Host>>) {
    let Some(entry) = context.videos.entries.iter_mut().find(|entry| entry.id == id) else {
        return;
    };
    entry.armed = true;
    let shared = shared.clone();
    let callback = Closure::once_into_js(move |_: JsValue, _: JsValue| {
        let Some(host) = shared.upgrade() else { return };
        {
            let mut host = host.borrow_mut();
            let context = &mut host.context;
            let Some(entry) = context.videos.entries.iter_mut().find(|entry| entry.id == id) else {
                return;
            };
            entry.armed = false;
            if !entry.wanted {
                return;
            }
            copy_frame(context, id);
            arm(context, id, &shared);
            host.request_frame();
        }
        request(&host);
    });
    let element: &JsValue = entry.element.as_ref();
    let function = js_sys::Reflect::get(element, &"requestVideoFrameCallback".into()).ok();
    match function.and_then(|function| function.dyn_into::<js_sys::Function>().ok()) {
        Some(function) => {
            let _ = function.call1(element, &callback);
        }
        None => {
            if let Some(window) = web_sys::window() {
                let _ = window.request_animation_frame(callback.unchecked_ref());
            }
        }
    }
}

/// draws the current frame of the element and pushes it into the image of the handle
fn copy_frame(context: &mut WebContext, id: u32) {
    let WebContext { renderer, videos, .. } = context;
    let Some(entry) = videos.entries.iter_mut().find(|entry| entry.id == id) else {
        return;
    };
    let size = entry.handle.size();
    let element = &entry.element;
    let copy = match &entry.copy {
        Some(copy) => copy,
        None => {
            let Some(copy) = Readback::new(size) else { return };
            entry.copy.insert(copy)
        }
    };
    let (width, height) = (f64::from(size.width), f64::from(size.height));
    if copy
        .context
        .draw_image_with_html_video_element_and_dw_and_dh(element, 0.0, 0.0, width, height)
        .is_err()
    {
        return;
    }
    let Ok(frame) = copy.context.get_image_data(0.0, 0.0, width, height) else {
        return;
    };
    let data = ImageData::new(
        ImagePixels::Owned(frame.data().0.into()),
        ImageFormat::Rgba8Premultiplied,
        size.width,
        size.height,
    );
    let _ = renderer.update_image(entry.handle.image(), data);
}

impl Readback {
    fn new(size: Size<u32>) -> Option<Self> {
        let canvas = OffscreenCanvas::new(size.width, size.height).ok()?;
        let options = js_sys::Object::new();
        js_sys::Reflect::set(&options, &"willReadFrequently".into(), &true.into()).ok()?;
        let context = canvas
            .get_context_with_context_options("2d", &options)
            .ok()??
            .dyn_into()
            .ok()?;
        Some(Self { context })
    }
}
