use blit::{Action, Animation, Axis, Container, Id, Number, Rect, Role, Scalar, Scope, ScrollAnchor, Ui};

use super::{CONTENT, Goal, Request, ScrollItem, ScrollLayout, ScrollState, Scrollbar, THUMB, TRACK, animate, update};
use crate::Context;

blit::builder! {
    /// use for arbitrary content such as forms and small collections
    /// builds all content every frame
    pub struct Scroll<'a, T: Scalar> {
        new(state: &'a mut ScrollState<T>),
        axis: Axis = Axis::Vertical,
        #[into]
        animation: Animation = Animation::default(),
        scroll_speed: f32 = 1.0,
        inertia_friction: f32 = 2.5,
        minimum_thumb_extent: T = T::from_f32(1.0),
        /// scrollbars cover the content instead of taking space beside it
        floating: bool = false,
        /// keeps what shows where it is on screen when something before it changes size, as a lazy subtree does
        /// when it is built, an image loads or content arrives above. like CSS `overflow-anchor`, and on by
        /// default. a programmatic scroll (`scroll_to`, a reveal) in progress takes precedence
        anchoring: bool = true,
        /// an area at the end of its content stays there as the content grows, as a chat does. off by default,
        /// content that arrives while the reader is elsewhere never moves the view either way
        stick_to_end: bool = false,
    }
}

impl<'state, T: Scalar> Scroll<'state, T> {
    pub fn begin<'ui, C>(self, mut ui: Ui<'ui, C>) -> ScrollContent<'state, 'ui, C>
    where
        C: Context<Scalar = T>,
    {
        let Self {
            state,
            axis,
            animation,
            scroll_speed,
            inertia_friction,
            minimum_thumb_extent,
            floating,
            anchoring,
            stick_to_end,
        } = self;
        let parts = ui.scope();
        let covered = covered_end(&ui, axis);
        state.end_inset = covered;
        if anchoring || stick_to_end {
            // what the layout of the previous build moved the offset by to hold the view, taken before the input
            state.offset += ui.anchor_shift();
        }
        let (thumb_active, viewport_known, busy) = update(state, &mut ui, parts, axis, scroll_speed, inertia_friction);
        if let Some(Action::SetNumber(offset)) = ui.action() {
            state.scroll_to(T::from_f32(*offset as f32).max(T::ZERO));
        }
        // a focus change reveals the focused node wherever it is, and so does the visible area shrinking under
        // it, such as a soft keyboard opening. the layout takes a few builds to follow such a change, so the
        // reveal repeats until it has. a user moving the content cancels it
        if busy {
            state.reveal_frames = 0;
        } else if ui.visible_area_shrunk() && ui.focus_within().is_some() {
            state.reveal_frames = REVEAL_FRAMES;
        }
        if (ui.focus_moved() || state.reveal_frames > 0)
            && let Some(focused) = ui.focus_within()
        {
            let margin = if covered > T::ZERO || state.reveal_frames > 0 {
                T::from_f32(REVEAL_MARGIN)
            } else {
                T::ZERO
            };
            let content_id = ui.resolve(parts, CONTENT);
            if let Some(content) = ui.node(content_id).area()
                && let Some(node) = ui.node(focused).area()
            {
                let extent = (state.viewport_extent - covered).max(T::ZERO);
                state.scroll_to(reveal_offset(state, axis, content, node, extent, margin));
            }
            if state.reveal_frames > 0 {
                state.reveal_frames -= 1;
                ui.request_frame();
            }
        } else {
            state.reveal_frames = 0;
        }
        let reveal = match state.request.target {
            Goal::Node(target) => Some(target),
            _ => {
                animate(state, &mut ui, animation, viewport_known);
                None
            }
        };
        let maximum = state.maximum_offset();
        ui.semantics(super::semantics(
            Role::ScrollArea,
            axis,
            state.offset > T::ZERO,
            state.offset < maximum,
            Some(Number::new(
                f64::from(state.offset.to_f32()),
                0.0,
                f64::from(maximum.to_f32()),
            )),
        ));
        let offset = state.offset;
        // a scroll the app asked for decides where the offset goes, anchoring would only fight it
        if (anchoring || stick_to_end) && matches!(state.request.target, Goal::None) {
            let content = ui.resolve(parts, CONTENT);
            ui.anchor_scroll(
                content,
                ScrollAnchor::new(axis, offset)
                    .end_inset(covered)
                    .hold(anchoring)
                    .stick(stick_to_end),
            );
        }
        ui.clip();
        let viewport = ui.layout(ScrollLayout {
            axis,
            offset,
            viewport_extent: state.viewport_extent,
            end_inset: covered,
            scrollbar: Scrollbar {
                minimum: minimum_thumb_extent,
                floating,
            },
        });
        ScrollContent {
            state,
            viewport,
            parts,
            axis,
            animation,
            viewport_known,
            thumb_active,
            offset,
            reveal,
        }
    }
}

