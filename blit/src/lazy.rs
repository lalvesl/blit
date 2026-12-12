//! subtrees built only while they can be seen, and scroll anchoring
//!
//! a build costs what the tree holds, not what shows. [`Lazy`] leaves a subtree out of a build while it is
//! away from the screen: its closure does not run, and the node stands in for it with the size it had. what the
//! subtree held, the ids of its nodes with the state kept under them, is carried through those builds, so building
//! it again is the same as if it had been built all along
//!
//! [`Ui::anchor_scroll`] keeps what a scroll area shows in place when the size of what lies before it changes, as
//! it does when a lazy subtree is built for the first time and turns out taller than its stand-in

use crate::*;

builder! {
    /// builds a subtree only while it is, or is about to be, visible
    ///
    /// a lazy node whose subtree was built before, was measured and lay outside the visible part of its clip (and
    /// the margin [`Self::preload`] adds around it) in the previous frame does not run its closure. it keeps the
    /// size and place the subtree had, and the layout treats it as a closed box. when a scroll brings it back it
    /// builds again in that frame, like the first time
    ///
    /// the ids of the nodes below are kept while it is skipped, so everything stored under them survives: animations
    /// that are at rest, timers, the state of interactions. an animation still running, and a [`Motion`] in flight,
    /// are dropped, as one that no frame advances would hold the host awake: they start again when the subtree comes
    /// back. a timer that falls due builds the subtree
    ///
    /// the subtree is always built while it holds the focus, a pointer contact that started in it, an out of flow node
    /// of it is alive (an open popover or menu, see [`Ui::place`]), or a request from assistive technology comes, while
    /// the window is resized and until a first build has measured it. the application can also name a
    /// [`Self::version`], and a new one rebuilds it wherever it is
    ///
    /// a skipped subtree is one Tab stop, in its place in the order: Tab (Shift+Tab) on it builds the subtree and
    /// focus goes to its first (last) stop, or on to the next one if it has none, so a skipped section never
    /// breaks the order. a reader that asks the stand-in node to focus does the same
    ///
    /// what a skipped subtree leaves out cannot be found: [`Ui::node`] of an id inside has no area, and a popover
    /// anchored to a node inside falls back to its parent. an id kept for [`Ui::wake`] brings it back
    ///
    /// ```
    /// # use blit::{Context, Lazy, Ui};
    /// fn section<C: Context>(ui: Ui<'_, C>, revision: u64) {
    ///     Lazy::new().version(revision).label("Settings").build(ui, |mut ui| {
    ///         ui.insert(());
    ///     });
    /// }
    /// ```
    pub struct Lazy<'a> {
        new(),
        /// the application's version of what the subtree shows, a change rebuilds it even out of sight
        #[into]
        version: Option<u64> = None,
        /// how far outside the visible part of its clip a subtree is still built, as a fraction of that part
        preload: f32 = 0.5,
        /// the name assistive technology reads for the node that stands in for a skipped subtree
        #[into]
        label: Option<&'a str> = None,
        /// builds every time, as if there were no lazy node
        eager: bool = false,
    }
}

impl<'a> Lazy<'a> {
    /// builds `content` into `ui` unless the subtree can stay out of this build, and returns whether it did
    ///
    /// `ui` must be the node of the subtree: it keeps its place, its layout item and its identity through the
    /// builds that skip it. `content` lays it out as it would a node without a lazy
    pub fn build<C: Context>(self, ui: Ui<'_, C>, content: impl FnOnce(Ui<'_, C>)) -> bool {
        if let Some(size) = ui.tree.lazy_skips(&self, ui.id, ui.node, ui.cursor.old) {
            ui.tree.lazy_freeze(ui.node, ui.cursor.old);
            let mut stand_in = ui.layout(Frozen { size });
            if let Some(label) = self.label {
                stand_in.semantics(
                    Semantics::new(Role::Group)
                        .label(label)
                        .actions(Actions::SCROLL_INTO_VIEW | Actions::EXPAND | Actions::FOCUS),
                );
            }
            // what Tab would reach inside is out of reach, so the node stands for it: Tab builds the subtree and
            // focus goes on to the first (last) stop in it
            let (node, id) = (stand_in.node, stand_in.id);
            stand_in.tree.navigation.lazy_stop(node, id);
            return false;
        }
        content(ui);
        true
    }
}

