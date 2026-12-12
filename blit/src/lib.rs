//! a small immediate-mode library for building user interfaces
//!
//! # frame lifecycle
//!
//! every frame builds the [`Tree`] from scratch, then lays it out and paints it
//!
//! 1. [`Tree::build`] builds the node tree. nodes are added and described, but nothing is sized
//!    or drawn yet. a node defers its own content to closures from [`Ui::measure`] and
//!    [`Ui::paint`]
//! 2. [`Tree::layout`] sizes and positions every node, running each layout and measure closure
//! 3. [`Tree::paint`] runs each paint closure with its node's solved area
//!
//! unlike cursor based immediate mode libraries, [`Ui`] is **not** a shared cursor for the entire frame.
//! each [`Ui`] is a handle to a single node while it is being built, used to configure its
//! properties, content, interactions, and layout
//!
//! # when a host draws
//!
//! a host builds a frame for input, while [`Tree::has_pending_redraw`] is true, and when
//! [`Tree::next_timer_deadline`] is due, and sleeps otherwise. an app does not poll
//!
//! - a mouse or pen move is input only when it can change what shows: the host asks
//!   [`Tree::pointer_move_needs_frame`], which says so when the widget under the pointer changed (hover enters or
//!   leaves), a press, touch, drag or wheel sequence is live, or the pointer is over a widget whose interaction sets
//!   [`Interact::TRACK`]. any other move only updates [`Ui::mouse_position`] for the next frame to read. a widget
//!   that reads the position without a drag, or [`input::Input::MouseMove`] itself, must set `TRACK`
//! - an app that refreshes itself on a schedule asks for it in the build with [`Ui::timer`] or [`Ui::interval`], which
//!   wake the host at the deadline and nothing in between: no frame is drawn between deadlines, and a tick that
//!   changes nothing costs one frame
//! - something the app learns from outside (a download that finished, a socket message, a thread) tells the host:
//!   `EventLoopProxy::send_event` in `blit-desktop`, `WebProxy::send` and `Waker::request_frame` in `blit-web`. a
//!   value changed behind the tree's back needs [`Tree::request_frame`]
//!
//! # layout
//!
//! a node arranges its children with the [`Layout`] from [`Ui::layout`]. each child can pass
//! the layout a [`Layout::Item`] through [`Child::item`]
//!
//! a layout works one axis at a time
//!
//! - [`Layout::fit`] reports the smallest and natural extents of the content
//! - [`Layout::distribute`] splits the final extent and positions the children
//!
//! [`Ui::place`] positions a node outside its parent's flow, relative to a target node, with a
//! [`Place`]. popovers use this
//!
//! # interaction
//!
//! [`Ui::interact`] adds an [`Interact`] to a node and returns its latest response.
//! interactions run before each build using the last build's layout, so a widget sees this
//! frame's input while it builds
//!
//! # identity
//!
//! every node receives a stable [`Id`] matched across frames without hashing:
//!
//! - **call site** ([`Container::child`]): matches by parent and source location. components
//!   should take their own [`Ui`] rather than a parent [`Container`] so each caller's call site
//!   keeps its own identity as siblings come and go, and the component stays independent of its
//!   parent's [`Layout`]
//! - **keyed** ([`Child::key`]): matches by an integer [`Key`] in a [`Scope`] (from [`Ui::scope`]
//!   or [`Scope::ROOT`]), for dynamic lists or nodes that move between parents
//!
//! [`Ui::resolve`] looks up a keyed node's [`Id`] ahead of time and [`Ui::node`] queries its
//! previous area or attaches interactions by [`Id`]. an [`Id`] expires once its node is neither
//! built nor referenced for a frame, so resolve it each frame rather than storing [`Id`]s
//!
//! **call site**
//!
//! ```
//! # use blit::{Context, Ui};
//! fn button<C: Context>(mut ui: Ui<'_, C>) {
//!     ui.insert(());
//! }
//!
//! fn toolbar<C: Context>(ui: Ui<'_, C>, show_extra: bool) {
//!     let mut row = ui.layout(());
//!     if show_extra {
//!         button(row.child().ui());
//!     }
//!     // distinct call site, so this button keeps its identity when show_extra toggles
//!     button(row.child().ui());
//! }
//! ```
//!
//! **keyed**
//!
//! ```
//! # use blit::{Context, Ui};
//! fn list<C: Context>(mut ui: Ui<'_, C>, rows: &[u32]) {
//!     let scope = ui.scope();
//!     let mut column = ui.layout(());
//!     for &row in rows {
//!         // keyed by row, so each keeps its state when the list reorders
//!         column.child().key(scope, row).insert(());
//!     }
//! }
//! ```
//!
//! # context
//!
//! everything is generic over a [`Context`], which carries frame wide resources such as a
//! renderer, theme, or asset cache into every widget, layout and paint closure. keep application
//! state in your app and pass it down explicitly. a context opts into capabilities:
//!
//! - [`Paint<T>`](Paint) draws command `T`. paint callbacks send commands through it
//! - [`HasFrameStore`] provides a [`FrameStore`] for data that lasts the whole frame
//!
//! # storage
//!
//! blit provides two ways to store temporary data without allocating:
//!
//! - [`Scratch`] lasts until the current scope ends
//!   - [`Ui::scratch`]
//!   - [`LayoutCx::scratch`]
//!   - [`PaintCx::scratch`]
//! - [`FrameSlice`] lasts the whole frame. use it for data a draw command reads later
//!   - [`HasFrameStore`]

