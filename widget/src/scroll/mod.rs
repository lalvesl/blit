pub use self::{
    area::{Scroll, ScrollBar, ScrollContent},
    list::{Rows, ScrollList, ScrollListState},
};

mod area;
mod list;

use core::time::Duration;

use blit::{
    Actions, Animation, AnimationOptions, Axis, Id, Layout, LayoutCx, NodeId, Number, Point, Role, Scalar, Scope,
    SemanticState, Semantics, Ui, Value, internal::animator::Animator,
};

use crate::{Context, interact};

/// persistent scroll position and motion
#[derive(Debug, Default)]
pub struct ScrollState<T> {
    /// scroll position which may temporarily be outside the scrollable range after a request
    pub offset: T,
    pub content_extent: T,
    pub viewport_extent: T,
    inertia: Inertia,
    request: Request<T>,
    /// how far the end of the viewport lies under a soft keyboard or another host overlay, so the content
    /// can scroll that much past its end
    end_inset: T,
    /// builds left in which to keep the focused node in view after the visible area changed
    reveal_frames: u8,
}

#[derive(Debug, Default)]
struct Inertia {
    velocity: f32,
    tracking: bool,
    last_frame: Option<Duration>,
    remainder: f32,
    sample_time: Option<Duration>,
    pending_delta: f32,
    /// when the content last moved by input
    latch: Option<Duration>,
}

/// how long a scroll area keeps taking wheel steps after it last moved
const LATCH: Duration = Duration::from_millis(250);

impl<T: Scalar> ScrollState<T> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn maximum_offset(&self) -> T {
        (self.content_extent + self.end_inset - self.viewport_extent).max(T::ZERO)
    }

    pub fn scroll_by(&mut self, amount: T) {
        self.scroll_to(self.offset.endpoint(amount));
    }

    /// queues an offset resolved against the scroll area's measured limits
    /// retargeting carries existing request velocity
    pub fn scroll_to(&mut self, offset: T) {
        self.inertia.stop();
        self.request.target = Goal::Offset(offset);
    }

    /// queues a node of the scroll content to reveal within the viewport
    pub fn reveal(&mut self, target: Id) {
        self.inertia.stop();
        self.request.target = Goal::Node(target);
        self.request.missed = false;
    }

    /// sets the offset immediately without animation
    pub fn jump_to(&mut self, offset: T) {
        self.stop();
        self.offset = offset;
    }

    pub fn stop(&mut self) {
        self.inertia.stop();
        self.request = Request::default();
    }

    pub fn is_moving(&self) -> bool {
        match self.request.target {
            Goal::None => self.inertia.velocity != 0.0,
            Goal::Offset(_) | Goal::Node(_) => true,
        }
    }
}

impl Inertia {
    fn stop(&mut self) {
        self.remainder = 0.0;
        self.velocity = 0.0;
        self.tracking = false;
        self.sample_time = None;
        self.pending_delta = 0.0;
    }

    fn pixel_delta<T: Scalar>(&mut self, amount: f32) -> T {
        let delta = amount + self.remainder;
        let whole = if amount == 0.0 { T::ZERO } else { T::from_f32(delta) };
        self.remainder = delta - whole.to_f32();
        whole
    }
}

#[derive(Debug, Default)]
struct Request<T> {
    target: Goal<T>,
    animator: Option<Animator<T, 1>>,
    // the node target was missing from the previous build, which may have added it
    missed: bool,
}

#[derive(Clone, Copy, Debug, Default)]
enum Goal<T> {
    #[default]
    None,
    Offset(T),
    Node(Id),
}

#[derive(Clone, Copy)]
struct ScrollLayout<T> {
    axis: Axis,
    offset: T,
    viewport_extent: T,
    end_inset: T,
    scrollbar: Scrollbar<T>,
}

#[derive(Clone, Copy)]
struct ThumbProgress {
    position: f32,
    visible_fraction: f32,
}

#[derive(Clone, Copy, Default)]
enum ScrollItem {
    #[default]
    Content,
    Track,
    Thumb,
}

impl<C: Context<Scalar = T>, T: Scalar> Layout<C> for ScrollLayout<T> {
    type Item = ScrollItem;

    fn fit(&self, ui: &mut LayoutCx<'_, C, Self::Item>, axis: Axis) -> blit::Fit<T> {
        let (Some(content), bars) = scroll_parts(ui) else {
            return blit::Fit::ZERO;
        };
        let mut extent = ui.fit(content, axis);
        if axis == self.axis {
            extent.min = T::ZERO;
        } else if !self.scrollbar.floating
            && let Some((track, _)) = bars
        {
            let track_fit = ui.fit(track, axis);
            extent.min = extent.min.endpoint(track_fit.min);
            extent.natural = extent.natural.endpoint(track_fit.natural);
        }
        extent
    }