/// the box a skipped subtree leaves: its measured size, wide as much as its parent gives it
struct Frozen<T> {
    size: Size<T>,
}

impl<C: Context> Layout<C> for Frozen<C::Scalar> {
    type Item = ();

    fn fit(&self, _: &mut LayoutCx<'_, C>, axis: Axis) -> Fit<C::Scalar> {
        // exact, as the built subtree was: one that overflowed its parent keeps overflowing, and does not
        // flip between the two widths from one build to the next
        Fit::exact(axis.extent(self.size))
    }

    fn distribute(&self, cx: &mut LayoutCx<'_, C>, axis: Axis, extent: C::Scalar) {
        // a width other than the measured one means the height is stale, the next build builds the subtree
        if axis == Axis::Horizontal && extent != self.size.width {
            cx.request_frame();
        }
    }
}

/// what the tree remembers of a lazy node
pub(crate) struct LazyState<T> {
    pub id: Id,
    /// the size of the subtree when it was last built
    size: Size<T>,
    measured: bool,
    /// whether the previous build ran the closure, so its layout holds the real size
    built: bool,
    version: Option<u64>,
    /// builds left that run the closure whatever the position says
    hold: u8,
    /// whether the subtree held an out of flow node (an open popover or menu) when it was last built
    placed: bool,
    pub seen: bool,
}

/// builds that follow a wake, enough for a request that reads the area of a node two frames after
const HOLD: u8 = 3;

/// focus entering lazy subtrees, one built at a time
pub(crate) struct Chain {
    /// the subtree focus enters next
    pub id: Id,
    pub backward: bool,
    /// every subtree of the chain so far, so one that comes round again ends it
    pub visited: alloc::vec::Vec<Id>,
    /// builds that passed with the subtree still a stand-in
    pub waits: u8,
    /// where focus was when the chain began, a chain does not outlive focus moving on its own
    pub origin: Option<Id>,
}

impl Chain {
    pub fn new(id: Id, backward: bool, origin: Option<Id>) -> Self {
        Self {
            id,
            backward,
            visited: alloc::vec![id],
            waits: 0,
            origin,
        }
    }
}

/// builds the lazy node `id` in this and the next builds
pub(crate) fn hold<T>(lazies: &mut [LazyState<T>], id: Id) {
    if let Ok(index) = lazies.binary_search_by_key(&id, |state| state.id) {
        lazies[index].hold = HOLD;
    }
}

/// whether `node` lies after the first node of a range, the first being the lazy node itself
pub(crate) fn inside(ranges: &[(u32, u32)], node: u32) -> bool {
    let at = ranges.partition_point(|&(start, _)| start < node);
    at > 0 && node <= ranges[at - 1].1
}

/// whether `node` is a lazy node that stood in for its subtree, or lies in it
pub(crate) fn within(ranges: &[(u32, u32)], node: u32) -> bool {
    let at = ranges.partition_point(|&(start, _)| start <= node);
    at > 0 && node <= ranges[at - 1].1
}