#![no_std]

extern crate alloc;

pub use self::{
    animation::{Animation, AnimationOptions, Easing, Motion, MotionProps, Spring, Tween},
    focus::{FocusGroup, FocusScope},
    form::{EnterKeyHint, FieldType, FormField, FormFieldView, FormMeta},
    frame_store::{FrameSlice, FrameSliceBuilder, FrameStore, FrameStoreMut, HasFrameStore},
    geometry::{
        Constraints, Corners, LogicalPoint, LogicalRect, LogicalSize, PhysicalPoint, PhysicalRect, PhysicalSize, Point,
        Rect, Scalar, Scale2, Sides, Size,
    },
    interact::{Contact, ContactId, ContactSource, Contacts, Interact, InteractCx, KeyboardEvent, Phase, ScrollEvent},
    layout::{Axis, Children, Fit, Layout, LayoutCx, Place, PlaceCx},
    lazy::{Lazy, ScrollAnchor},
    node::NodeId,
    paint::PaintCx,
    preferences::{ColorScheme, Contrast, Preferences},
    scratch::{Scratch, ScratchBuffer, ScratchStr, StrSource},
    semantics::{Action, Actions, Number, Role, SemanticNode, SemanticState, SemanticTree, Semantics, Toggled, Value},
    timer::Timer,
    ui::{Child, Container, NodeRef, Ui},
};

mod animation;
mod arena;
mod focus;
mod form;
mod frame_store;
mod geometry;
mod interact;
mod layout;
mod lazy;
mod macros;
mod math;
mod node;
mod paint;
mod preferences;
mod scratch;
mod semantics;
#[cfg(feature = "frame-stats")]
pub mod stats;
mod timer;
mod ui;

pub mod input;

#[doc(hidden)]
pub mod internal;

use alloc::vec::Vec;
use core::{
    any::TypeId,
    marker::PhantomData,
    num::NonZeroU32,
    ops::{BitOr, BitOrAssign},
    panic::Location,
    time::Duration,
};

use self::{
    animation::{AnimationState, MotionState, Playback},
    arena::{BumpArena, BumpId},
    focus::Navigation,
    input::{Input, KeyInput, MouseButton, ScrollPhase, TextInputRequest, TouchPhase},
    interact::InteractionState,
    internal::{
        animator::Animator,
        bump::{Bump, Offset},
    },
    node::*,
    semantics::SemanticsState,
    timer::TimerState,
};

/// resources shared by every widget, layout and painter in a frame
pub trait Context {
    /// coordinate type for all frame geometry
    type Scalar: Scalar;

    /// the node built at `location` repeats `key` in `scope` and takes a fresh id instead
    fn duplicate_key(&mut self, _scope: Scope, _key: u64, _location: &'static Location<'static>) {}
}

impl Context for () {
    type Scalar = f32;
}

/// accepts one kind of drawing operation in frame coordinates
pub trait Paint<T>: Context {
    /// area supplies placement and dimensions while the operation defines any outsets
    fn paint(&mut self, area: Rect<Self::Scalar>, command: &T);
}

builder! {
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct FrameInfo<T: Scalar> {
        new(size: Size<T>),
        /// the height at the bottom of the screen that something else covers, such as a soft keyboard
        ///
        /// see [`Ui::visible_area`]. a host that resizes the screen for the keyboard leaves it zero
        obscured_bottom: T = T::ZERO,
    }
}

/// attaches visuals or behavior to a node through [`Ui::insert`]
///
/// borrows `&mut Ui` so it cannot change the node's layout or placement, allowing multiple
/// pieces to layer on the same node
pub trait Content<C: Context> {
    fn insert(self, ui: &mut Ui<'_, C>);
}

/// stable identity for a node across frames, see [`crate#identity`]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Id {
    slot: u32,
    generation: NonZeroU32,
}

