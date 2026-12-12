//! per frame cost counters, compiled only with the `frame-stats` feature
//!
//! the tree times the phases it runs and counts what they touch, the host adds what it runs itself
//! (raster, presenting) through [`Tree::last_frame_stats_mut`](crate::Tree::last_frame_stats_mut). without
//! the feature none of it exists

use core::sync::atomic::{AtomicUsize, Ordering};

/// the clock the stats read, nanoseconds from any fixed origin
static CLOCK: AtomicUsize = AtomicUsize::new(0);

/// sets the clock, a host without one gets zero durations. `performance.now()` on the web, an `Instant` elsewhere
pub fn set_clock(clock: fn() -> u64) {
    CLOCK.store(clock as usize, Ordering::Relaxed);
}

/// nanoseconds on the clock set by [`set_clock`], zero before one is set
#[inline]
pub fn now() -> u64 {
    let clock = CLOCK.load(Ordering::Relaxed);
    if clock == 0 {
        return 0;
    }
    // safety: only `set_clock` stores a nonzero value, and it stores a `fn() -> u64`
    let clock: fn() -> u64 = unsafe { core::mem::transmute(clock) };
    clock()
}

/// what a text system spent, by operation. text systems add to it, the tree reads the difference over a phase
pub const TEXT_SHAPE: usize = 0;
pub const TEXT_MEASURE: usize = 1;
pub const TEXT_RESOLVE: usize = 2;
pub const TEXT_RASTER: usize = 3;
/// a layout the text system had cached, counted in `calls` only
pub const TEXT_HIT: usize = 4;
/// a layout the text system had to build, counted in `calls` only
pub const TEXT_MISS: usize = 5;
pub const TEXT_KINDS: usize = 6;

static TEXT_NS: [Counter; TEXT_KINDS] = [const { Counter::new() }; TEXT_KINDS];
static TEXT_CALLS: [Counter; TEXT_KINDS] = [const { Counter::new() }; TEXT_KINDS];

/// a `u64` that only grows, shared by `static`s
#[cfg(target_has_atomic = "64")]
struct Counter(core::sync::atomic::AtomicU64);

#[cfg(target_has_atomic = "64")]
impl Counter {
    const fn new() -> Self {
        Self(core::sync::atomic::AtomicU64::new(0))
    }

    fn add(&self, value: u64) {
        self.0.fetch_add(value, Ordering::Relaxed);
    }

    fn get(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }
}

/// without 64 bit atomics the counter is two 32 bit halves. a read that races an add that carries can be off by
/// 2^32, which stats of a single threaded frame loop never meet
#[cfg(not(target_has_atomic = "64"))]
struct Counter(core::sync::atomic::AtomicU32, core::sync::atomic::AtomicU32);

#[cfg(not(target_has_atomic = "64"))]
impl Counter {
    const fn new() -> Self {
        Self(
            core::sync::atomic::AtomicU32::new(0),
            core::sync::atomic::AtomicU32::new(0),
        )
    }

    fn add(&self, value: u64) {
        let low = self.0.fetch_add(value as u32, Ordering::Relaxed);
        let carry = u32::from(low.checked_add(value as u32).is_none());
        self.1
            .fetch_add(((value >> 32) as u32).wrapping_add(carry), Ordering::Relaxed);
    }

    fn get(&self) -> u64 {
        (u64::from(self.1.load(Ordering::Relaxed)) << 32) | u64::from(self.0.load(Ordering::Relaxed))
    }
}

/// records one text operation of `kind` that took `ns`
#[inline]
pub fn add_text(kind: usize, ns: u64) {
    TEXT_NS[kind].add(ns);
    TEXT_CALLS[kind].add(1);
}

/// the text totals so far, nanoseconds then calls
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct TextTotals {
    pub ns: [u64; TEXT_KINDS],
    pub calls: [u64; TEXT_KINDS],
}

impl TextTotals {
    pub fn read() -> Self {
        let mut totals = Self::default();
        for kind in 0..TEXT_KINDS {
            totals.ns[kind] = TEXT_NS[kind].get();
            totals.calls[kind] = TEXT_CALLS[kind].get();
        }
        totals
    }

    pub fn since(self, before: Self) -> Self {
        let mut totals = Self::default();
        for kind in 0..TEXT_KINDS {
            totals.ns[kind] = self.ns[kind].wrapping_sub(before.ns[kind]);
            totals.calls[kind] = self.calls[kind].wrapping_sub(before.calls[kind]);
        }
        totals
    }

