//! the frame loop, the browser's counterpart of the desktop event loop

use std::{
    cell::RefCell,
    rc::{Rc, Weak},
    time::Duration,
};

use blit::{
    FrameInfo, LogicalPoint, Size, Tree, Ui,
    input::{Input, Modifiers, ScrollPhase},
};
use blit_cpu::Pixel as _;
use blit_gui::Context as _;
use wasm_bindgen::{Clamped, JsCast, prelude::*};
use web_sys::{CanvasRenderingContext2d, HtmlCanvasElement, ImageData, Window};
use web_time::Instant;

use crate::{
    context::{Pixel, WebContext},
    forms::Forms,
    ime::Ime,
    mirror::Mirror,
    present,
    proxy::Nudge,
    wheel::WheelLatch,
};

pub struct Host {
    pub context: WebContext,
    tree: Tree<WebContext>,
    app: Box<dyn FnMut(Ui<'_, WebContext>)>,
    pub inputs: Vec<Input<f32>>,
    pub canvas: HtmlCanvasElement,
    pub window: Window,
    surface: CanvasRenderingContext2d,
    pub ime: Ime,
    pub forms: Forms,
    pub mirror: Mirror,
    started_at: Instant,
    background: Pixel,
    /// physical pixels per logical pixel, the device pixel ratio times the zoom
    pub scale: f32,
    /// physical pixels per css pixel before the zoom, the device pixel ratio
    ratio: f32,
    /// the text scale the text system was given
    text_scale: f32,
    /// the media queries behind the preferences, which stop notifying when dropped
    pub queries: Vec<web_sys::MediaQueryList>,
    /// physical pixels per css pixel
    pub pixels_per_css: f64,
    /// the canvas size in device pixels as the resize observer last reported it
    pub device_size: Option<(u32, u32)>,
    /// the height at the bottom of the canvas that a soft keyboard covers without resizing the page, in logical
    /// pixels, which the app sees as [`Ui::visible_area`]
    obscured_bottom: f32,
    /// the visual viewport height and the canvas height behind `obscured_bottom`, so a viewport that only
    /// scrolled (its height unchanged) leaves it alone
    obscured_key: (f64, f64),
    pub modifiers: Modifiers,
    /// command is the shortcut modifier
    pub apple: bool,
    frame_pending: bool,
    timer: Option<i32>,
    /// infers where a wheel gesture begins and ends, which the dom does not say
    pub wheel: WheelLatch,
    /// text from a paste event, kept until a widget asks for it
    pub incoming_paste: Option<String>,
    /// the keydown for the paste shortcut was seen, so the paste event needs no key of its own
    pub paste_key: bool,
    /// the last keydown mapped to a key, otherwise a soft keyboard sends the edit as an input event
    pub key_handled: bool,
    rgba: Vec<u8>,
    /// the rectangles `present` copies
    spans: Vec<crate::present::Span>,
    /// the host itself, for event handlers that wake it
    pub shared: Weak<RefCell<Host>>,
    /// forms the app submitted, which wait for the controls to hold the frame's text
    submits: Vec<String>,
    /// forms the app confirmed, which are stored once the submit ran
    confirms: Vec<String>,
    /// a frame was asked for from outside, see [`crate::Waker`]
    pub wake: Rc<Nudge>,
    /// hands the values sent through a [`crate::WebProxy`] to the app, and says whether there were any
    pub deliver: Option<Box<dyn FnMut() -> bool>>,
}

pub type Shared = Rc<RefCell<Host>>;

const SCALE_MIN: f32 = 0.25;
const SCALE_MAX: f32 = 8.0;

enum Wake {
    Now,
    After(Duration),
    Idle,
}

impl Host {
    pub fn new(
        context: WebContext,
        app: Box<dyn FnMut(Ui<'_, WebContext>)>,
        canvas: HtmlCanvasElement,
        window: Window,
        surface: CanvasRenderingContext2d,
        ime: Ime,
        forms: Forms,
        mirror: Mirror,
        background: blit_gui::color::Color,
    ) -> Self {
        let apple = window
            .navigator()
            .user_agent()
            .is_ok_and(|agent| ["Mac", "iPhone", "iPad"].iter().any(|name| agent.contains(name)));
        Self {
            context,
            tree: Tree::default(),
            app,
            inputs: Vec::new(),
            canvas,
            window,
            surface,
            ime,
            forms,
            mirror,
            started_at: Instant::now(),
            background: Pixel::from_rgb(background.red, background.green, background.blue),
            scale: 1.0,
            ratio: 1.0,
            text_scale: 1.0,
            queries: Vec::new(),
            pixels_per_css: 1.0,
            device_size: None,
            obscured_bottom: 0.0,
            obscured_key: (0.0, 0.0),
            modifiers: Modifiers::NONE,
            apple,
            frame_pending: false,
            timer: None,
            wheel: WheelLatch::default(),
            incoming_paste: None,
            paste_key: false,
            key_handled: false,
            rgba: Vec::new(),
            spans: Vec::new(),
            shared: Weak::new(),
            submits: Vec::new(),
            confirms: Vec::new(),
            wake: Rc::default(),
            deliver: None,
        }
    }

    pub fn request_frame(&mut self) {
        self.tree.request_frame();
    }

    /// follows the canvas to its css size and the device pixel ratio
    fn sync_size(&mut self) {
        let ratio = self.window.device_pixel_ratio();
        let ratio = if ratio.is_finite() && ratio > 0.0 { ratio } else { 1.0 };
        let css = self.canvas.get_bounding_client_rect();
        let estimate = (
            (css.width() * ratio).round().max(1.0) as u32,
            (css.height() * ratio).round().max(1.0) as u32,
        );
        // the reported device size is exact, unless it is stale or disagrees with the ratio
        let (width, height) = self
            .device_size
            .filter(|size| size.0.abs_diff(estimate.0) <= 2 && size.1.abs_diff(estimate.1) <= 2)
            .unwrap_or(estimate);
        self.pixels_per_css = if css.width() > 0.0 {
            f64::from(width) / css.width()
        } else {
            ratio
        };
        let renderer = &mut self.context.renderer;
        if self.canvas.width() != width || self.canvas.height() != height {
            self.canvas.set_width(width);
            self.canvas.set_height(height);
            renderer.buffer_mut().resize(width as usize, height as usize);
            renderer.buffer_mut().pixels_mut().fill(self.background);
            renderer.invalidate_all();
            self.tree.request_frame();
        }
        self.ratio = ratio as f32;
        self.sync_scales();
        let obscured = self.read_obscured(&css);
        if obscured != self.obscured_bottom {
            self.obscured_bottom = obscured;
            self.tree.request_frame();
        }
    }

    /// how much of the canvas lies below the visual viewport, in logical pixels
    ///
    /// a browser that resizes the layout viewport for the keyboard (`interactive-widget=resizes-content`) shrinks
    /// the canvas instead, so this stays zero there. a pinch zoom shrinks the visual viewport too, which is no
    /// keyboard, so it counts only at scale one
    fn read_obscured(&mut self, canvas: &web_sys::DomRect) -> f32 {
        let Some(viewport) = self.window.visual_viewport() else {
            return 0.0;
        };
        if (viewport.scale() - 1.0).abs() > 0.01 {
            return 0.0;
        }
        // the visual viewport scrolls as the page moves under a keyboard, which is no change of what covers it
        let key = (viewport.height(), canvas.height());
        if key == self.obscured_key {
            return self.obscured_bottom;
        }
        self.obscured_key = key;
        let visible_bottom = viewport.offset_top() + viewport.height();
        let covered = (canvas.bottom() - visible_bottom).clamp(0.0, canvas.height());
        if covered < 1.0 || !covered.is_finite() {
            return 0.0;
        }
        (covered * self.pixels_per_css / f64::from(self.scale)) as f32
    }

    /// applies the scales the app set on the context, the zoom multiplies the device pixel ratio and the text scale
    /// goes to the text system, a change is drawn by the next frame
    fn sync_scales(&mut self) {
        let scales = self.context.scales.sanitized(SCALE_MIN, SCALE_MAX);
        self.context.scales = scales;
        let renderer = &mut self.context.renderer;
        let scale = scales.physical(self.ratio);
        if self.scale != scale {
            self.scale = scale;
            renderer.set_scale(scale);
            self.tree.request_frame();
        }
        if self.text_scale != scales.text {
            self.text_scale = scales.text;
            renderer.text().set_text_scale(scales.text);
            self.tree.request_frame();
        }
    }

    /// css pixels from the canvas corner to logical pixels
    /// whether a widget under `position` zooms itself, going by the last frame
    pub fn zoom_at(&self, position: LogicalPoint) -> bool {
        self.tree.zoom_at(position)
    }

    pub fn logical(&self, x: i32, y: i32) -> LogicalPoint {
        let factor = self.pixels_per_css / f64::from(self.scale);
        LogicalPoint::new((f64::from(x) * factor) as f32, (f64::from(y) * factor) as f32)
    }

    pub fn push_text(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        if let Some(Input::Text(pending)) = self.inputs.last_mut() {
            pending.push_str(text);
        } else {
            self.inputs.push(Input::Text(text.into()));
        }
    }

    /// moves and scrolls collapse into the one already waiting, like the desktop loop
    pub fn push_input(&mut self, input: Input<f32>) {
        if let Input::MouseMove { position, modifiers } = input
            && let Some(Input::MouseMove {
                position: pending,
                modifiers: pending_modifiers,
            }) = self.inputs.last_mut()
        {
            *pending = position;
            *pending_modifiers = modifiers;
        } else if let Input::Scroll {
            position,
            delta,
            modifiers,
            continuous,
            phase,
        } = input
            && let Some(Input::Scroll {
                position: pending_position,
                delta: pending_delta,
                modifiers: pending_modifiers,
                continuous: pending_continuous,
                phase: pending_phase,
            }) = self.inputs.last_mut()
            && *pending_modifiers == modifiers
            && *pending_continuous == continuous
            && *pending_phase == phase
        {
            *pending_position = position;
            *pending_delta = LogicalPoint::new(pending_delta.x + delta.x, pending_delta.y + delta.y);
        } else {
            self.inputs.push(input);
        }
    }

    /// takes a mouse or pen move, and says whether a frame is needed for it
    ///
    /// a move that changes no widget under the pointer, with nothing pressed and nothing following it, only updates the
    /// position the next frame reads. with input already waiting a frame is coming and the move joins it
    pub fn pointer_moved(&mut self, position: LogicalPoint, modifiers: Modifiers) -> bool {
        if self.inputs.is_empty() && !self.tree.pointer_move_needs_frame(position) {
            return false;
        }
        self.push_input(Input::MouseMove { position, modifiers });
        true
    }

    /// ends the wheel sequence the latch closed, at the position it last scrolled
    pub fn end_wheel(&mut self, at: Option<(f32, f32)>, modifiers: Modifiers) {
        if let Some((x, y)) = at {
            self.push_input(Input::Scroll {
                position: LogicalPoint::new(x, y),
                delta: LogicalPoint::new(0.0, 0.0),
                modifiers,
                continuous: true,
                phase: ScrollPhase::Ended,
            });
        }
    }

    pub fn cancel_inputs(&mut self) {
        self.wheel.end();
        self.modifiers = Modifiers::NONE;
        self.inputs.push(Input::Cancel);
    }

    fn build(&mut self, info: FrameInfo<f32>, input: Input<f32>) {
        let time = self.started_at.elapsed();
        let app = &mut self.app;
        self.tree
            .build(&mut self.context, info, time, input, |ui: Ui<'_, WebContext>| app(ui));
        self.context.pending_paste = None;
        self.tree.layout(&mut self.context);
        if let Some(enabled) = self.context.accessibility_request.take() {
            self.set_accessibility(enabled);
        }
        self.update_mirror();
        for form in self.tree.form_submits() {
            if !self.submits.contains(form) {
                self.submits.push(form.clone());
            }
        }
        for form in self.tree.form_confirms() {
            if !self.confirms.contains(form) {
                self.confirms.push(form.clone());
            }
        }
    }

    /// hands blit what the browser put into form controls by itself, such as an autofill
    pub fn take_form_changes(&mut self) {
        for (node, text) in self.forms.changes(self.ime.owned_field()) {
            self.push_input(Input::Action {
                node,
                action: blit::Action::SetText(text),
            });
        }
    }

    /// turns collection of the semantic tree and the dom mirror on or off
    pub fn set_accessibility(&mut self, enabled: bool) {
        self.context.accessibility = enabled;
        self.tree.set_semantics(enabled);
        self.mirror.set_active(enabled, &self.canvas);
        self.forms.set_hidden(enabled);
        // the tree describes itself on the next build
        self.tree.request_frame();
    }

    /// applies the semantic diff of the layout that just ran, every layout has its own
    fn update_mirror(&mut self) {
        if !self.mirror.active() {
            return;
        }
        if let Some(tree) = self.tree.semantics() {
            let factor = f64::from(self.scale) / self.pixels_per_css;
            self.mirror.update(&tree, factor);
        }
    }

    fn paste_ready(&self) -> bool {
        self.context.paste_requested && self.incoming_paste.is_some()
    }

    /// the desktop `redraw`
    fn redraw(&mut self) {
        #[cfg(feature = "frame-stats")]
        let entry = crate::profile::now();
        if let Some(mut deliver) = self.deliver.take() {
            // the app takes its values before anything is built
            let delivered = deliver();
            self.deliver = Some(deliver);
            if delivered {
                self.tree.request_frame();
            }
        }
        if self.wake.take() {
            self.tree.request_frame();
        }
        self.sync_size();
        if self.context.poll_images() > 0 {
            self.tree.request_frame();
        }
        self.mirror.place(&self.canvas);
        self.forms.place(&self.canvas);
        if self.forms.tick() {
            self.take_form_changes();
        }
        let time = self.started_at.elapsed();
        let timer_due = self.tree.next_timer_deadline().is_some_and(|deadline| time >= deadline);
        if self.inputs.is_empty() && !self.tree.has_pending_redraw() && !timer_due && !self.paste_ready() {
            return;
        }
        #[cfg(feature = "frame-stats")]
        let (redraw_start, queued) = (crate::profile::now(), self.inputs.len() as u32);
        let (width, height) = (self.canvas.width(), self.canvas.height());
        let info = FrameInfo::new(Size::new(width as f32 / self.scale, height as f32 / self.scale))
            .obscured_bottom(self.obscured_bottom);
        let no_input = self.inputs.is_empty().then_some(Input::None);
        // `render` ends the frame of the text system, ending it here too would drop every run the next build reuses
        let inputs = std::mem::take(&mut self.inputs);
        for input in inputs.into_iter().chain(no_input) {
            self.build(info, input);
        }
        if self.paste_ready() {
            self.context.paste_requested = false;
            self.context.pending_paste = self.incoming_paste.take();
            self.build(info, Input::None);
        }
        // a lazy subtree that left its content out and shows now is built before anything is drawn, so no blank
        // box reaches the screen
        for _ in 0..2 {
            if !self.tree.lazy_stale() {
                break;
            }
            self.build(info, Input::None);
        }
        // scales the app changed while building apply to the frame that follows
        self.sync_scales();
        // text the widgets did not ask for is stale by the next paste
        self.incoming_paste = None;
        self.tree.paint(
            &mut self.context,
            |cx, area, radius| cx.push_clip(area, radius),
            |cx| cx.pop_clip(),
        );
        crate::video_dom::sync(
            &mut self.context,
            &crate::video_dom::Env {
                canvas: &self.canvas,
                window: &self.window,
                shared: &self.shared,
                scale: self.scale,
                pixels_per_css: self.pixels_per_css,
            },
        );
        // the buffer lives across frames, so it holds the previous one
        #[cfg(feature = "frame-stats")]
        let (raster_start, raster_text) = (crate::profile::now(), blit::stats::TextTotals::read());
        #[cfg(feature = "frame-stats")]
        let commands = self.context.renderer.command_count();
        self.context.renderer.render(1);
        #[cfg(feature = "frame-stats")]
        let present_start = crate::profile::now();
        #[cfg_attr(not(feature = "frame-stats"), allow(unused_variables))]
        let presented = self.present();
        #[cfg(feature = "frame-stats")]
        let present_end = crate::profile::now();
        let physical = f64::from(self.scale) / self.pixels_per_css;
        self.forms.update(&self.tree, physical, self.ime.composing_field());
        for form in std::mem::take(&mut self.submits) {
            self.forms.submit(&form);
        }
        for form in std::mem::take(&mut self.confirms) {
            self.forms.confirm(&form);
        }
        // a node with a real input takes the keyboard and input method itself, the field would take the focus from it
        let request = if self.mirror.input_has_focus() {
            None
        } else {
            self.tree.text_input()
        };
        let form = request.and_then(|request| {
            let view = self.tree.form_fields().find(|view| view.field.id == request.id)?;
            Some((self.forms.element(request.id)?, view.field))
        });
        self.ime.apply(
            request,
            &self.canvas,
            physical,
            form.as_ref().map(|(element, field)| (element, *field)),
        );
        #[cfg(feature = "frame-stats")]
        {
            let stats = self.tree.last_frame_stats_mut();
            stats.text_raster = blit::stats::TextTotals::read().since(raster_text);
            stats.commands = commands as u32;
            stats.damage_px = presented.0;
            stats.present_px = presented.1;
            let stats = *stats;
            crate::profile::publish(
                &stats,
                &crate::profile::Host {
                    redraw_ns: crate::profile::now().saturating_sub(entry),
                    pre_ns: redraw_start.saturating_sub(entry),
                    post_ns: crate::profile::now().saturating_sub(present_end),
                    raster_ns: present_start.saturating_sub(raster_start),
                    present_ns: present_end.saturating_sub(present_start),
                    inputs: queued,
                    scale: self.scale,
                    width,
                    height,
                },
            );
        }
    }

    /// copies the damage into the canvas, a copy for each part of it that is not worth joining to a neighbour, see
    /// [`present::merge`]. returns the pixels damaged and the pixels copied
    fn present(&mut self) -> (u64, u64) {
        let renderer = &mut self.context.renderer;
        let screen = renderer.screen();
        self.spans.clear();
        for rect in renderer.damage() {
            let (x0, y0) = (rect.x.max(0), rect.y.max(0));
            let (x1, y1) = (
                (rect.x + rect.width).min(screen.width),
                (rect.y + rect.height).min(screen.height),
            );
            if x0 < x1 && y0 < y1 {
                self.spans.push([x0, y0, x1, y1]);
            }
        }
        let damaged = present::pixels(&self.spans);
        present::merge(&mut self.spans, present::CALL_COST);
        let copied = present::pixels(&self.spans);
        let stride = screen.width as usize;
        let pixels = renderer.buffer().pixels();
        // putImageData wants r, g, b, a bytes in memory, which is what the little endian pixel holds
        debug_assert_eq!(Pixel::from_rgb(1, 2, 3).raw().to_le_bytes(), [1, 2, 3, 255]);
        // safety: the pixel is a transparent u32 with no padding, and the bytes are borrowed with the pixels
        let bytes = unsafe { std::slice::from_raw_parts(pixels.as_ptr().cast::<u8>(), std::mem::size_of_val(pixels)) };
        for &[x0, y0, x1, y1] in &self.spans {
            let (x0, y0, x1, y1) = (x0 as usize, y0 as usize, x1 as usize, y1 as usize);
            self.rgba.clear();
            for y in y0..y1 {
                self.rgba
                    .extend_from_slice(&bytes[(y * stride + x0) * 4..(y * stride + x1) * 4]);
            }
            if let Ok(image) =
                ImageData::new_with_u8_clamped_array_and_sh(Clamped(&self.rgba), (x1 - x0) as u32, (y1 - y0) as u32)
            {
                let _ = self.surface.put_image_data(&image, x0 as f64, y0 as f64);
            }
        }
        (damaged, copied)
    }

    /// when the next frame is due, like the desktop `about_to_wait`
    fn wake(&self) -> Wake {
        let now = self.started_at.elapsed();
        if self.tree.has_pending_redraw()
            || !self.inputs.is_empty()
            || self.paste_ready()
            || self.forms.watch > 0
            || self.wake.is_set()
        {
            return Wake::Now;
        }
        match self.tree.next_timer_deadline() {
            Some(deadline) if deadline <= now => Wake::Now,
            Some(deadline) => Wake::After(deadline - now),
            None => Wake::Idle,
        }
    }
}

/// asks for a frame unless one is already coming. never call it while `host` is borrowed
pub fn request(host: &Shared) {
    {
        let mut host = host.borrow_mut();
        if host.frame_pending {
            return;
        }
        host.frame_pending = true;
    }
    let shared = host.clone();
    let callback = Closure::once_into_js(move || {
        shared.borrow_mut().frame_pending = false;
        frame(&shared);
    });
    let window = host.borrow().window.clone();
    let _ = window.request_animation_frame(callback.unchecked_ref());
}

/// builds and presents what is due now, then arms the next wake up: another animation frame while
/// something animates, a timeout for the nearest timer, nothing when idle
pub fn frame(host: &Shared) {
    let wake = {
        let mut host = host.borrow_mut();
        host.redraw();
        host.wake()
    };
    crate::events::run_deferred(host);
    match wake {
        Wake::Now => request(host),
        Wake::After(wait) => {
            let shared = host.clone();
            let callback = Closure::once_into_js(move || {
                shared.borrow_mut().timer = None;
                request(&shared);
            });
            let mut host = host.borrow_mut();
            if let Some(timer) = host.timer.take() {
                host.window.clear_timeout_with_handle(timer);
            }
            // rounded up, a timer that fires early would only ask for another frame
            let millis = (wait.as_secs_f64() * 1000.0).ceil() as i32;
            host.timer = host
                .window
                .set_timeout_with_callback_and_timeout_and_arguments_0(callback.unchecked_ref(), millis)
                .ok();
        }
        Wake::Idle => {}
    }
}