impl Id {
    /// the tree root
    pub const ROOT: Self = Self {
        slot: 0,
        generation: NonZeroU32::MIN,
    };

    /// the id as a number that [`Self::from_bits`] turns back into it
    ///
    /// for handing ids to systems that identify nodes by number, such as assistive technology
    pub const fn to_bits(self) -> u64 {
        (self.generation.get() as u64) << 32 | self.slot as u64
    }

    /// the id [`Self::to_bits`] made `bits` from, none for any other number
    pub const fn from_bits(bits: u64) -> Option<Self> {
        match NonZeroU32::new((bits >> 32) as u32) {
            Some(generation) => Some(Self {
                slot: bits as u32,
                generation,
            }),
            None => None,
        }
    }
}

/// a space of keys, so keys from unrelated code never meet
///
/// [`Ui::scope`] makes one owned by a node and a call site, and [`Scope::ROOT`] belongs to the app
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Scope(Id);

impl Scope {
    /// the app's own scope, which widgets leave alone
    pub const ROOT: Self = Self(Id::ROOT);
}

/// a key in a [`Scope`], any integer widened so one value names one node whatever its type
pub trait Key: Copy {
    fn value(self) -> u64;
}

macro_rules! key {
    ($($integer:ty),*) => {$(
        impl Key for $integer {
            fn value(self) -> u64 {
                self as u64
            }
        }
    )*};
}

key!(u8, u16, u32, u64, usize, i8, i16, i32, i64, isize);

impl<C: Context> Content<C> for () {
    fn insert(self, _: &mut Ui<'_, C>) {}
}

// repr(C) locks field order so the hot build fields stay packed at the front
#[repr(C)]
pub struct Tree<C: Context> {
    //
    // build
    //
    nodes: Vec<StoredNode>,
    old_nodes: Vec<StoredNode>,
    // how each node was told apart from its siblings, kept apart so nodes fit one cache line
    marks: Vec<Mark>,
    old_marks: Vec<Mark>,
    /// call sites of children under the open nodes
    sites: Vec<Site>,
    placements: Vec<Rect<C::Scalar>>,
    old_placements: Vec<Rect<C::Scalar>>,
    // sparse paint order offsets, empty when all zero
    z_indices: Vec<i16>,
    // each node's clip, resolved after layout, empty when no clips
    resolved_clips: Vec<ResolvedClipId>,
    measures: Vec<StoredMeasure<C>>,
    paints: Vec<StoredPaint<C>>,
    aux: Vec<Aux<C::Scalar>>,
    places: Vec<StoredPlace<C>>,
    node_motions: Vec<NodeMotion>,
    /// nodes in paint order, empty when tree order
    paint_order: Vec<NodeId>,
    /// roots of the subtrees marked [`Ui::inert`] in this build
    inert: Vec<u32>,

    //
    // retained state
    //
    slots: Slots,
    interaction: InteractionState<C::Scalar>,
    navigation: Navigation,
    animations: Vec<AnimationState>,
    semantics: SemanticsState<C::Scalar>,
    // the scopes made by call sites, sorted by call
    scopes: Vec<CallScope>,
    motions: Vec<MotionState<C::Scalar>>,
    timers: Vec<TimerState>,
    /// the lazy subtrees, sorted by id, see [`Lazy`]
    lazies: Vec<lazy::LazyState<C::Scalar>>,
    /// the nodes from a skipped lazy node to the end of its stand-in subtree in this build, in order
    ghosts: Vec<(u32, u32)>,
    /// the same ranges in the previous build
    old_ghosts: Vec<(u32, u32)>,
    /// scroll anchors requested in this build, resolved after the layout
    anchors: Vec<lazy::AnchorRequest<C::Scalar>>,
    /// how far the layout moved each anchored scroll's offset, for the next build
    anchor_shifts: Vec<(Id, C::Scalar)>,
    /// the lazy subtree focus is to enter once it is built, and whether from its end
    lazy_enter: Option<lazy::Chain>,
    /// focus requested during this build, applied once it resolves
    focus: FocusRequest,
    text_input: Option<TextInputRequest<C::Scalar>>,
    /// text inputs that belong to a form, registered in this build
    form_fields: Vec<FormField>,
    /// forms the app submitted in this build
    form_submits: Vec<alloc::string::String>,
    /// forms the app confirmed in this build
    form_confirms: Vec<alloc::string::String>,

    //
    // node kinds & storage
    //
    layout_kinds: Vec<LayoutKind<C>>,
    bump: BumpArena,
    scratch: ScratchBuffer,