    fn distribute(&self, ui: &mut LayoutCx<'_, C, Self::Item>, axis: Axis, extent: T) {
        let (Some(content), bars) = scroll_parts(ui) else {
            return;
        };
        if axis == self.axis {
            let content_extent = ui.set_extent(content, ui.fit(content, axis).natural);
            let maximum = (content_extent + self.end_inset - extent).max(T::ZERO);
            let offset = self.offset.clamp(T::ZERO, maximum);
            if extent != self.viewport_extent || offset != self.offset {
                ui.request_frame();
            }
            ui.set_offset(content, -offset);
            if let Some((track, thumb)) = bars {
                if maximum > T::ZERO {
                    let progress = ThumbProgress {
                        position: offset.to_f32() / maximum.to_f32(),
                        visible_fraction: if content_extent > T::ZERO {
                            extent.to_f32() / content_extent.to_f32()
                        } else {
                            1.0
                        },
                    };
                    self.scrollbar.distribute_main(ui, extent, progress, track, thumb);
                } else {
                    // move past the clipped viewport so non-zero min constraints stay hidden
                    ui.set_extent(track, T::ZERO);
                    ui.set_offset(track, extent);
                    ui.set_extent(thumb, T::ZERO);
                    ui.set_offset(thumb, extent);
                }
            }
        } else {
            let thickness = bars.map_or(T::ZERO, |(track, _)| ui.fit(track, axis).natural.min(extent));
            let gutter = if self.scrollbar.floating { T::ZERO } else { thickness };
            ui.set_extent(content, (extent - gutter).max(T::ZERO));
            ui.set_offset(content, T::ZERO);
            if let Some((track, thumb)) = bars {
                self.scrollbar.distribute_cross(ui, extent, thickness, track, thumb);
            }
        }
    }
}

fn scroll_parts<C: Context>(ui: &LayoutCx<'_, C, ScrollItem>) -> (Option<NodeId>, Option<(NodeId, NodeId)>) {
    let (mut content, mut track, mut thumb) = (None, None, None);
    for child in ui.children() {
        match *ui.item(child) {
            ScrollItem::Content => content = Some(child),
            ScrollItem::Track => track = Some(child),
            ScrollItem::Thumb => thumb = Some(child),
        }
    }
    (content, track.zip(thumb))
}

#[derive(Clone, Copy)]
struct Scrollbar<T> {
    minimum: T,
    floating: bool,
}

impl<T: Scalar> Scrollbar<T> {
    fn distribute_main<C: Context<Scalar = T>, I: 'static>(
        &self,
        ui: &mut LayoutCx<'_, C, I>,
        extent: T,
        progress: ThumbProgress,
        track: NodeId,
        thumb: NodeId,
    ) {
        ui.set_extent(track, extent);
        ui.set_offset(track, T::ZERO);
        let thumb_extent = T::from_f32(extent.to_f32() * progress.visible_fraction)
            .max(self.minimum.max(T::ZERO))
            .min(extent);
        let thumb_extent = ui.set_extent(thumb, thumb_extent);
        let thumb_offset = T::from_f32(progress.position * (extent - thumb_extent).max(T::ZERO).to_f32());
        ui.set_offset(thumb, thumb_offset);
    }

    fn distribute_cross<C: Context<Scalar = T>, I: 'static>(
        &self,
        ui: &mut LayoutCx<'_, C, I>,
        extent: T,
        thickness: T,
        track: NodeId,
        thumb: NodeId,
    ) {
        let thickness = ui.set_extent(track, thickness);
        ui.set_offset(track, extent - thickness);
        ui.set_extent(thumb, thickness);
        ui.set_offset(thumb, extent - thickness);
    }
}

/// updates scroll input and motion returning thumb activity and viewport availability
/// uses the content and thumb children for geometry when present
fn update<C: Context>(
    state: &mut ScrollState<C::Scalar>,
    ui: &mut Ui<'_, C>,
    parts: Scope,
    axis: Axis,
    scroll_speed: f32,
    inertia_friction: f32,
) -> (bool, bool, bool) {
    let viewport_known = if let Some(area) = ui.area() {
        state.viewport_extent = axis.extent(area.size());
        true
    } else {
        false
    };
    let content_id = ui.resolve(parts, CONTENT);
    if let Some(area) = ui.node(content_id).area() {
        state.content_extent = axis.extent(area.size());
    }

    // a wheel step keeps going to this area for a moment after it last moved, so a flick that reaches the
    // edge is not handed to the parent halfway
    let now = ui.time();
    let latched = holds_wheel(state, now);
    let maximum = state.maximum_offset();
    let limits = (
        latched || state.offset > C::Scalar::ZERO,
        latched || state.offset < maximum,
    );
    let motion = content_input(ui, axis, limits);
    let before = state.offset;
    if motion.active || motion.deactivated || motion.delta != Point::ZERO {
        state.request = Request::default();
    }
    let maximum = state.maximum_offset();
    let (thumb_active, scrollbar) = scrollbar_input(&mut state.inertia, ui, parts, axis, state.viewport_extent);
    if let Some(action) = scrollbar {
        state.request = Request::default();
        match action {
            ScrollbarInput::Thumb(delta) => move_by(state, delta * maximum.to_f32()),
            ScrollbarInput::Track(position) => {
                state.offset = C::Scalar::from_f32(position * maximum.to_f32()).clamp(C::Scalar::ZERO, maximum);
                state.inertia.remainder = 0.0;
            }
            ScrollbarInput::Idle => {}
        }
    } else {
        let delta = content_motion(
            &mut state.inertia,
            ui,
            axis,
            scroll_speed,
            inertia_friction,
            state.viewport_extent.to_f32(),
            motion,
        );
        move_by(state, delta);
    }
    // only real movement latches, so wheel steps spun against an edge go on to the parent after the window
    if state.offset != before {
        state.inertia.latch = Some(now);
    }
    // a contact, a scrollbar drag or inertia moves the content, which a reveal must not fight
    let busy = motion.active || motion.delta != Point::ZERO || thumb_active || state.inertia.velocity != 0.0;
    (thumb_active, viewport_known, busy)
}

enum ScrollbarInput {
    Thumb(f32),
    Track(f32),
    Idle,
}