#[must_use]
pub struct ScrollContent<'state, 'ui, C: Context> {
    state: &'state mut ScrollState<C::Scalar>,
    viewport: Container<'ui, C, ScrollLayout<C::Scalar>>,
    parts: Scope,
    axis: Axis,
    animation: Animation,
    viewport_known: bool,
    thumb_active: bool,
    offset: C::Scalar,
    reveal: Option<Id>,
}

impl<'ui, C: Context> ScrollContent<'_, 'ui, C> {
    pub fn content(mut self, content: impl FnOnce(Ui<'_, C>)) -> ScrollBar<'ui, C> {
        let mut revealed = None;
        {
            let mut ui = self
                .viewport
                .child()
                .key(self.parts, CONTENT)
                .item(ScrollItem::Content)
                .ui();
            if let Some(target) = self.reveal {
                revealed = ui.area().zip(ui.node(target).area());
            }
            content(ui);
        }
        match (self.reveal, revealed) {
            // a node inside a lazy subtree that is not built has no place yet, it builds and the reveal waits
            (Some(target), None) if self.viewport.wake(target) => {}
            (Some(_), Some((content, node))) => {
                self.state.request.target = Goal::Offset(reveal_offset(
                    self.state,
                    self.axis,
                    content,
                    node,
                    self.state.viewport_extent,
                    C::Scalar::ZERO,
                ));
                animate(self.state, &mut self.viewport, self.animation, self.viewport_known);
                if self.state.offset != self.offset {
                    self.viewport.request_frame();
                }
            }
            (Some(_), None) if core::mem::replace(&mut self.state.request.missed, true) => {
                self.state.request = Request::default()
            }
            (Some(_), None) => self.viewport.request_frame(),
            (None, _) => {}
        }
        ScrollBar {
            viewport: self.viewport,
            parts: self.parts,
            thumb_active: self.thumb_active,
        }
    }
}

#[must_use]
pub struct ScrollBar<'a, C: Context> {
    viewport: Container<'a, C, ScrollLayout<C::Scalar>>,
    parts: Scope,
    thumb_active: bool,
}

impl<C: Context> ScrollBar<'_, C> {
    pub fn scrollbar(mut self, track: impl FnOnce(Ui<'_, C>), thumb: impl FnOnce(Ui<'_, C>, bool)) {
        track(
            self.viewport
                .child()
                .key(self.parts, TRACK)
                .item(ScrollItem::Track)
                .ui(),
        );
        let thumb_active = self.thumb_active;
        let ui = self
            .viewport
            .child()
            .key(self.parts, THUMB)
            .item(ScrollItem::Thumb)
            .ui();
        thumb(ui, thumb_active);
    }
}

/// how much room to leave around a node revealed because the visible area changed
const REVEAL_MARGIN: f32 = 16.0;

/// builds a reveal repeats for after the visible area changed
const REVEAL_FRAMES: u8 = 4;

/// how far the end of the viewport lies below the visible area, along the scroll axis
fn covered_end<T: Scalar, C: Context<Scalar = T>>(ui: &Ui<'_, C>, axis: Axis) -> T {
    let (Axis::Vertical, Some(area)) = (axis, ui.area()) else {
        return T::ZERO;
    };
    let visible = ui.visible_area();
    let covered = (area.y + area.height) - (visible.y + visible.height);
    covered.clamp(T::ZERO, area.height)
}

/// the offset that moves the least to bring `node` and its `margin` into a viewport of `extent`, from
/// previous layout areas
fn reveal_offset<T: Scalar>(
    state: &ScrollState<T>,
    axis: Axis,
    content: Rect<T>,
    node: Rect<T>,
    extent: T,
    margin: T,
) -> T {
    let start = match axis {
        Axis::Horizontal => node.x - content.x,
        Axis::Vertical => node.y - content.y,
    } - margin;
    let end = start.endpoint(axis.extent(node.size()) + margin + margin);
    state.offset.clamp((end - extent).min(start), start)
}