    pub fn add(&mut self, other: Self) {
        for kind in 0..TEXT_KINDS {
            self.ns[kind] += other.ns[kind];
            self.calls[kind] += other.calls[kind];
        }
    }

    pub fn total_ns(&self) -> u64 {
        self.ns.iter().sum()
    }
}

/// the cost of one frame, from the first build of it to the end of its paint, plus what the host adds
///
/// durations are nanoseconds. a frame can hold several builds, one per queued input, and the durations
/// of the builds and layouts add up
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct FrameStats {
    /// builds and layouts in the frame
    pub builds: u32,
    /// every build, including the closure of the app and what the tree does around it
    pub build_ns: u64,
    /// the closure of the app alone, a part of `build_ns`
    pub app_ns: u64,
    /// every `Tree::layout`
    pub layout_ns: u64,
    /// the phases of the layout, which add up to `layout_ns` less the clock reads between them:
    /// `layout_place_ns + layout_motion_ns + layout_order_ns + interact_ns + semantics_ns`
    ///
    /// sizing and positioning
    pub layout_place_ns: u64,
    /// following the motions of the nodes and lifting those that fly, up to the paint order
    pub layout_motion_ns: u64,
    /// paint order and clips
    pub layout_order_ns: u64,
    /// binding interactions
    pub interact_ns: u64,
    /// semantics, with the settle check and dropping the animations, motions and timers nothing built
    pub semantics_ns: u64,
    /// `Tree::paint`, the painters recording their commands
    pub paint_ns: u64,
    /// the renderer drawing the commands, set by the host
    pub raster_ns: u64,
    /// handing the pixels to the system, set by the host
    pub present_ns: u64,
    /// text systems time by phase, `[shape, measure, resolve, rasterize, hit, miss]`. shaping happens in the build,
    /// measuring in the layout, resolving in the paint and rasterizing in the raster. `hit` and `miss` count the
    /// layouts a text system served from its cache and built, they have no duration
    pub text_build: TextTotals,
    pub text_layout: TextTotals,
    pub text_paint: TextTotals,
    pub text_raster: TextTotals,
    /// nodes in the tree after the last build
    pub nodes: u32,
    /// nodes of the tree that stand in for subtrees a [`Lazy`](crate::Lazy) left out, which nothing builds, sizes
    /// or paints, so `nodes - skipped_nodes` is what the app built
    pub skipped_nodes: u32,
    /// nodes whose area shows after clipping and the screen
    pub visible_nodes: u32,
    /// nodes that have painters
    pub painted_nodes: u32,
    /// painters that ran
    pub painters: u32,
    /// nodes that painted although their area, grown by [`MARGIN`], shows nothing: what culling would skip
    pub outside_nodes: u32,
    /// the painters of those nodes
    pub outside_painters: u32,
    /// commands the renderer holds, set by the host
    pub commands: u32,
    /// pixels the renderer redrew, set by the host
    pub damage_px: u64,
    /// pixels the host copied to the system, the bounding box of the damage, set by the host
    pub present_px: u64,
    /// the widget under the mouse after the frame, as a number, zero for none. two frames with the same value
    /// have the same hover, which is all a widget that only reacts to hovering can tell
    pub hover: u64,
    /// at least one build of the frame was a settling build, an input-less build that followed an interaction
    pub settled: bool,
    /// every build of the frame had no input: a timer, a requested frame or a settle
    pub quiet: bool,
}

/// logical pixels a painter may draw outside its area, for the count of painters outside the clip
pub const MARGIN: f32 = 16.0;

/// what the tree keeps between the calls
#[derive(Default)]
pub(crate) struct Recorder {
    pub current: FrameStats,
    pub last: FrameStats,
    pub frame_open: bool,
}

impl Recorder {
    /// the first build of a frame clears what the one before left
    pub fn begin_build(&mut self, quiet: bool, settled: bool) {
        if !self.frame_open {
            self.current = FrameStats {
                quiet: true,
                ..FrameStats::default()
            };
            self.frame_open = true;
        }
        self.current.quiet &= quiet;
        self.current.settled |= settled;
    }

    pub fn end_frame(&mut self) {
        self.last = self.current;
        self.frame_open = false;
    }
}