fn scrollbar_input<C: Context>(
    state: &mut Inertia,
    ui: &mut Ui<'_, C>,
    scroll: Scope,
    axis: Axis,
    viewport_extent: C::Scalar,
) -> (bool, Option<ScrollbarInput>) {
    let thumb_id = ui.resolve(scroll, THUMB);
    let track_id = ui.resolve(scroll, TRACK);
    let (thumb_area, thumb, thumb_drag) = {
        let mut part = ui.node(thumb_id);
        (
            part.area(),
            part.interact(interact::press()),
            part.interact(interact::drag()),
        )
    };
    let (track_area, track, track_drag) = {
        let mut part = ui.node(track_id);
        (
            part.area(),
            part.interact(interact::press()),
            part.interact(interact::drag()),
        )
    };
    let active = thumb.active || track.active || thumb_drag.active || track_drag.active;
    // cancelled drags leave the offset alone
    let thumb_moved = thumb_drag.active || thumb_drag.released;
    let track_delta = match axis {
        Axis::Horizontal => track_drag.delta.x,
        Axis::Vertical => track_drag.delta.y,
    };
    let track_moved = track_drag.active || track_drag.released && track_delta != C::Scalar::ZERO;
    if !thumb_moved && !track.activated && !track_moved {
        return (active, None);
    }
    state.last_frame = Some(ui.time());
    let extent = thumb_area.map_or(C::Scalar::ZERO, |area| axis.extent(area.size()));
    let travel = viewport_extent - extent;
    state.velocity = 0.0;
    state.tracking = false;
    if travel <= C::Scalar::ZERO {
        return (active, Some(ScrollbarInput::Idle));
    }
    let travel = travel.to_f32();
    let action = if thumb_moved {
        let delta = match axis {
            Axis::Horizontal => thumb_drag.delta.x,
            Axis::Vertical => thumb_drag.delta.y,
        };
        ScrollbarInput::Thumb(delta.to_f32() / travel)
    } else {
        let pointer = if track_moved {
            Some(track_drag.position)
        } else {
            track.contact.and_then(|id| ui.contact_position(id))
        };
        match (track_area, pointer) {
            (Some(track), Some(pointer)) => {
                let position = match axis {
                    Axis::Horizontal => pointer.x - track.x,
                    Axis::Vertical => pointer.y - track.y,
                };
                ScrollbarInput::Track(((position.to_f32() - extent.to_f32() / 2.0) / travel).clamp(0.0, 1.0))
            }
            _ => ScrollbarInput::Idle,
        }
    };
    (active, Some(action))
}

/// wheel scrolling and touch panning over the content
fn content_input<C: Context>(
    ui: &mut Ui<'_, C>,
    axis: Axis,
    (can_start, can_end): (bool, bool),
) -> interact::scroll::Response {
    let scroll = ui.interact(interact::scroll().axis(axis).can_start(can_start).can_end(can_end));
    let pan = ui.interact(interact::drag().axis(axis).touch_only(true));
    if !pan.active && !pan.deactivated {
        return scroll;
    }
    // touches pan the content, moving it against the finger
    interact::scroll::Response {
        active: pan.active,
        activated: pan.activated,
        deactivated: pan.deactivated,
        released: pan.released,
        delta: Point::new(-pan.delta.x.to_f32(), -pan.delta.y.to_f32()),
        continuous: true,
        pages: Point::ZERO,
    }
}

fn content_motion<C: Context>(
    state: &mut Inertia,
    ui: &mut Ui<'_, C>,
    axis: Axis,
    scroll_speed: f32,
    inertia_friction: f32,
    viewport_extent: f32,
    motion: interact::scroll::Response,
) -> f32 {
    let now = ui.time();
    let previous = state.last_frame.replace(now);
    let elapsed = previous.map_or(0.0, |previous| now.saturating_sub(previous).as_secs_f32());
    if matches!(ui.input(), blit::input::Input::Touch { phase: blit::input::TouchPhase::Down, position, .. }
        if ui.area().is_some_and(|area| area.contains(*position)))
    {
        state.stop();
        state.sample_time = Some(now);
        return 0.0;
    }
    let moving = motion.active || motion.deactivated || motion.delta != Point::ZERO || motion.pages != Point::ZERO;
    let delta = match axis {
        Axis::Horizontal => motion.delta.x,
        Axis::Vertical => motion.delta.y,
    };
    let mut direct_delta = delta * scroll_speed;
    direct_delta += viewport_extent
        * match axis {
            Axis::Horizontal => motion.pages.x,
            Axis::Vertical => motion.pages.y,
        };
    if motion.continuous {
        if motion.activated || motion.deactivated && !motion.released {
            state.velocity = 0.0;
            state.pending_delta = 0.0;
        }
        if motion.activated {
            if matches!(ui.input(), blit::input::Input::Touch { .. }) {
                let distance = libm::hypotf(motion.delta.x, motion.delta.y);
                if distance > 0.0 {
                    direct_delta *= (1.0 - C::SLOP.to_f32() / distance).max(0.0);
                }
            } else {
                state.sample_time = previous;
            }
        }
        state.tracking = motion.active;
    } else if moving {
        state.velocity = 0.0;
        state.tracking = false;
    }

    if motion.continuous && (motion.active || motion.released) {
        let sample_time = state.sample_time.get_or_insert(previous.unwrap_or(now));
        let sample_elapsed = now.saturating_sub(*sample_time).as_secs_f32();
        if delta != 0.0 {
            state.pending_delta += delta * scroll_speed;
            if sample_elapsed > 0.0 {
                let velocity = (state.pending_delta / sample_elapsed).clamp(-MAX_SCROLL_VELOCITY, MAX_SCROLL_VELOCITY);
                state.velocity = if state.velocity == 0.0 {
                    velocity
                } else {
                    (state.velocity + velocity) * 0.5
                };
                state.pending_delta = 0.0;
                *sample_time = now;
            }
        } else if sample_elapsed >= 0.1 {
            state.velocity = 0.0;
        }
    }

    if !state.tracking && state.velocity != 0.0 {
        let elapsed = if moving { 0.0 } else { elapsed };
        let decay = libm::expf(-inertia_friction * elapsed);
        let delta = state.velocity * (1.0 - decay) / inertia_friction;
        state.velocity *= decay;
        direct_delta += delta;
        if state.velocity.abs() < MIN_SCROLL_VELOCITY {
            state.velocity = 0.0;
        } else {
            ui.request_frame();
        }
    }
    direct_delta
}