    //
    // frame inputs
    //
    input: Input<C::Scalar>,
    preferences: Preferences,
    time: Duration,
    screen: Rect<C::Scalar>,
    /// the height at the bottom of `screen` that a soft keyboard or another host overlay covers
    obscured_bottom: C::Scalar,
    /// the visible area got smaller in this build in a way a focused text input needs to be brought into view
    /// for: a soft keyboard covers more, or the screen shrank while a text input held focus
    visible_shrunk: bool,

    //
    // flags, grouped at the end to avoid padding under repr(C)
    //
    has_custom_order: bool,
    has_clips: bool,
    resized: bool,
    frame_requested: bool,
    /// the next frame updates interactions against this layout
    settle: bool,
    /// the latest build had no input, a timer or a requested frame woke it
    quiet: bool,
    /// the latest build was woken by a mouse move or leave with no contact or wheel sequence live
    hovering: bool,
    /// a lazy subtree stood in for its content in the latest layout and shows there
    lazy_stale: bool,
    #[cfg(feature = "frame-stats")]
    stats: stats::Recorder,
}

impl<C: Context> Default for Tree<C> {
    fn default() -> Self {
        Self {
            nodes: Vec::new(),
            old_nodes: Vec::new(),
            inert: Vec::new(),
            marks: Vec::new(),
            old_marks: Vec::new(),
            sites: Vec::new(),
            placements: Vec::new(),
            old_placements: Vec::new(),
            z_indices: Vec::new(),
            resolved_clips: Vec::new(),
            measures: Vec::new(),
            paints: Vec::new(),
            aux: Vec::new(),
            places: Vec::new(),
            node_motions: Vec::new(),
            paint_order: Vec::new(),

            slots: Slots::default(),
            interaction: InteractionState::default(),
            navigation: Navigation::default(),
            animations: Vec::new(),
            semantics: SemanticsState::default(),
            scopes: Vec::new(),
            motions: Vec::new(),
            timers: Vec::new(),
            lazies: Vec::new(),
            ghosts: Vec::new(),
            old_ghosts: Vec::new(),
            anchors: Vec::new(),
            anchor_shifts: Vec::new(),
            lazy_enter: None,
            focus: FocusRequest::Keep,
            text_input: None,
            form_fields: Vec::new(),
            form_submits: Vec::new(),
            form_confirms: Vec::new(),

            layout_kinds: Vec::new(),
            bump: BumpArena::default(),
            scratch: ScratchBuffer::default(),

            input: Input::None,
            preferences: Preferences::default(),
            time: Duration::ZERO,
            screen: Rect::default(),
            obscured_bottom: C::Scalar::ZERO,
            visible_shrunk: false,

            has_custom_order: false,
            has_clips: false,
            resized: false,
            frame_requested: true,
            settle: false,
            quiet: false,
            hovering: false,
            lazy_stale: false,
            #[cfg(feature = "frame-stats")]
            stats: stats::Recorder::default(),
        }
    }
}

impl<C: Context> Tree<C> {
    /// whether `node` or one of its ancestors was marked [`Ui::inert`] in this build
    pub(crate) fn is_inert(&self, node: NodeId) -> bool {
        if self.inert.is_empty() {
            return false;
        }
        let mut at = node;
        loop {
            if self.inert.contains(&(at.index() as u32)) {
                return true;
            }
            if at.index() == 0 {
                return false;
            }
            at = self.nodes[at.index()].parent;
        }
    }

    /// what the focused text input asked for in the last build
    ///
    /// hosts enable their input method and place its candidate window from this, and disable it on `None`
    pub fn text_input(&self) -> Option<&TextInputRequest<C::Scalar>> {
        self.text_input.as_ref()
    }

    /// the text inputs that belong to a form in the latest build, with their place in the latest layout
    ///
    /// hosts that give the platform real form controls mirror these. valid after [`Self::layout`]
    pub fn form_fields(&self) -> impl Iterator<Item = FormFieldView<'_, C::Scalar>> {
        self.form_fields.iter().filter_map(|field| {
            let node = self.slots.node(field.id)?;
            let bounds = self.placements.get(node.index()).copied()?;
            let clip = self
                .resolved_clips
                .get(node.index())
                .and_then(|clip| clip.index())
                .map_or(self.screen, |clip| self.interaction.clips[clip].bounds);
            Some(FormFieldView {
                field,
                bounds,
                clip,
                inert: self.is_inert(node),
            })
        })
    }

    /// the forms the app submitted in the latest build, by group name
    ///
    /// a host with real form elements submits them, which is what lets a password manager offer to save
    pub fn form_submits(&self) -> &[alloc::string::String] {
        &self.form_submits
    }