impl<C: Context> Tree<C> {
    /// decides whether the lazy node `id`, at `old` in the previous build, stays out of this build
    ///
    /// the size it stands in with when it does
    fn lazy_skips(&mut self, lazy: &Lazy<'_>, id: Id, node: NodeId, old: u32) -> Option<Size<C::Scalar>> {
        let index = match self.lazies.binary_search_by_key(&id, |state| state.id) {
            Ok(index) => index,
            Err(index) => {
                self.lazies.insert(
                    index,
                    LazyState {
                        id,
                        size: Size::ZERO,
                        measured: false,
                        built: false,
                        version: lazy.version,
                        hold: 0,
                        placed: false,
                        seen: true,
                    },
                );
                index
            }
        };
        // a node the previous build only stood in for (this lazy node sat in a skipped subtree) has no place yet
        let known = old != Slots::NONE && node.index() != 0 && !inside(&self.old_ghosts, old);
        let old = old as usize;
        let resized = self.resized;
        if known && self.lazies[index].built {
            // the previous build ran the closure, so the layout it made holds the real size
            let area = self.old_placements[old];
            let end = self.old_nodes[old].subtree_end as usize;
            let placed = self.old_nodes[old + 1..=end]
                .iter()
                .any(|node| node.place.index().is_some());
            let state = &mut self.lazies[index];
            state.size = area.size();
            state.measured = true;
            state.placed = placed;
        }
        let measured_width = self.lazies[index].size.width;
        let stale_width = known && self.old_placements[old].width != measured_width;
        if known && matches!(&self.input, Input::Action { node, action: Action::Focus } if *node == id) {
            self.lazy_enter = Some(Chain::new(id, false, self.interaction.focused));
        }
        let engaged = if known {
            self.lazy_engaged(old)
        } else {
            Engaged {
                hold: false,
                build: false,
            }
        };
        let near = known && self.near_view(old, lazy.preload);
        let state = &mut self.lazies[index];
        state.seen = true;
        let changed = state.version != lazy.version;
        state.version = lazy.version;
        if engaged.hold {
            state.hold = HOLD;
        }
        let held = state.hold > 0 || state.placed;
        state.hold = state.hold.saturating_sub(1);
        let build = lazy.eager
            || !known
            || !state.measured
            || changed
            || held
            || resized
            || stale_width
            || engaged.build
            || near;
        state.built = build;
        (!build).then_some(state.size)
    }

    /// builds the lazy node `id` for the next frames and has focus enter it, from its end when `backward`
    pub(crate) fn wake_lazy(&mut self, id: Id, backward: bool) {
        hold(&mut self.lazies, id);
        self.lazy_enter = Some(Chain::new(id, backward, self.interaction.focused));
        self.frame_requested = true;
    }

    /// whether something in the subtree at `old` needs it built: focus, a gesture, a request, a timer that is due
    fn lazy_engaged(&self, old: usize) -> Engaged {
        let end = self.old_nodes[old].subtree_end as usize;
        let within = |id: Id| self.slots.old(id).is_some_and(|node| old <= node && node <= end);
        let woken = matches!(&self.input, Input::Action { node, .. } if within(*node));
        Engaged {
            hold: woken,
            build: woken
                || self.interaction.focused.is_some_and(within)
                || self.interaction.engaged().any(within)
                || self
                    .timers
                    .iter()
                    .any(|timer| within(timer.call.owner) && timer.deadline().is_some_and(|due| due <= self.time)),
        }
    }

    /// whether the node at `old` was within `preload` of the visible part of its clip in the previous layout
    fn near_view(&self, old: usize, preload: f32) -> bool {
        let area = self.old_placements[old];
        let clip = self
            .resolved_clips
            .get(old)
            .and_then(|clip| clip.index())
            .map_or(self.screen, |clip| self.interaction.clips[clip].bounds);
        let height = (self.screen.height - self.obscured_bottom).max(C::Scalar::ZERO);
        let window = Rect::new(self.screen.x, self.screen.y, self.screen.width, height);
        let Some(view) = clip.intersection(window) else {
            return false;
        };
        let across = view.width.to_f32() * preload.max(0.0);
        let along = view.height.to_f32() * preload.max(0.0);
        let grown = Rect::new(
            view.x.offset(-across),
            view.y.offset(-along),
            view.width.offset(across * 2.0),
            view.height.offset(along * 2.0),
        );
        area.intersection(grown).is_some()
    }