fn animate<C: Context>(
    state: &mut ScrollState<C::Scalar>,
    ui: &mut Ui<'_, C>,
    animation: Animation,
    viewport_known: bool,
) {
    let request = &mut state.request;
    let target = match request.target {
        // the widget that holds the content turns a node goal into an offset first
        Goal::None | Goal::Node(_) => return,
        _ if !viewport_known => {
            ui.request_frame();
            return;
        }
        Goal::Offset(offset) => offset,
    };
    request.target = Goal::Offset(target);
    // bounds here describe the previous frame, so clamping a destination now would
    // stop at the old end when content is appended and scrolled to in the same frame
    // bound the moving position, then pass the original destination to layout when motion ends
    // layout clamps it to the new content size and the next update clamps state.offset
    let maximum = (state.content_extent + state.end_inset - state.viewport_extent).max(C::Scalar::ZERO);
    let goal = if target.is_finite() {
        target
    } else {
        target.clamp(C::Scalar::ZERO, maximum)
    };
    let animator = request
        .animator
        .get_or_insert_with(|| Animator::new([state.offset], Animation::default()));
    animator.advance(
        [goal],
        [true],
        animation,
        AnimationOptions::default(),
        ui.time(),
        ui.preferences().reduced_motion,
        true,
    );
    let offset = animator.clamp(0, C::Scalar::ZERO, maximum, ui.time());
    if animator.is_active() {
        state.offset = offset;
        ui.request_frame();
    } else {
        state.offset = target;
        *request = Request::default();
    }
}

/// describes a scrolling node, advertising the directions it can still move
fn semantics(role: Role, axis: Axis, before: bool, after: bool, value: Option<Number>) -> Semantics<'static> {
    let (orientation, before_action, after_action) = match axis {
        Axis::Horizontal => (SemanticState::HORIZONTAL, Actions::SCROLL_LEFT, Actions::SCROLL_RIGHT),
        Axis::Vertical => (SemanticState::VERTICAL, Actions::SCROLL_UP, Actions::SCROLL_DOWN),
    };
    let mut actions = if value.is_some() {
        Actions::SET_VALUE
    } else {
        Actions::NONE
    };
    if before {
        actions |= before_action;
    }
    if after {
        actions |= after_action;
    }
    let semantics = Semantics::new(role).state(orientation).actions(actions);
    match value {
        Some(number) => semantics.value(Value::Number(number)),
        None => semantics,
    }
}

/// whether `state` still takes wheel steps it can no longer act on: it moved within [`LATCH`] or is moving on
/// its own (inertia, a requested scroll)
fn holds_wheel<T: Scalar>(state: &ScrollState<T>, now: Duration) -> bool {
    state.inertia.latch.is_some_and(|last| now.saturating_sub(last) < LATCH) || state.is_moving()
}

fn move_by<T: Scalar>(state: &mut ScrollState<T>, amount: f32) {
    let maximum = state.maximum_offset();
    let whole = state.inertia.pixel_delta(amount);
    let offset = state.offset.endpoint(whole);
    state.offset = offset.clamp(T::ZERO, maximum);
    if state.offset != offset
        || (state.offset == T::ZERO && state.inertia.remainder < 0.0)
        || (state.offset == maximum && state.inertia.remainder > 0.0)
    {
        state.inertia.remainder = 0.0;
        state.inertia.velocity = 0.0;
    }
}