    /// the forms the app confirmed in the latest build, by group name
    ///
    /// a confirmation says the submit was accepted, a host with a password manager stores the credentials only then
    pub fn form_confirms(&self) -> &[alloc::string::String] {
        &self.form_confirms
    }

    /// rebuilds the tree for one input
    ///
    /// call [`Self::layout`] after every build, as the next build reads that layout
    ///
    /// a build woken by nothing but a timer or a requested frame, or by a mouse move or leave while no press, touch
    /// or wheel sequence is live, that leaves the nodes, their places, what a pointer can hit and focus as they
    /// were, is not followed by a settling build. a widget that stores
    /// something in a build and expects the next build to read it must call [`Ui::request_frame`]
    pub fn build<R>(
        &mut self,
        context: &mut C,
        info: FrameInfo<C::Scalar>,
        time: Duration,
        input: Input<C::Scalar>,
        build: impl FnOnce(Ui<'_, C>) -> R,
    ) -> R {
        // interactions update against the previous layout, so every frame settles in one more
        // unless nothing but settling built it
        let settling = match input {
            Input::None => {
                core::mem::take(&mut self.settle)
                    && !self.has_pending_redraw()
                    && self.screen.size() == info.size
                    && self.obscured_bottom == info.obscured_bottom
                    && self.next_timer_deadline().is_none_or(|deadline| deadline > time)
            }
            _ => false,
        };
        self.settle = !settling;
        #[cfg(feature = "frame-stats")]
        let (stats_start, stats_text) = {
            self.stats.begin_build(matches!(input, Input::None), settling);
            (stats::now(), stats::TextTotals::read())
        };
        self.frame_requested = false;
        // interactions update against the previous build's nodes
        if self.interaction.begin(&input, time, &self.nodes) {
            self.navigate(&input);
        }
        // a pointer move that only changes the hover, as far as the interactions can tell
        self.hovering =
            matches!(input, Input::MouseMove { .. } | Input::MouseLeave) && self.interaction.only_hovering();
        core::mem::swap(&mut self.nodes, &mut self.old_nodes);
        core::mem::swap(&mut self.marks, &mut self.old_marks);
        core::mem::swap(&mut self.placements, &mut self.old_placements);
        self.nodes.clear();
        self.marks.clear();
        self.placements.clear();
        self.z_indices.clear();
        self.has_custom_order = false;
        self.has_clips = false;
        self.slots.begin();
        self.focus = FocusRequest::Keep;
        self.navigation.begin();
        let had_text_input = self.text_input.take().is_some();
        self.form_fields.clear();
        self.form_submits.clear();
        self.form_confirms.clear();
        self.measures.clear();
        self.paints.clear();
        self.aux.clear();
        self.places.clear();
        self.node_motions.clear();
        self.sites.clear();
        self.bump.clear();
        for kind in &mut self.layout_kinds {
            kind.default_item = BumpId::NONE;
        }
        self.paint_order.clear();
        self.inert.clear();
        core::mem::swap(&mut self.ghosts, &mut self.old_ghosts);
        self.ghosts.clear();
        self.anchors.clear();
        for lazy in &mut self.lazies {
            lazy.seen = false;
        }
        if let Input::Preferences(preferences) = &input {
            self.preferences = *preferences;
        }
        self.quiet = matches!(input, Input::None);
        self.input = input;
        self.time = time;
        let size = info.size;
        self.resized = self.screen.size() != size;
        // a resize without a focused text input, or one the keyboard does not cause (a window dragged, the
        // browser address bar collapsing), is no reason to move the page
        let keyboard = info.obscured_bottom > self.obscured_bottom;
        let shrank = size.height - info.obscured_bottom < self.screen.height - self.obscured_bottom;
        self.visible_shrunk = keyboard || (shrank && had_text_input);
        self.obscured_bottom = info.obscured_bottom;
        self.screen = Rect::new(C::Scalar::ZERO, C::Scalar::ZERO, size.width, size.height);
        for animation in &mut self.animations {
            animation.seen = false;
        }
        for state in &mut self.motions {
            state.seen = false;
        }
        for timer in &mut self.timers {
            timer.seen = false;
        }

        let root = self.push_node(None, Id::ROOT, Mark::Named);
        if self.semantics.enabled() {
            self.semantics.begin();
        }
        let mut scratch = core::mem::take(&mut self.scratch);
        let old = self.slots.old(Id::ROOT).map_or(Slots::NONE, |node| node as u32);
        #[cfg(feature = "frame-stats")]
        let app_start = stats::now();
        let output = build(Ui::new(self, context, &scratch, root, old));
        #[cfg(feature = "frame-stats")]
        {
            self.stats.current.app_ns += stats::now().saturating_sub(app_start);
        }
        scratch.reset();
        self.scratch = scratch;
        self.keep_ghosts();
        // a scope this build did not make dies with the next one
        let slots = &self.slots;
        self.scopes.retain(|scope| slots.is_kept(scope.id));
        assert_eq!(
            self.nodes[0].subtree_end as usize,
            self.nodes.len() - 1,
            "a frame must have exactly one root"
        );
        #[cfg(feature = "frame-stats")]
        {
            let current = &mut self.stats.current;
            current.build_ns += stats::now().saturating_sub(stats_start);
            current.text_build.add(stats::TextTotals::read().since(stats_text));
            current.builds += 1;
            current.nodes = self.nodes.len() as u32;
            current.skipped_nodes = self.ghosts.iter().map(|&(start, end)| end - start).sum();
        }
        output
    }

    /// resolves layout, positioning, clipping and interaction for the built tree
    pub fn layout(&mut self, context: &mut C) {
        #[cfg(feature = "frame-stats")]
        let (stats_start, stats_text) = (stats::now(), stats::TextTotals::read());
        let bump = core::mem::take(&mut self.bump);
        let mut scratch = core::mem::take(&mut self.scratch);
        layout::resolve(
            self,
            &bump,
            &scratch,
            context,
            NodeId::new(0),
            Constraints::tight(self.screen.size()),
            true,
        );
        layout::position(self);
        self.apply_anchors();
        #[cfg(feature = "frame-stats")]
        let stats_placed = stats::now();
        for state in &mut self.motions {
            state.flying &= state.is_active();
        }
        // a lifted node paints above everything under its lift target while it flies to a new reference
        for index in 0..self.node_motions.len() {
            let NodeMotion {
                node,
                motion: Motion { lift: Some(lift), .. },
            } = self.node_motions[index]
            else {
                continue;
            };
            let id = self.nodes[node.index()].id;
            let flying = self
                .motions
                .binary_search_by_key(&id, |state| state.id)
                .is_ok_and(|state| self.motions[state].flying);
            // a target that was not built before the node leaves it with its own parent
            if flying && let Some(parent) = ui::resolve_target(self, node, lift) {
                self.aux_mut(node).visual_parent = parent;
                self.set_z_index(node, i16::MAX);
                self.has_custom_order = true;
            }
        }
        #[cfg(feature = "frame-stats")]
        let stats_ordering = stats::now();
        paint::resolve_order(self, &scratch);
        self.interaction.begin_clips();
        paint::resolve_clips(self);
        self.check_lazies();
        // interactions bind against this build, and may move focus
        let focus_before = self.interaction.focused;
        #[cfg(feature = "frame-stats")]
        let stats_interact = stats::now();
        interact::resolve(self);
        #[cfg(feature = "frame-stats")]
        let stats_resolved = stats::now();
        // a build nothing but a timer or a requested frame woke, that left the tree as it was, has no new
        // layout to settle interactions against: the next build would see what this one saw. what a pointer
        // can hit and where focus is are compared as resolved, so inert, stacking, touch margins, clips and
        // focus changes all count
        if self.settle
            && (self.quiet || self.hovering)
            && self.interaction.focused == focus_before
            && self.interaction.hits_unchanged()
            && self.same_tree()
        {
            self.settle = false;
        }
        self.semantics.resolve(
            &self.nodes,
            &self.placements,
            &self.resolved_clips,
            &self.interaction.clips,
            self.screen,
        );
        self.animations.retain(|animation| animation.seen);
        self.motions.retain(|state| state.seen);
        self.timers.retain(|timer| timer.seen);
        scratch.reset();
        self.scratch = scratch;
        self.bump = bump;
        #[cfg(feature = "frame-stats")]
        self.record_layout(
            stats_start,
            [stats_placed, stats_ordering, stats_interact, stats_resolved],
            stats_text,
        );
    }

    /// adds the layout that just ran to the stats of the frame
    #[cfg(feature = "frame-stats")]
    fn record_layout(&mut self, start: u64, marks: [u64; 4], text: stats::TextTotals) {
        let end = stats::now();
        let visible = (0..self.nodes.len())
            .filter(|&node| self.visible_part(self.placements[node], node).is_some())
            .count() as u32;
        let current = &mut self.stats.current;
        current.layout_ns += end.saturating_sub(start);
        current.layout_place_ns += marks[0].saturating_sub(start);
        current.layout_motion_ns += marks[1].saturating_sub(marks[0]);
        current.layout_order_ns += marks[2].saturating_sub(marks[1]);
        current.interact_ns += marks[3].saturating_sub(marks[2]);
        current.semantics_ns += end.saturating_sub(marks[3]);
        current.text_layout.add(stats::TextTotals::read().since(text));
        current.visible_nodes = visible;
        current.hover = self.interaction.hover_key();
    }

    /// whether the latest layout holds the same nodes, interactive or not, in the same places as the one before
    fn same_tree(&self) -> bool {
        !self.resized
            && self.nodes.len() == self.old_nodes.len()
            && self.placements == self.old_placements
            && self
                .nodes
                .iter()
                .zip(&self.old_nodes)
                .all(|(new, old)| new.id == old.id && new.parent == old.parent && new.interactive == old.interactive)
    }

    /// paints the resolved tree and releases its retained values
    pub fn paint(
        &mut self,
        context: &mut C,
        push_clip: impl FnMut(&mut C, Rect<C::Scalar>, Corners<C::Scalar>),
        pop_clip: impl FnMut(&mut C),
    ) {
        let mut bump = core::mem::take(&mut self.bump);
        let mut scratch = core::mem::take(&mut self.scratch);
        #[cfg(feature = "frame-stats")]
        let (stats_start, stats_text) = (stats::now(), stats::TextTotals::read());
        #[allow(unused_variables)]
        let counts = paint::paint(self, &bump, &scratch, context, push_clip, pop_clip);
        scratch.reset();
        self.scratch = scratch;
        bump.clear();
        self.bump = bump;
        #[cfg(feature = "frame-stats")]
        {
            let current = &mut self.stats.current;
            current.paint_ns += stats::now().saturating_sub(stats_start);
            current.text_paint.add(stats::TextTotals::read().since(stats_text));
            current.painted_nodes = counts.painted;
            current.painters = counts.painters;
            current.outside_nodes = counts.outside_nodes;
            current.outside_painters = counts.outside_painters;
            self.stats.end_frame();
        }
    }

    /// what the latest frame cost, from its first build to the end of its paint
    ///
    /// the host fills in what it runs itself with [`Self::last_frame_stats_mut`]
    #[cfg(feature = "frame-stats")]
    pub fn last_frame_stats(&self) -> &stats::FrameStats {
        &self.stats.last
    }

    /// the stats of the latest frame, for the host to add its raster and presentation costs
    #[cfg(feature = "frame-stats")]
    pub fn last_frame_stats_mut(&mut self) -> &mut stats::FrameStats {
        &mut self.stats.last
    }

    /// the system preferences in effect for the current build
    pub fn preferences(&self) -> &Preferences {
        &self.preferences
    }

    pub fn has_pending_redraw(&self) -> bool {
        self.frame_requested
            || self.settle
            || self.animations.iter().any(AnimationState::is_active)
            || self.motions.iter().any(MotionState::is_active)
    }

    pub fn next_timer_deadline(&self) -> Option<Duration> {
        self.timers
            .iter()
            .filter_map(TimerState::deadline)
            .chain(self.interaction.deadline)
            .min()
    }

    /// takes a mouse or pen move from a host and says whether it needs a frame
    ///
    /// call it instead of building [`Input::MouseMove`] for every move. it stores the position, so a `false`
    /// needs no frame at all: the next build, woken by anything, reads it through [`Ui::mouse_position`]. it is `true`
    /// when the widget under the pointer changed (so the hover chain did: it enters or leaves a widget), when a
    /// press, touch, drag or wheel sequence is live, and when the pointer is over a widget that asked to follow
    /// it with [`Interact::TRACK`]. when it is `true` the host builds the move as usual. a host that has input
    /// queued builds without asking. leaving the window is [`Input::MouseLeave`], always built
    ///
    /// the answer goes by the latest layout, so call it only while no build is pending, or let the pending one
    /// run first: a move that is skipped while the layout is about to change is still read by that build
    pub fn pointer_move_needs_frame(&mut self, position: Point<C::Scalar>) -> bool {
        self.interaction.pointer_move_needs_frame(position, &self.nodes)
    }

    /// whether a widget that takes a zoom gesture (see [`Interact::ZOOM`]) holds `position` in the latest layout
    ///
    /// clipping, inert subtrees and widgets painted over it count, so a host can decide at once whether to
    /// keep ctrl and wheel from zooming the page
    pub fn zoom_at(&self, position: Point<C::Scalar>) -> bool {
        self.interaction.zoom_at(position, &self.nodes)
    }

    pub fn request_frame(&mut self) {
        self.frame_requested = true;
    }

    /// returns the area of the node with `id` in the latest layout
    ///
    /// valid after [`Self::layout`]
    pub fn area(&self, id: Id) -> Option<Rect<C::Scalar>> {
        let node = self.slots.node(id)?;
        // a node a skipped lazy subtree stands in for has no place, see [`Lazy`]
        if lazy::inside(&self.ghosts, node.index() as u32) {
            return None;
        }
        self.placements.get(node.index()).copied()
    }

    /// the part of the node with `id` that shows in the latest layout, none when it is clipped away entirely,
    /// outside the screen or unknown
    ///
    /// the area intersected with the clip of every clipping ancestor and with the screen, so a host can tell
    /// what is worth drawing or animating. valid after [`Self::layout`]. unlike [`Ui::visible_rect`], which
    /// answers from the layout before the build in progress, this reads the layout just made
    ///
    /// see [`Ui::visible_rect`] for what counts as visible
    pub fn visible_rect(&self, id: Id) -> Option<Rect<C::Scalar>> {
        let node = self.slots.node(id)?.index();
        if lazy::inside(&self.ghosts, node as u32) {
            return None;
        }
        let area = self.placements.get(node).copied()?;
        self.visible_part(area, node)
    }

    /// `area` of the node at `node` in the latest layout, cut by its clip and by the visible part of the screen
    fn visible_part(&self, area: Rect<C::Scalar>, node: usize) -> Option<Rect<C::Scalar>> {
        let clip = self
            .resolved_clips
            .get(node)
            .and_then(|clip| clip.index())
            .map_or(self.screen, |clip| self.interaction.clips[clip].bounds);
        let height = (self.screen.height - self.obscured_bottom).max(C::Scalar::ZERO);
        let window = Rect::new(self.screen.x, self.screen.y, self.screen.width, height);
        area.intersection(clip)?.intersection(window)
    }

    /// turns semantic collection on or off, off by default
    ///
    /// a frame built while it is off describes nothing and costs nothing, see [`Ui::semantics`]
    pub fn set_semantics(&mut self, enabled: bool) {
        self.semantics.set_enabled(enabled);
    }

    /// the described nodes of the latest frame and what changed since the frame before
    ///
    /// none while collection is off or before the first frame built with it on. valid after [`Self::layout`]
    pub fn semantics(&self) -> Option<SemanticTree<'_, C::Scalar>> {
        self.semantics.tree(self.interaction.focused)
    }

