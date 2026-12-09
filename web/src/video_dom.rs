//! `<video>` elements behind [`VideoHandle`]s, placed over the canvas or copied into images

use std::{cell::RefCell, fmt::Write as _, rc::Weak};

use blit::{Rect, Size};
use blit_gui::{
    image::{ImageData, ImageFit, ImageFormat, ImagePixels},
    video::{VideoHandle, VideoMode},
};
use wasm_bindgen::{JsCast, prelude::*};
use web_sys::{HtmlCanvasElement, HtmlVideoElement, OffscreenCanvas, OffscreenCanvasRenderingContext2d, Window};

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
    /// the pixels of the last frame read back, reused so a frame allocates nothing
    buffer: Vec<u8>,
    /// the playback time of the last frame copied
    copied: f64,
}

impl Drop for Entry {
    /// lets go of the element and its media so the browser can free them
    fn drop(&mut self) {
        let element = &self.element;
        for (name, listener) in &self.listeners {
            let _ = element.remove_event_listener_with_callback(name, listener.as_ref().unchecked_ref());
        }
        let _ = element.pause();
        element.set_src_object(None);
        element.remove_attribute("src").ok();
        element.load();
        element.remove();
    }
}

/// reads a frame back from the element
struct Readback {
    context: OffscreenCanvasRenderingContext2d,
}

pub(crate) struct Videos {
    entries: Vec<Entry>,
    next: u32,
    /// swallows the rejection of a blocked `play()`, shared so playing does not leak a closure each time
    ignore: Closure<dyn FnMut(JsValue)>,
}

impl Default for Videos {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            next: 0,
            ignore: Closure::new(|_: JsValue| {}),
        }
    }
}

impl WebContext {
    /// shows `element` as a video of `size` pixels, returning the handle widgets and controls use
    ///
    /// `size` is the size of the frames in [`VideoMode::Composited`] and the widget's natural size in
    /// both modes. frames are stretched to it, so give it the aspect ratio of the video, the image
    /// cannot be resized once the element knows its real size. the element is moved into the page
    /// next to the canvas and removed, with its media released, when the last clone of the handle is
    /// dropped. the page sets its source, for example `element.set_src(url)` or a stream, and the
    /// host forwards [`VideoHandle`] controls to it. browsers only start playback with sound after
    /// a user gesture, a muted video can start any time
    pub fn create_video(&mut self, element: HtmlVideoElement, size: Size<u32>) -> VideoHandle {
        let size = Size::new(size.width.max(1), size.height.max(1));
        let black = [0x00u8, 0x00, 0x00, 0xff].repeat((size.width * size.height) as usize);
        let image = self.create_image(ImageData::new(
            ImagePixels::Owned(black.into()),
            ImageFormat::Rgba8,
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
            buffer: Vec::new(),
            copied: f64::NAN,
        });
        handle
    }
}

/// what [`sync`] needs from the host
pub(crate) struct Env<'a> {
    pub canvas: &'a HtmlCanvasElement,
    pub window: &'a Window,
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
    videos.entries.retain(|entry| !entry.handle.is_uniquely_owned());
    let origin = origin(env);
    let to_css = f64::from(env.scale) / env.pixels_per_css;
    for index in 0..videos.entries.len() {
        let placement = placements
            .iter()
            .find(|placement| placement.video == videos.entries[index].handle);
        let entry = &mut videos.entries[index];
        if !entry.attached {
            attach(entry, env);
        }
        control(entry, &videos.ignore);
        let style = match placement {
            Some(placement) if placement.mode == VideoMode::Overlay => overlay_style(placement, origin, to_css),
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
                copy_frame(context, id, false);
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
fn control(entry: &mut Entry, ignore: &Closure<dyn FnMut(JsValue)>) {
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
            let _ = promise.catch(ignore);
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
fn overlay_style(placement: &Placement, origin: Origin, to_css: f64) -> String {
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
        "position:{};margin:0;padding:0;border:0;pointer-events:none;object-fit:{fit};left:{:.3}px;top:{:.3}px;width:{:.3}px;height:{:.3}px",
        if origin.absolute { "absolute" } else { "fixed" },
        origin.left + css(area.x),
        origin.top + css(area.y),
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
    let element: &JsValue = entry.element.as_ref();
    let function = js_sys::Reflect::get(element, &"requestVideoFrameCallback".into())
        .ok()
        .and_then(|function| function.dyn_into::<js_sys::Function>().ok());
    // an animation frame says nothing about the video, so it copies only what has moved on
    let fallback = function.is_none();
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
            copy_frame(context, id, fallback);
            arm(context, id, &shared);
            host.request_frame();
        }
        request(&host);
    });
    match function {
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
fn copy_frame(context: &mut WebContext, id: u32, only_new: bool) {
    let WebContext { renderer, videos, .. } = context;
    let Some(entry) = videos.entries.iter_mut().find(|entry| entry.id == id) else {
        return;
    };
    let size = entry.handle.size();
    let element = &entry.element;
    let time = element.current_time();
    if only_new && time == entry.copied {
        return;
    }
    entry.copied = time;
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
    let Ok(data) =
        js_sys::Reflect::get(&frame, &"data".into()).and_then(|data| data.dyn_into::<js_sys::Uint8ClampedArray>())
    else {
        return;
    };
    entry.buffer.resize((size.width * size.height * 4) as usize, 0);
    data.copy_to(&mut entry.buffer);
    let region = Rect::new(0, 0, size.width, size.height);
    let _ = renderer.update_image_region(entry.handle.image(), region, &entry.buffer, size.width as usize * 4);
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

/// where logical (0, 0) is in the coordinates of the elements' style
#[derive(Clone, Copy)]
struct Origin {
    left: f64,
    top: f64,
    /// relative to a positioned parent of the canvas, which scrolls and moves with it, rather than the viewport
    absolute: bool,
}

/// the content box of the canvas, in the coordinates of its parent when that is positioned
///
/// css transforms on the canvas or its ancestors are not followed, nor is a canvas with borders
/// or padding that differ from what its css size implies
fn origin(env: &Env) -> Origin {
    let rect = env.canvas.get_bounding_client_rect();
    let style = env.window.get_computed_style(env.canvas).ok().flatten();
    let length = |name: &str| {
        style
            .as_ref()
            .and_then(|style| style.get_property_value(name).ok())
            .and_then(|value| value.trim_end_matches("px").parse::<f64>().ok())
            .unwrap_or(0.0)
    };
    let left = rect.left() + f64::from(env.canvas.client_left()) + length("padding-left");
    let top = rect.top() + f64::from(env.canvas.client_top()) + length("padding-top");
    let parent = env.canvas.parent_element();
    let positioned = parent.as_ref().is_some_and(|parent| {
        env.window
            .get_computed_style(parent)
            .ok()
            .flatten()
            .and_then(|style| style.get_property_value("position").ok())
            .is_some_and(|position| position != "static")
    });
    match parent.filter(|_| positioned) {
        Some(parent) => {
            let bounds = parent.get_bounding_client_rect();
            Origin {
                left: left - bounds.left() - f64::from(parent.client_left()) + f64::from(parent.scroll_left()),
                top: top - bounds.top() - f64::from(parent.client_top()) + f64::from(parent.scroll_top()),
                absolute: true,
            }
        }
        None => Origin {
            left,
            top,
            absolute: false,
        },
    }
}