// children of a scroll node, keyed in its own scope
const CONTENT: u8 = 0;
const TRACK: u8 = 1;
const THUMB: u8 = 2;
const MIN_SCROLL_VELOCITY: f32 = 5.0;
const MAX_SCROLL_VELOCITY: f32 = 12_000.0;

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use blit::{Constraints, FrameInfo, Size, Spring, Tree, input::Input};

    use super::*;
    use crate::test::TestContext;

    #[test]
    fn release_preserves_recent_velocity() {
        for gap in [0, 16, 33, 100, 500] {
            let mut tree = Tree::default();
            let mut inertia = Inertia {
                velocity: 1000.0,
                tracking: true,
                last_frame: Some(Duration::from_millis(64)),
                sample_time: Some(Duration::from_millis(64)),
                ..Inertia::default()
            };
            tree.build(
                &mut TestContext,
                FrameInfo::new(Size::uniform(200.0)),
                Duration::from_millis(64 + gap),
                Input::None,
                |mut ui: Ui<'_, TestContext>| {
                    content_motion(
                        &mut inertia,
                        &mut ui,
                        Axis::Vertical,
                        1.0,
                        2.5,
                        200.0,
                        interact::scroll::Response {
                            continuous: true,
                            released: true,
                            deactivated: true,
                            ..Default::default()
                        },
                    );
                },
            );
            assert_eq!(inertia.velocity, if gap < 100 { 1000.0 } else { 0.0 });
        }
    }

    #[test]
    fn touch_motion_stops_and_survives_batched_release() {
        use blit::input::TouchPhase;

        for held in [false, true] {
            let mut tree = Tree::default();
            let mut state = ScrollState::<f32>::new();
            let mut step = |millis, phase: Option<TouchPhase>, y| {
                tree.build(
                    &mut TestContext,
                    FrameInfo::new(Size::uniform(200.0)),
                    Duration::from_millis(millis),
                    phase.map_or(Input::None, |phase| Input::Touch {
                        id: 1,
                        position: Point::new(50.0, y),
                        phase,
                    }),
                    |ui: Ui<'_, TestContext>| {
                        Scroll::new(&mut state)
                            .begin(ui)
                            .content(|mut ui| {
                                ui.measure(|_, bounds| bounds.constrain(Size::new(200.0, 4000.0)));
                            })
                            .scrollbar(|_| {}, |_, _| {})
                    },
                );
                tree.layout(&mut TestContext);
                (state.offset, state.is_moving())
            };
            step(0, None, 0.0);
            step(16, None, 0.0);
            step(32, Some(TouchPhase::Down), 180.0);
            let (offset, _) = step(48, Some(TouchPhase::Move), 150.0);
            assert!((offset - 24.0).abs() < 0.001);
            if held {
                assert!(!step(500, Some(TouchPhase::Up), 150.0).1);
                assert_eq!(step(516, None, 0.0).0, offset);
            } else {
                assert!(step(48, Some(TouchPhase::Up), 130.0).1);
                let (coasting, _) = step(64, None, 0.0);
                assert!(coasting > offset + 20.0);
                assert_eq!(step(80, Some(TouchPhase::Down), 100.0), (coasting, false));
                assert_eq!(step(96, None, 0.0), (coasting, false));
            }
        }
    }

    #[test]
    fn scrollbars_appear_on_overflow_and_floating_ones_leave_the_content_width() {
        for (floating, height, width) in [(false, 400.0, 199.0), (true, 400.0, 200.0), (false, 100.0, 199.0)] {
            let mut tree = Tree::default();
            let mut state = ScrollState::<f32>::new();
            let mut step = || {
                crate::test::step(&mut tree, Input::None, |ui: Ui<'_, TestContext>| {
                    let (area, track) = (Cell::new(None), Cell::new(None));
                    Scroll::new(&mut state)
                        .floating(floating)
                        .begin(ui)
                        .content(|mut ui| {
                            area.set(ui.area());
                            ui.measure(move |_, bounds| Size::new(bounds.max.width, height))
                        })
                        .scrollbar(
                            |mut ui| {
                                track.set(ui.area());
                                ui.constrain(Constraints {
                                    min: Size::uniform(1.0),
                                    max: Size::uniform(f32::INFINITY),
                                });
                            },
                            |_, _| {},
                        );
                    (area.get(), track.get())
                })
            };
            step();
            let (area, track) = step();
            assert_eq!(area.unwrap().width, width);
            let track = track.unwrap();
            assert_eq!(track.y < 200.0 && track.height > 0.0, height > 200.0);
        }
    }

    #[test]
    fn requests_and_focus_reveal_content() {
        let mut tree = Tree::default();
        let mut state = ScrollState::<f32>::new();
        let focused = Cell::new(None);
        let target = Cell::new(None);
        let mut step = |state: &mut ScrollState<f32>| {
            for _ in 0..3 {
                crate::test::step(&mut tree, Input::None, |ui: Ui<'_, TestContext>| {
                    Scroll::new(state)
                        .begin(ui)
                        .content(|ui| {
                            let mut rows = ui.layout(crate::layout::flex::column());
                            for index in 10..20u8 {
                                let mut row = rows.child().key(Scope::ROOT, index).ui();
                                if index == 17 {
                                    target.set(Some(row.id()));
                                }
                                row.interact(interact::focus());
                                if focused.get() == Some(index) {
                                    row.focus();
                                }
                                row.measure(|_, bounds| bounds.constrain(Size::new(200.0, 100.0)));
                            }
                        })
                        .scrollbar(|_| {}, |_, _| {})
                });
            }
            state.offset
        };
        step(&mut state);
        state.reveal(target.get().unwrap());
        assert_eq!(step(&mut state), 600.0);
        assert!(!state.is_moving());
        // a focus change reveals once, so scrolling away from a row that stays focused sticks
        state.scroll_to(0.0);
        step(&mut state);
        focused.set(Some(17));
        assert_eq!(step(&mut state), 600.0);
        state.scroll_to(0.0);
        assert_eq!(step(&mut state), 0.0);
    }

    #[test]
    fn animated_requests_retarget_bound_and_settle() {
        let mut tree = Tree::default();
        let mut state = ScrollState {
            content_extent: 1000.0,
            viewport_extent: 100.0,
            ..ScrollState::default()
        };
        let spring = Spring::new(0.500, 0.3).rest(0.01, 0.01);
        let mut step = |state: &mut ScrollState<f32>, animation: Animation, millis| {
            tree.build(
                &mut TestContext,
                FrameInfo::new(Size::uniform(100.0)),
                Duration::from_millis(millis),
                Input::None,
                |mut ui: Ui<'_, TestContext>| animate(state, &mut ui, animation, true),
            );
            tree.layout(&mut TestContext);
        };
        state.scroll_to(500.0);
        step(&mut state, spring.into(), 0);
        step(&mut state, spring.into(), 30);
        let moving = state.offset;
        assert!(moving > 0.0 && moving < 500.0);
        state.scroll_to(0.0);
        step(&mut state, spring.into(), 30);
        assert_eq!(state.offset, moving);
        step(&mut state, spring.into(), 31);
        assert!(state.offset > moving);
        state.scroll_to(10_000.0);
        step(&mut state, spring.into(), 31);
        step(&mut state, spring.into(), 2000);
        move_by(&mut state, 0.0);
        assert_eq!(state.offset, 900.0);
        assert!(!state.is_moving());
        assert!(state.request.animator.is_none());
        state.scroll_to(300.0);
        step(&mut state, Animation::default(), 2000);
        assert_eq!(state.offset, 300.0);
        assert!(!tree.has_pending_redraw());
    }

    // an inner and an outer area, the wheel over the inner one
    struct Nest {
        tree: Tree<TestContext>,
        outer: ScrollState<f32>,
        inner: ScrollState<f32>,
        inner_height: f32,
    }

    impl Nest {
        fn new(inner_height: f32) -> Self {
            Self {
                tree: Tree::default(),
                outer: ScrollState::new(),
                inner: ScrollState::new(),
                inner_height,
            }
        }

        fn frame(&mut self, input: Input<f32>, millis: u64) {
            let (outer, inner, height) = (&mut self.outer, &mut self.inner, self.inner_height);
            self.tree.build(
                &mut TestContext,
                FrameInfo::new(Size::uniform(200.0)),
                Duration::from_millis(millis),
                input,
                |ui: Ui<'_, TestContext>| {
                    Scroll::new(outer)
                        .begin(ui)
                        .content(|ui| {
                            let mut column = ui.layout(crate::layout::flex::column());
                            let mut slot = column.child().ui();
                            slot.constrain(Constraints::tight(Size::new(200.0, 100.0)));
                            Scroll::new(inner)
                                .begin(slot)
                                .content(|mut ui| {
                                    ui.measure(move |_, bounds| bounds.constrain(Size::new(200.0, height)))
                                })
                                .scrollbar(|_| {}, |_, _| {});
                            column
                                .child()
                                .ui()
                                .measure(|_, bounds| bounds.constrain(Size::new(200.0, 1000.0)));
                        })
                        .scrollbar(|_| {}, |_, _| {});
                },
            );
            self.tree.layout(&mut TestContext);
        }

        fn settle(&mut self, millis: u64) {
            for _ in 0..3 {
                self.frame(Input::None, millis);
            }
        }

        /// one wheel step down over the inner area, returns the offsets (outer, inner)
        fn wheel(&mut self, millis: u64) -> (f32, f32) {
            let input = Input::Scroll {
                position: Point::new(10.0, 10.0),
                delta: Point::new(0.0, 20.0),
                continuous: false,
                phase: blit::input::ScrollPhase::Moved,
                modifiers: blit::input::Modifiers::NONE,
            };
            self.frame(input, millis);
            (self.outer.offset, self.inner.offset)
        }
    }

    #[test]
    fn the_wheel_goes_to_the_inner_area_until_it_cannot_move() {
        let mut nest = Nest::new(600.0);
        nest.settle(0);
        let (outer, inner) = nest.wheel(10);
        assert_eq!(outer, 0.0);
        assert!(inner > 0.0);
        // at its end, after the latch window, a new step goes to the parent
        nest.inner.jump_to(500.0);
        nest.settle(20);
        nest.settle(400);
        let (outer, inner) = nest.wheel(420);
        assert!(outer > 0.0, "chained to the parent");
        assert_eq!(inner, 500.0);
    }

    #[test]
    fn the_latch_window_keeps_a_flick_in_the_inner_area() {
        let mut nest = Nest::new(600.0);
        nest.settle(0);
        nest.inner.jump_to(490.0);
        nest.settle(5);
        nest.wheel(10);
        assert_eq!(nest.inner.offset, 500.0, "reached its end");
        // the next steps within 250 ms stay with it even though it cannot move
        let (outer, _) = nest.wheel(100);
        assert_eq!(outer, 0.0);
        let (outer, _) = nest.wheel(200);
        assert_eq!(outer, 0.0);
        // spinning against the edge does not keep it latched: no movement, no latch
        nest.settle(700);
        let (outer, _) = nest.wheel(720);
        assert!(outer > 0.0);
    }

    // documents the core: a sequence keeps its target until a new one starts, which the web latch infers
    #[test]
    fn a_new_continuous_sequence_goes_to_the_area_under_the_pointer() {
        use blit::input::ScrollPhase::{Moved, Started};
        let mut nest = Nest::new(600.0);
        nest.settle(0);
        let step = |nest: &mut Nest, y, phase, millis| {
            let input = Input::Scroll {
                position: Point::new(10.0, y),
                delta: Point::new(0.0, 20.0),
                continuous: true,
                phase,
                modifiers: blit::input::Modifiers::NONE,
            };
            nest.frame(input, millis);
        };
        step(&mut nest, 10.0, Started, 10);
        step(&mut nest, 10.0, Moved, 20);
        let inner = nest.inner.offset;
        assert!(inner > 0.0);
        assert_eq!(nest.outer.offset, 0.0);
        // a sequence keeps its target wherever the pointer goes, which is why a backend must start new ones
        step(&mut nest, 150.0, Moved, 30);
        assert!(nest.inner.offset > inner);
        assert_eq!(nest.outer.offset, 0.0);
        // started over the part only the outer area covers
        step(&mut nest, 150.0, Started, 500);
        step(&mut nest, 150.0, Moved, 510);
        assert!(nest.outer.offset > 0.0);
    }

    #[test]
    fn an_area_without_overflow_never_takes_the_wheel() {
        let mut nest = Nest::new(50.0);
        nest.settle(0);
        let (outer, inner) = nest.wheel(10);
        assert_eq!(inner, 0.0);
        assert!(outer > 0.0);
    }

    #[test]
    fn inertia_and_the_latch_window_hold_the_wheel() {
        let mut state = ScrollState::<f32>::new();
        let at = |millis| Duration::from_millis(millis);
        assert!(!holds_wheel(&state, at(1000)));
        state.inertia.velocity = 100.0;
        assert!(holds_wheel(&state, at(1000)), "inertia keeps it");
        state.inertia.velocity = 0.0;
        state.inertia.latch = Some(at(900));
        assert!(holds_wheel(&state, at(1100)), "inside the window");
        assert!(!holds_wheel(&state, at(1200)), "after the window");
    }

    /// a horizontal control inside a vertical scroll area, with a finger
    #[test]
    fn a_horizontal_control_wins_horizontal_touch_and_the_page_keeps_vertical() {
        use blit::input::TouchPhase::{Down, Move, Up};

        use crate::test::pointer;

        // (control dragged, page offset) after a touch that starts on the control at (100, 120)
        let swipe = |to: (f32, f32)| {
            let mut tree = Tree::default();
            let mut state = ScrollState::<f32>::new();
            let (mut dragged, mut tapped) = (false, false);
            let mut millis = 0;
            let mut step = |input| {
                millis += 16;
                tree.build(
                    &mut TestContext,
                    FrameInfo::new(Size::uniform(200.0)),
                    Duration::from_millis(millis),
                    input,
                    |ui: Ui<'_, TestContext>| {
                        Scroll::new(&mut state)
                            .begin(ui)
                            .content(|ui| {
                                let mut column = ui.layout(crate::layout::flex::column());
                                {
                                    column
                                        .child()
                                        .ui()
                                        .measure(|_, bounds| bounds.constrain(Size::new(200.0, 100.0)));
                                    let mut control = column.child().ui();
                                    control.measure(|_, bounds| bounds.constrain(Size::new(200.0, 40.0)));
                                    let press = control.interact(interact::press());
                                    let drag = control.interact(interact::drag().axis(Axis::Horizontal));
                                    dragged |= drag.active;
                                    tapped |= press.clicked;
                                }
                                column
                                    .child()
                                    .ui()
                                    .measure(|_, bounds| bounds.constrain(Size::new(200.0, 4000.0)));
                            })
                            .scrollbar(|_| {}, |_, _| {})
                    },
                );
                tree.layout(&mut TestContext);
            };
            step(Input::None);
            step(Input::None);
            step(pointer(Some(1), Down, 100.0, 120.0));
            for fraction in [0.25, 0.5, 0.75, 1.0] {
                step(pointer(
                    Some(1),
                    Move,
                    100.0 + (to.0 - 100.0) * fraction,
                    120.0 + (to.1 - 120.0) * fraction,
                ));
            }
            step(pointer(Some(1), Up, to.0, to.1));
            (dragged, tapped, state.offset)
        };
        let (dragged, _, offset) = swipe((160.0, 124.0));
        assert!(
            dragged && offset == 0.0,
            "sideways moves the control only: {dragged} {offset}"
        );
        let (dragged, _, offset) = swipe((104.0, 40.0));
        assert!(!dragged && offset > 20.0, "upwards pans the page: {dragged} {offset}");
        let (dragged, tapped, offset) = swipe((100.0, 120.0));
        assert!(
            !dragged && tapped && offset == 0.0,
            "a tap is a click: {dragged} {tapped} {offset}"
        );
    }

    #[test]
    fn focus_is_kept_above_what_covers_the_screen() {
        let focused = Cell::new(false);
        let mut tree = Tree::default();
        let mut state = ScrollState::<f32>::new();
        let mut step = |state: &mut ScrollState<f32>, covered: f32| {
            for _ in 0..8 {
                tree.build(
                    &mut TestContext,
                    FrameInfo::new(Size::uniform(200.0)).obscured_bottom(covered),
                    Duration::ZERO,
                    Input::None,
                    |ui: Ui<'_, TestContext>| {
                        Scroll::new(state)
                            .begin(ui)
                            .content(|ui| {
                                let mut rows = ui.layout(crate::layout::flex::column());
                                for index in 0..4u8 {
                                    let mut row = rows.child().key(Scope::ROOT, index).ui();
                                    row.interact(interact::focus());
                                    if index == 1 && focused.get() {
                                        row.focus();
                                    }
                                    row.measure(|_, bounds| bounds.constrain(Size::new(200.0, 50.0)));
                                }
                                // room below, so the offset is not limited by the end of the content
                                rows.child()
                                    .ui()
                                    .measure(|_, bounds| bounds.constrain(Size::new(200.0, 800.0)));
                            })
                            .scrollbar(|_| {}, |_, _| {})
                    },
                );
                tree.layout(&mut TestContext);
            }
        };
        // the second row is visible without anything over the screen
        step(&mut state, 0.0);
        focused.set(true);
        step(&mut state, 0.0);
        assert_eq!(state.offset, 0.0);
        // a keyboard rising over its lower half brings it up above the covered part, with a margin
        step(&mut state, 100.0);
        assert!(state.offset > 0.0, "scrolled: {}", state.offset);
        let bottom = 100.0 - state.offset + 16.0;
        assert!(bottom <= 200.0 - 100.0 + 0.5, "the row clears the keyboard: {bottom}");
        // the keyboard leaving takes the extra room away again
        step(&mut state, 0.0);
        assert!(state.maximum_offset() >= 800.0);
        assert_eq!(state.end_inset, 0.0);
    }

    /// a column of focusable rows in a scroll area, the sixth one focused, as the visible area changes
    struct Rows {
        tree: Tree<TestContext>,
        state: ScrollState<f32>,
        focused: bool,
        text: bool,
        millis: u64,
    }

    impl Rows {
        fn new(text: bool) -> Self {
            Self {
                tree: Tree::default(),
                state: ScrollState::new(),
                focused: false,
                text,
                millis: 0,
            }
        }

        fn build(&mut self, height: f32, covered: f32, input: Input<f32>) {
            self.millis += 16;
            let (focused, text) = (self.focused, self.text);
            let state = &mut self.state;
            self.tree.build(
                &mut TestContext,
                FrameInfo::new(Size::new(200.0, height)).obscured_bottom(covered),
                Duration::from_millis(self.millis),
                input,
                |ui: Ui<'_, TestContext>| {
                    Scroll::new(state)
                        .begin(ui)
                        .content(|ui| {
                            let mut rows = ui.layout(crate::layout::flex::column());
                            for index in 0..6u8 {
                                let mut row = rows.child().key(Scope::ROOT, index).ui();
                                row.interact(interact::focus());
                                if index == 5 && focused {
                                    row.focus();
                                    if text {
                                        let id = row.id();
                                        row.request_text_input(blit::input::TextInputRequest {
                                            id,
                                            caret: blit::Rect::default(),
                                            mode: blit::input::InputMode::Text,
                                            password: false,
                                            value: alloc::string::String::new(),
                                            selection: (0, 0),
                                        });
                                    }
                                }
                                row.measure(|_, bounds| bounds.constrain(Size::new(200.0, 50.0)));
                            }
                            rows.child()
                                .ui()
                                .measure(|_, bounds| bounds.constrain(Size::new(200.0, 800.0)));
                        })
                        .scrollbar(|_| {}, |_, _| {})
                },
            );
            self.tree.layout(&mut TestContext);
        }

        fn settle(&mut self, height: f32, covered: f32) {
            for _ in 0..8 {
                self.build(height, covered, Input::None);
            }
        }

        /// focused and settled at the given size
        fn focus(text: bool, height: f32) -> Self {
            let mut rows = Self::new(text);
            rows.settle(height, 0.0);
            rows.focused = true;
            rows.settle(height, 0.0);
            rows
        }
    }

    #[test]
    fn a_window_resize_does_not_pull_the_page_back_to_the_focus() {
        for text in [true, false] {
            let mut rows = Rows::focus(text, 200.0);
            // scroll away from the focused row, as a user does, then resize
            rows.state.scroll_to(0.0);
            rows.settle(200.0, 0.0);
            rows.settle(260.0, 0.0);
            assert_eq!(rows.state.offset, 0.0, "a taller window, text {text}");
        }
        // shrinking with nothing to type in is no keyboard
        let mut rows = Rows::focus(false, 200.0);
        rows.state.scroll_to(0.0);
        rows.settle(200.0, 0.0);
        rows.settle(120.0, 0.0);
        assert_eq!(rows.state.offset, 0.0, "a shorter window, no text input");
    }

    #[test]
    fn a_slider_focused_by_a_tap_stays_put_when_the_keyboard_state_changes_size() {
        let mut rows = Rows::focus(false, 200.0);
        let offset = rows.state.offset;
        assert!(offset > 0.0, "the focused row was revealed: {offset}");
        rows.settle(150.0, 0.0);
        assert_eq!(rows.state.offset, offset, "resized");
    }

    #[test]
    fn a_text_field_is_revealed_when_the_keyboard_shows_and_the_page_clamps_when_it_leaves() {
        let mut rows = Rows::focus(true, 200.0);
        rows.state.scroll_to(0.0);
        rows.settle(200.0, 0.0);
        assert_eq!(rows.state.offset, 0.0);
        rows.settle(200.0, 100.0);
        assert!(
            rows.state.offset > 0.0,
            "revealed above the keyboard: {}",
            rows.state.offset
        );
        let end = rows.state.maximum_offset();
        rows.state.scroll_to(end);
        rows.settle(200.0, 100.0);
        assert!(
            rows.state.offset > 100.0,
            "scrolled into the extra room: {}",
            rows.state.offset
        );
        // the keyboard leaving takes the extra room away, and the offset with it
        rows.focused = false;
        rows.settle(200.0, 0.0);
        assert_eq!(rows.state.end_inset, 0.0);
        assert_eq!(
            rows.state.offset,
            rows.state.maximum_offset(),
            "clamped back to the end"
        );
    }

    #[test]
    fn a_text_field_is_revealed_when_the_window_shrinks_over_it() {
        let mut rows = Rows::focus(true, 400.0);
        rows.state.scroll_to(0.0);
        rows.settle(400.0, 0.0);
        rows.settle(150.0, 0.0);
        assert!(rows.state.offset > 0.0, "revealed: {}", rows.state.offset);
    }

    #[test]
    fn a_user_pan_cancels_the_reveal() {
        use blit::input::TouchPhase::{Down, Move, Up};

        use crate::test::pointer;

        let mut rows = Rows::focus(true, 200.0);
        rows.state.scroll_to(0.0);
        rows.settle(200.0, 0.0);
        // the keyboard rises and the finger pans the page back before the reveal is done
        rows.build(200.0, 100.0, Input::None);
        let revealed = rows.state.offset;
        rows.build(200.0, 100.0, pointer(Some(1), Down, 100.0, 40.0));
        for y in [60.0, 90.0, 120.0] {
            rows.build(200.0, 100.0, pointer(Some(1), Move, 100.0, y));
        }
        let panned = rows.state.offset;
        assert!(
            panned < revealed,
            "the finger took the page down: {panned} < {revealed}"
        );
        rows.build(200.0, 100.0, pointer(Some(1), Up, 100.0, 120.0));
        rows.settle(200.0, 100.0);
        assert!(
            rows.state.offset <= panned,
            "no reveal fought the pan: {}",
            rows.state.offset
        );
    }
}