    /// puts the previous build's nodes below the lazy node `node` into this build, as placeholders
    ///
    /// they carry the ids and marks, so the next build that runs the closure finds each node it built before and
    /// keeps its identity, and the state under it. the layout, paint and interactions never see them
    fn lazy_freeze(&mut self, node: NodeId, old: u32) {
        let old = old as usize;
        let end = self.old_nodes[old].subtree_end as usize;
        self.nodes.reserve(end - old);
        self.marks.reserve(end - old);
        let first = node.index();
        for index in old + 1..=end {
            let at = NodeId::new(self.nodes.len());
            let stored = &self.old_nodes[index];
            let parent = NodeId::new(stored.parent.index() - old + first);
            let (id, subtree_end) = (stored.id, stored.subtree_end as usize - old + first);
            self.slots.set(id, at);
            self.marks.push(self.old_marks[index]);
            self.nodes.push(StoredNode {
                id,
                parent,
                subtree_end: subtree_end as u32,
                first_measure: StoredMeasureId::NONE,
                last_paint: StoredPaintId::NONE,
                layout: BumpId::NONE,
                layout_kind: 0,
                aux: AuxId::NONE,
                place: PlaceId::NONE,
                // a scope of its own, so no solve of a flow node reaches it
                place_scope: at,
                item: BumpId::NONE,
                target: parent,
                interactive: false,
            });
        }
        self.ghosts.push((first as u32, (self.nodes.len() - 1) as u32));
    }

    /// carries what skipped subtrees hold through this build, called when the build is over
    pub(crate) fn keep_ghosts(&mut self) {
        if !self.ghosts.is_empty() {
            // an animation that is still moving would keep the host awake with nothing to advance it
            for index in 0..self.animations.len() {
                let animation = &self.animations[index];
                if !animation.seen && !animation.is_active() && self.held(animation.call.owner) {
                    self.animations[index].seen = true;
                }
            }
            for index in 0..self.timers.len() {
                if self.held(self.timers[index].call.owner) {
                    self.timers[index].seen = true;
                }
            }
            for index in 0..self.scopes.len() {
                let scope = self.scopes[index];
                if self.held(scope.call.owner) {
                    self.slots.keep(scope.id);
                }
            }
        }
        let (slots, ghosts) = (&self.slots, &self.ghosts);
        self.lazies.retain(|lazy| {
            lazy.seen
                || slots
                    .node(lazy.id)
                    .is_some_and(|node| within(ghosts, node.index() as u32))
        });
    }

    /// whether the node `owner` names is a lazy node that stood in for its subtree in this build, or lies in one
    fn held(&self, owner: Id) -> bool {
        self.slots
            .node(owner)
            .is_some_and(|node| within(&self.ghosts, node.index() as u32))
    }

    /// notes that a lazy node left out a subtree that shows in the layout just made, and asks for a build
    pub(crate) fn check_lazies(&mut self) {
        self.lazy_stale = false;
        for index in 0..self.ghosts.len() {
            let node = self.ghosts[index].0 as usize;
            if self.visible_part(self.placements[node], node).is_some() {
                self.lazy_stale = true;
                self.frame_requested = true;
            }
        }
    }

    /// whether a lazy node left out a subtree that shows in the latest layout, as a scroll that moved further than
    /// the preload does
    ///
    /// valid after [`Self::layout`]. a build is already requested for it, a host that holds its pixels back until it
    /// has built again shows no blank box. it is only a frame late otherwise
    pub fn lazy_stale(&self) -> bool {
        self.lazy_stale
    }

    /// how many nodes of the latest build stand in for a skipped subtree
    pub fn skipped_nodes(&self) -> usize {
        self.ghosts.iter().map(|&(start, end)| (end - start) as usize).sum()
    }