    /// the id keyed `key` in `scope`, if anything holds it
    pub fn find(&self, scope: Scope, key: impl Key) -> Option<Id> {
        self.slots.find(scope.0, key.value())
    }
}

//
// internals
//

impl<C: Context> Tree<C> {
    /// pushes a node and assigns `id` to it
    #[inline(always)]
    fn push_node(&mut self, parent: Option<NodeId>, id: Id, mark: Mark) -> NodeId {
        let node = NodeId::new(self.nodes.len());
        let place_scope = parent.map_or(node, |parent| self.nodes[parent.index()].place_scope);
        self.slots.set(id, node);
        self.marks.push(mark);
        self.nodes.push(StoredNode {
            id,
            parent: parent.unwrap_or(node),
            subtree_end: node.index() as u32,
            first_measure: StoredMeasureId::NONE,
            last_paint: StoredPaintId::NONE,
            layout: BumpId::NONE,
            layout_kind: 0,
            aux: AuxId::NONE,
            place: PlaceId::NONE,
            place_scope,
            item: BumpId::NONE,
            target: parent.unwrap_or(node),
            interactive: false,
        });
        node
    }

    fn set_z_index(&mut self, node: NodeId, z_index: i16) {
        if z_index != 0 {
            self.has_custom_order = true;
        } else if self.z_indices.is_empty() {
            return;
        }
        let index = node.index();
        if self.z_indices.len() <= index {
            self.z_indices.resize(index + 1, 0);
        }
        self.z_indices[index] = z_index;
    }

    fn aux_mut(&mut self, node: NodeId) -> &mut Aux<C::Scalar> {
        let stored = &mut self.nodes[node.index()];
        let index = match stored.aux.index() {
            Some(index) => index,
            None => {
                stored.aux = AuxId::new(self.aux.len());
                self.aux.push(Aux {
                    visual_parent: stored.parent,
                    clip: None,
                    limits: Constraints::loose(Size::uniform(C::Scalar::UNBOUNDED)),
                    padding: Sides::all(C::Scalar::ZERO),
                    hit: Sides::all(C::Scalar::ZERO),
                    motion: NodeMotionId::NONE,
                });
                self.aux.len() - 1
            }
        };
        &mut self.aux[index]
    }
}

#[cfg(doctest)]
#[doc = include_str!("../tests/compile_fail.md")]
mod compile_fail {}
