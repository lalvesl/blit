//! `window.__blitStats`, the cost of each frame, compiled only with the `frame-stats` feature
//!
//! `frames` holds one object per frame drawn, in order, `reset()` empties it. durations are milliseconds
//!
//! it keeps the latest `CAPACITY` frames. when it is full the oldest half goes in one `splice`, so a frame costs
//! an amortised constant and a long run never grows the page without bound. read and `reset()` it at least every
//! `CAPACITY / 2` frames (a little over a minute at 30 fps) to see them all

use std::cell::OnceCell;

use blit::stats::{FrameStats, TextTotals};
use js_sys::{Array, Function, Object, Reflect};
use wasm_bindgen::{JsCast, JsValue};
use web_time::Instant;

/// frames kept, the oldest half goes when it is full
const CAPACITY: usize = 2_000;

thread_local! {
    static ORIGIN: OnceCell<Instant> = const { OnceCell::new() };
}

fn clock() -> u64 {
    ORIGIN.with(|origin| origin.get_or_init(Instant::now).elapsed().as_nanos() as u64)
}

/// starts the clock of the stats and creates the global object
pub fn init() {
    blit::stats::set_clock(clock);
    let Some(window) = web_sys::window() else { return };
    let stats = Object::new();
    let _ = Reflect::set(&stats, &"frames".into(), &Array::new());
    let reset = Function::new_no_args("this.frames.length = 0");
    let _ = Reflect::set(&stats, &"reset".into(), &reset);
    let trim = Function::new_with_args("count", "this.frames.splice(0, count)");
    let _ = Reflect::set(&stats, &"trim".into(), &trim);
    let _ = Reflect::set(&window, &"__blitStats".into(), &stats);
}

pub fn now() -> u64 {
    clock()
}

/// what the host measured around the frame
pub struct Host {
    /// the whole `redraw`, from its entry to the input method
    pub redraw_ns: u64,
    /// the start of `redraw` before it knows there is something to draw: following the canvas size, placing the
    /// accessibility mirror and the form controls
    pub pre_ns: u64,
    /// after the pixels are presented: form controls and the input method
    pub post_ns: u64,
    pub raster_ns: u64,
    pub present_ns: u64,
    pub inputs: u32,
    pub scale: f32,
    pub width: u32,
    pub height: u32,
}

fn ms(ns: u64) -> JsValue {
    JsValue::from_f64(ns as f64 / 1e6)
}

fn set(object: &Object, key: &str, value: JsValue) {
    let _ = Reflect::set(object, &key.into(), &value);
}

fn text(object: &Object, prefix: &str, totals: &TextTotals) {
    for (index, kind) in ["shape", "measure", "resolve", "raster", "hit", "miss"]
        .into_iter()
        .enumerate()
    {
        set(object, &format!("{prefix}_{kind}_ms"), ms(totals.ns[index]));
        set(
            object,
            &format!("{prefix}_{kind}_n"),
            JsValue::from_f64(totals.calls[index] as f64),
        );
    }
}

/// appends the frame to `window.__blitStats.frames`
pub fn publish(stats: &FrameStats, host: &Host) {
    let Some(window) = web_sys::window() else { return };
    let Ok(global) = Reflect::get(&window, &"__blitStats".into()) else {
        return;
    };
    let Ok(frames) = Reflect::get(&global, &"frames".into()).and_then(|frames| frames.dyn_into::<Array>()) else {
        return;
    };
    let frame = Object::new();
    set(&frame, "t", ms(clock()));
    set(&frame, "redraw_ms", ms(host.redraw_ns));
    set(&frame, "pre_ms", ms(host.pre_ns));
    set(&frame, "post_ms", ms(host.post_ns));
    set(&frame, "build_ms", ms(stats.build_ns));
    set(&frame, "app_ms", ms(stats.app_ns));
    set(&frame, "layout_ms", ms(stats.layout_ns));
    set(&frame, "layout_place_ms", ms(stats.layout_place_ns));
    set(&frame, "layout_motion_ms", ms(stats.layout_motion_ns));
    set(&frame, "layout_order_ms", ms(stats.layout_order_ns));
    set(&frame, "interact_ms", ms(stats.interact_ns));
    set(&frame, "semantics_ms", ms(stats.semantics_ns));
    set(&frame, "paint_ms", ms(stats.paint_ns));
    set(&frame, "raster_ms", ms(host.raster_ns));
    set(&frame, "present_ms", ms(host.present_ns));
    text(&frame, "text_build", &stats.text_build);
    text(&frame, "text_layout", &stats.text_layout);
    text(&frame, "text_paint", &stats.text_paint);
    text(&frame, "text_raster", &stats.text_raster);
    for (key, value) in [
        ("builds", f64::from(stats.builds)),
        ("nodes", f64::from(stats.nodes)),
        ("skipped_nodes", f64::from(stats.skipped_nodes)),
        ("visible_nodes", f64::from(stats.visible_nodes)),
        ("painted_nodes", f64::from(stats.painted_nodes)),
        ("painters", f64::from(stats.painters)),
        ("outside_nodes", f64::from(stats.outside_nodes)),
        ("outside_painters", f64::from(stats.outside_painters)),
        ("commands", f64::from(stats.commands)),
        ("damage_px", stats.damage_px as f64),
        ("present_px", stats.present_px as f64),
        ("hover", (stats.hover & 0xffff_ffff_ffff) as f64),
        ("inputs", f64::from(host.inputs)),
        ("scale", f64::from(host.scale)),
        ("width", f64::from(host.width)),
        ("height", f64::from(host.height)),
    ] {
        set(&frame, key, JsValue::from_f64(value));
    }
    set(&frame, "settled", JsValue::from_bool(stats.settled));
    set(&frame, "quiet", JsValue::from_bool(stats.quiet));
    if frames.length() as usize >= CAPACITY
        && let Ok(trim) = Reflect::get(&global, &"trim".into()).and_then(|trim| trim.dyn_into::<Function>())
    {
        let _ = trim.call1(&global, &JsValue::from_f64((CAPACITY / 2) as f64));
    }
    frames.push(&frame);
}