    /// the pending scroll anchors of this build, resolved against the layout just made
    pub(crate) fn apply_anchors(&mut self) {
        self.anchor_shifts.clear();
        for index in 0..self.anchors.len() {
            let request = self.anchors[index];
            let (Some(viewport), Some(content)) = (self.slots.node(request.viewport), self.slots.node(request.content))
            else {
                continue;
            };
            let axis = request.axis;
            let origin = |area: Rect<C::Scalar>| match axis {
                Axis::Horizontal => area.x,
                Axis::Vertical => area.y,
            };
            let (viewport_area, content_area) = (self.placements[viewport.index()], self.placements[content.index()]);
            let maximum = (axis.extent(content_area.size()) + request.end_inset - axis.extent(viewport_area.size()))
                .max(C::Scalar::ZERO);
            // the offset the layout applied, clamped as it clamped it
            let used = origin(viewport_area) - origin(content_area);
            let mut target = request.offset;
            if let Some(anchor) = request.anchor.and_then(|anchor| self.slots.node(anchor))
                && !inside(&self.ghosts, anchor.index() as u32)
            {
                let moved = (origin(self.placements[anchor.index()]) - origin(content_area)) - request.before;
                target += moved;
            }
            if request.stick {
                target = maximum;
            }
            let target = target.clamp(C::Scalar::ZERO, maximum);
            let shift = target - used;
            if shift != C::Scalar::ZERO {
                let end = self.nodes[content.index()].subtree_end as usize;
                for area in &mut self.placements[content.index()..=end] {
                    match axis {
                        Axis::Horizontal => area.x = area.x - shift,
                        Axis::Vertical => area.y = area.y - shift,
                    }
                }
            }
            if target != request.offset {
                self.frame_requested = true;
            }
            self.anchor_shifts.push((request.viewport, target - request.offset));
        }
    }

    /// the first node of `content` that shows in `viewport` in the previous layout, and where it was in the content
    ///
    /// the node is a child of the content, or of the child that starts above the viewport, and so on down
    fn pick_anchor(&self, viewport: Id, content: Id, axis: Axis) -> Option<(Id, C::Scalar)> {
        let (viewport, content) = (self.slots.old(viewport)?, self.slots.old(content)?);
        let origin = |area: Rect<C::Scalar>| match axis {
            Axis::Horizontal => area.x,
            Axis::Vertical => area.y,
        };
        let top = origin(self.old_placements[viewport]);
        let mut node = content;
        loop {
            let end = self.old_nodes[node].subtree_end as usize;
            let mut found = None;
            let mut child = node + 1;
            while child <= end {
                let stored = &self.old_nodes[child];
                if stored.place.index().is_none() {
                    let area = self.old_placements[child];
                    if origin(area).endpoint(axis.extent(area.size())) > top {
                        found = Some(child);
                        break;
                    }
                }
                child = stored.subtree_end as usize + 1;
            }
            let Some(child) = found else { break };
            node = child;
            let stored = &self.old_nodes[child];
            let straddles = origin(self.old_placements[child]) < top;
            // a skipped subtree has nothing to descend into
            if !straddles
                || stored.subtree_end as usize == child
                || self
                    .old_ghosts
                    .binary_search_by_key(&(child as u32), |&(start, _)| start)
                    .is_ok()
            {
                break;
            }
        }
        (node != content).then(|| {
            (
                self.old_nodes[node].id,
                origin(self.old_placements[node]) - origin(self.old_placements[content]),
            )
        })
    }
}

#[derive(Clone, Copy)]
struct Engaged {
    /// whether the wake also holds the subtree built for the next frames
    hold: bool,
    build: bool,
}

/// how a scroll area keeps what it shows in place, see [`Ui::anchor_scroll`]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollAnchor<T> {
    /// the axis the area scrolls along
    pub axis: Axis,
    /// the offset the area lays its content out at
    pub offset: T,
    /// how far the content may scroll past its end, such as under a soft keyboard
    pub end_inset: T,
    /// follows the end of the content while it was at the end in the previous layout and grows
    pub stick: bool,
    /// holds the first node that shows in place, the default. without it only [`Self::stick`] acts
    pub hold: bool,
}

impl<T: Scalar> ScrollAnchor<T> {
    pub fn new(axis: Axis, offset: T) -> Self {
        Self {
            axis,
            offset,
            end_inset: T::ZERO,
            stick: false,
            hold: true,
        }
    }

    /// sets [`Self::hold`]
    pub fn hold(mut self, hold: bool) -> Self {
        self.hold = hold;
        self
    }

    /// sets [`Self::end_inset`]
    pub fn end_inset(mut self, end_inset: T) -> Self {
        self.end_inset = end_inset;
        self
    }

    /// sets [`Self::stick`]
    pub fn stick(mut self, stick: bool) -> Self {
        self.stick = stick;
        self
    }
}

#[derive(Clone, Copy)]
pub(crate) struct AnchorRequest<T> {
    viewport: Id,
    content: Id,
    anchor: Option<Id>,
    axis: Axis,
    /// where the anchor lay in the content in the previous layout
    before: T,
    offset: T,
    end_inset: T,
    stick: bool,
}

impl<C: Context> Ui<'_, C> {
    /// keeps what this scroll viewport shows in place through the layout of this build
    ///
    /// the viewport lays `content` out shifted by `anchor.offset`. when the size of something before the first node
    /// that shows changes, in this build or by the layout, the layout moves the content back by the difference
    /// in the same frame, so the node stays where it was on screen. the offset the area takes in the next build is
    /// [`Self::anchor_shift`] further. the offset stays within the content, so an anchor never scrolls past either
    /// end, and a request that moves the offset itself, or the user, is not fought: the node is picked from the
    /// previous layout, after the input of this build
    ///
    /// with [`ScrollAnchor::stick`] an area that was at its end stays at its end as the content grows
    ///
    /// call it on the viewport node after the offset is final, before building the content. the first build has
    /// nothing to hold on to and does nothing
    pub fn anchor_scroll(&mut self, content: Id, anchor: ScrollAnchor<C::Scalar>) {
        let tree = &mut *self.tree;
        let (viewport, axis) = (self.id, anchor.axis);
        let picked = if anchor.hold {
            tree.pick_anchor(viewport, content, axis)
        } else {
            None
        };
        let mut at_end = false;
        if anchor.stick
            && let (Some(old_viewport), Some(old_content)) = (tree.slots.old(viewport), tree.slots.old(content))
        {
            let maximum = (axis.extent(tree.old_placements[old_content].size()) + anchor.end_inset
                - axis.extent(tree.old_placements[old_viewport].size()))
            .max(C::Scalar::ZERO);
            at_end = anchor.offset.to_f32() >= maximum.to_f32() - 0.5;
        }
        tree.anchors.push(AnchorRequest {
            viewport,
            content,
            anchor: picked.map(|(id, _)| id),
            axis,
            before: picked.map_or(C::Scalar::ZERO, |(_, before)| before),
            offset: anchor.offset,
            end_inset: anchor.end_inset,
            stick: at_end,
        });
    }

    /// how far the layout of the previous build moved the offset of this viewport, see [`Self::anchor_scroll`]
    ///
    /// add it to the offset before anything else of this build moves it
    pub fn anchor_shift(&self) -> C::Scalar {
        self.tree
            .anchor_shifts
            .iter()
            .find(|(id, _)| *id == self.id)
            .map_or(C::Scalar::ZERO, |&(_, shift)| shift)
    }

    /// builds the lazy subtree that holds `id` in this and the next builds, if `id` is inside one that is skipped
    ///
    /// for a request that needs the node, such as a reveal: its area is unknown until the subtree has been built
    /// and laid out. returns whether `id` was inside a skipped subtree, in which case a frame is requested and the
    /// node has an area again two builds later
    pub fn wake(&mut self, id: Id) -> bool {
        let tree = &mut *self.tree;
        let Some(old) = tree.slots.old(id) else {
            return false;
        };
        let old = old as u32;
        let at = tree.old_ghosts.partition_point(|&(start, _)| start < old);
        let Some(&(start, _)) = at.checked_sub(1).and_then(|at| tree.old_ghosts.get(at)) else {
            return false;
        };
        if !inside(&tree.old_ghosts, old) {
            return false;
        }
        let lazy = tree.old_nodes[start as usize].id;
        if let Ok(index) = tree.lazies.binary_search_by_key(&lazy, |state| state.id) {
            tree.lazies[index].hold = HOLD;
        }
        tree.request_frame();
        true
    }
}
