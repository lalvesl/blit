//! what nodes are, for assistive technology and keyboard navigation
//!
//! a node describes itself with [`Ui::semantics`]. the described nodes form a [`SemanticTree`]
//! whose bounds come from the solved layout, and each layout also diffs it against the previous
//! one so a host only translates what changed. collection is off until [`Tree::set_semantics`]
//! turns it on, and costs a branch per call while off

use alloc::{string::String, vec::Vec};
use core::fmt::Write;

use crate::*;

/// the kind of control or content a node is
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Role {
    /// groups related nodes
    #[default]
    Group,
    /// the whole window, which the root node is unless it says otherwise
    Window,
    Button,
    CheckBox,
    RadioButton,
    Switch,
    TextInput,
    Slider,
    /// a movable divider between two panes
    Splitter,
    Label,
    Heading,
    Image,
    Link,
    List,
    ListItem,
    ScrollArea,
    Scrollbar,
    Dialog,
    Menu,
    MenuItem,
    Tab,
    TabList,
    TabPanel,
    ProgressBar,
    Tooltip,
    Separator,
}

macro_rules! flags {
    ($(#[$attribute:meta])* $name:ident($bits:ty) { $($(#[$flag_doc:meta])* $flag:ident = $bit:expr,)* }) => {
        $(#[$attribute])*
        #[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
        pub struct $name($bits);

        impl core::fmt::Debug for $name {
            fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
                let mut first = true;
                $(
                    if self.contains(Self::$flag) {
                        write!(f, "{}{}", if first { "" } else { " | " }, stringify!($flag))?;
                        first = false;
                    }
                )*
                if first {
                    f.write_str("NONE")?;
                }
                Ok(())
            }
        }

        impl $name {
            pub const NONE: Self = Self(0);
            $($(#[$flag_doc])* pub const $flag: Self = Self(1 << $bit);)*

            /// whether every flag in `flags` is set
            pub const fn contains(self, flags: Self) -> bool {
                self.0 & flags.0 == flags.0
            }

            pub const fn is_empty(self) -> bool {
                self.0 == 0
            }
        }

        impl BitOr for $name {
            type Output = Self;

            fn bitor(self, other: Self) -> Self {
                Self(self.0 | other.0)
            }
        }

        impl BitOrAssign for $name {
            fn bitor_assign(&mut self, other: Self) {
                self.0 |= other.0;
            }
        }
    };
}

flags! {
    /// conditions of a node that assistive technology announces
    SemanticState(u16) {
        DISABLED = 0,
        CHECKED = 1,
        /// neither checked nor unchecked
        MIXED = 2,
        EXPANDED = 3,
        SELECTED = 4,
        PASSWORD = 5,
        REQUIRED = 6,
        READ_ONLY = 7,
        MULTILINE = 8,
        /// the node's own orientation, for dividers and scrollbars
        HORIZONTAL = 9,
        VERTICAL = 10,
        /// blocks the nodes behind it
        MODAL = 11,
    }
}

flags! {
    /// what assistive technology may ask a node to do, see [`Action`]
    Actions(u16) {
        FOCUS = 0,
        CLICK = 1,
        INCREMENT = 2,
        DECREMENT = 3,
        SET_VALUE = 4,
        SCROLL_UP = 5,
        SCROLL_DOWN = 6,
        SCROLL_LEFT = 7,
        SCROLL_RIGHT = 8,
        SCROLL_INTO_VIEW = 9,
        EXPAND = 10,
        COLLAPSE = 11,
    }
}

/// a request from assistive technology, delivered as [`Input::Action`]
///
/// a widget handles it through [`InteractCx::action`], like a pointer or key event
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Focus,
    Click,
    Increment,
    Decrement,
    SetNumber(f64),
    SetText(String),
    ScrollUp,
    ScrollDown,
    ScrollLeft,
    ScrollRight,
    ScrollIntoView,
    Expand,
    Collapse,
}

impl Action {
    /// the flag a node advertises in [`Semantics::actions`] to accept this action
    pub fn kind(&self) -> Actions {
        match self {
            Self::Focus => Actions::FOCUS,
            Self::Click => Actions::CLICK,
            Self::Increment => Actions::INCREMENT,
            Self::Decrement => Actions::DECREMENT,
            Self::SetNumber(_) | Self::SetText(_) => Actions::SET_VALUE,
            Self::ScrollUp => Actions::SCROLL_UP,
            Self::ScrollDown => Actions::SCROLL_DOWN,
            Self::ScrollLeft => Actions::SCROLL_LEFT,
            Self::ScrollRight => Actions::SCROLL_RIGHT,
            Self::ScrollIntoView => Actions::SCROLL_INTO_VIEW,
            Self::Expand => Actions::EXPAND,
            Self::Collapse => Actions::COLLAPSE,
        }
    }
}

/// a number within a range
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Number {
    pub value: f64,
    pub min: f64,
    pub max: f64,
}

impl Number {
    pub const fn new(value: f64, min: f64, max: f64) -> Self {
        Self { value, min, max }
    }
}

/// a node's checked or pressed condition
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Toggled {
    Off,
    On,
    Mixed,
}

/// what a node currently holds
#[derive(Clone, Copy, Debug)]
pub enum Value<'a> {
    Text(StrSource<'a>),
    Number(Number),
    Toggled(Toggled),
}

impl<'a> Value<'a> {
    pub fn text(text: impl Into<StrSource<'a>>) -> Self {
        Self::Text(text.into())
    }
}

/// what a node is, to assistive technology
///
/// text is copied into the tree when [`Ui::semantics`] is called while collection is on
#[derive(Clone, Copy, Debug, Default)]
pub struct Semantics<'a> {
    pub role: Role,
    /// the name assistive technology announces, empty text counts as none
    pub label: Option<StrSource<'a>>,
    pub value: Option<Value<'a>>,
    pub state: SemanticState,
    pub actions: Actions,
    /// whether the node takes keyboard focus
    pub focusable: bool,
}

impl<'a> Semantics<'a> {
    pub fn new(role: Role) -> Self {
        Self {
            role,
            ..Self::default()
        }
    }

    /// sets [`Self::label`]
    pub fn label(mut self, label: impl Into<StrSource<'a>>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// sets [`Self::value`]
    pub fn value(mut self, value: Value<'a>) -> Self {
        self.value = Some(value);
        self
    }

    /// sets [`Self::state`]
    pub fn state(mut self, state: SemanticState) -> Self {
        self.state = state;
        self
    }

    /// sets [`Self::actions`]
    pub fn actions(mut self, actions: Actions) -> Self {
        self.actions = actions;
        self
    }

    /// sets [`Self::focusable`]
    pub fn focusable(mut self, focusable: bool) -> Self {
        self.focusable = focusable;
        self
    }
}

/// a described node of the latest frame, see [`Tree::semantics`]
#[derive(Clone, Copy)]
pub struct SemanticNode<'a, T> {
    entry: &'a Entry<T>,
    text: &'a str,
}

impl<'a, T: Scalar> SemanticNode<'a, T> {
    pub fn id(&self) -> Id {
        self.entry.id
    }

    /// the nearest described ancestor, none for the root
    pub fn parent(&self) -> Option<Id> {
        self.entry.parent
    }

    /// the node's area in the latest layout
    pub fn bounds(&self) -> Rect<T> {
        self.entry.bounds
    }

    /// the area the layout clips the node to, the screen when nothing clips it
    pub fn clip(&self) -> Rect<T> {
        self.entry.clip
    }

    /// the part of the node that shows, none when it is clipped away entirely
    pub fn visible(&self) -> Option<Rect<T>> {
        self.entry.bounds.intersection(self.entry.clip)
    }

    pub fn role(&self) -> Role {
        self.entry.role
    }

    pub fn label(&self) -> Option<&'a str> {
        self.entry.label.map(|span| span.get(self.text))
    }

    pub fn value(&self) -> Option<Value<'a>> {
        self.entry.value.map(|value| match value {
            StoredValue::Text(span) => Value::Text(StrSource::Borrowed(span.get(self.text))),
            StoredValue::Number(number) => Value::Number(number),
            StoredValue::Toggled(toggled) => Value::Toggled(toggled),
        })
    }

    pub fn state(&self) -> SemanticState {
        self.entry.state
    }

    pub fn actions(&self) -> Actions {
        self.entry.actions
    }

    pub fn focusable(&self) -> bool {
        self.entry.focusable
    }
}

/// the described nodes of the latest frame and what changed since the frame before
///
/// valid after [`Tree::layout`]. nodes come in tree order, so a parent precedes its children
#[derive(Clone, Copy)]
pub struct SemanticTree<'a, T> {
    state: &'a SemanticsState<T>,
    focused: Option<Id>,
}

impl<'a, T: Scalar> SemanticTree<'a, T> {
    /// the root node, which every other node descends from
    pub fn root(&self) -> SemanticNode<'a, T> {
        self.node(0)
    }

    pub fn len(&self) -> usize {
        self.state.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.state.entries.is_empty()
    }

    pub fn nodes(&self) -> impl ExactSizeIterator<Item = SemanticNode<'a, T>> + use<'a, T> {
        let (state, entries) = (self.state, &self.state.entries);
        entries.iter().map(|entry| SemanticNode {
            entry,
            text: &state.text,
        })
    }

    pub fn get(&self, id: Id) -> Option<SemanticNode<'a, T>> {
        find(&self.state.index, &self.state.entries, id).map(|index| self.node(index))
    }

    /// the described children of `id` in order, empty for an unknown id
    pub fn children(&self, id: Id) -> impl Iterator<Item = SemanticNode<'a, T>> + use<'a, T> {
        let state = self.state;
        let (mut next, end) = find(&state.index, &state.entries, id).map_or((state.entries.len(), 0), |position| {
            (position + 1, state.entries[position].end)
        });
        core::iter::from_fn(move || {
            let entry = state.entries.get(next).filter(|entry| entry.node <= end)?;
            // the next child starts past this child's whole subtree
            next += 1;
            while state.entries.get(next).is_some_and(|after| after.node <= entry.end) {
                next += 1;
            }
            Some(SemanticNode {
                entry,
                text: &state.text,
            })
        })
    }

    /// the nodes added or altered since the previous frame, including parents whose children changed
    ///
    /// a child that only changed places is not itself reported, its parent is
    pub fn changed(&self) -> impl ExactSizeIterator<Item = SemanticNode<'a, T>> + use<'a, T> {
        let state = self.state;
        state.changed.iter().map(|&index| SemanticNode {
            entry: &state.entries[index as usize],
            text: &state.text,
        })
    }

    /// the nodes the previous frame described that this one does not
    pub fn removed(&self) -> &'a [Id] {
        &self.state.removed
    }

    /// the focused node, if it is described
    pub fn focused(&self) -> Option<Id> {
        self.focused.filter(|&id| self.get(id).is_some())
    }

    fn node(&self, index: usize) -> SemanticNode<'a, T> {
        SemanticNode {
            entry: &self.state.entries[index],
            text: &self.state.text,
        }
    }
}

//
// internals
//

#[derive(Clone, Copy)]
struct Span {
    start: u32,
    len: u32,
}

impl Span {
    fn get(self, text: &str) -> &str {
        &text[self.start as usize..(self.start + self.len) as usize]
    }
}

#[derive(Clone, Copy)]
enum StoredValue {
    Text(Span),
    Number(Number),
    Toggled(Toggled),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Change {
    None,
    Altered,
    Added,
}

#[derive(Clone, Copy)]
struct Entry<T> {
    id: Id,
    // the node in this build, which orders the entries
    node: u32,
    // the order described in this build, so a later description of a node wins
    order: u32,
    parent: Option<Id>,
    bounds: Rect<T>,
    role: Role,
    label: Option<Span>,
    value: Option<StoredValue>,
    state: SemanticState,
    actions: Actions,
    focusable: bool,
    change: Change,
    // the last node of this build's subtree, so descendants follow contiguously
    end: u32,
    // the described sibling before this one under its parent
    sibling: Option<Id>,
    // where the layout clips it, the screen when nothing does
    clip: Rect<T>,
}

/// the semantic tree of this and the previous frame
///
/// everything keeps its capacity across frames, so a frame allocates only while the tree grows
#[derive(Default)]
pub struct SemanticsState<T> {
    enabled: bool,
    entries: Vec<Entry<T>>,
    previous: Vec<Entry<T>>,
    text: String,
    previous_text: String,
    // entry positions by id slot, stale slots are told apart by checking the id
    index: Vec<u32>,
    previous_index: Vec<u32>,
    changed: Vec<u32>,
    removed: Vec<Id>,
    // open described ancestors while resolving parents
    stack: Vec<Open>,
    // whether entries need sorting into tree order
    unsorted: bool,
}

const MISSING: u32 = u32::MAX;

// a described ancestor whose subtree the scan is inside
struct Open {
    end: u32,
    id: Id,
    last_child: Option<Id>,
}

impl<T: Scalar> SemanticsState<T> {
    #[inline]
    pub fn enabled(&self) -> bool {
        self.enabled
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        if !enabled {
            *self = Self::default();
        }
        self.enabled = enabled;
    }

    pub fn tree(&self, focused: Option<Id>) -> Option<SemanticTree<'_, T>> {
        (self.enabled && !self.entries.is_empty()).then_some(SemanticTree { state: self, focused })
    }

    /// starts a frame whose root describes itself as a window
    pub fn begin(&mut self) {
        core::mem::swap(&mut self.entries, &mut self.previous);
        core::mem::swap(&mut self.text, &mut self.previous_text);
        core::mem::swap(&mut self.index, &mut self.previous_index);
        self.entries.clear();
        self.text.clear();
        self.unsorted = false;
        self.push(NodeId::new(0), Id::ROOT, Semantics::new(Role::Window));
    }

    #[inline(never)]
    pub fn push(&mut self, node: NodeId, id: Id, semantics: Semantics<'_>) {
        let label = semantics
            .label
            .map(|label| self.store(label))
            .filter(|span| span.len > 0);
        let value = semantics.value.map(|value| match value {
            Value::Text(text) => StoredValue::Text(self.store(text)),
            Value::Number(number) => StoredValue::Number(number),
            Value::Toggled(toggled) => StoredValue::Toggled(toggled),
        });
        let node = node.index() as u32;
        let entry = Entry {
            id,
            node,
            order: self.entries.len() as u32,
            parent: None,
            bounds: Rect::default(),
            role: semantics.role,
            label,
            value,
            state: semantics.state,
            actions: semantics.actions,
            focusable: semantics.focusable,
            change: Change::None,
            end: node,
            sibling: None,
            clip: Rect::default(),
        };
        match self.entries.last_mut() {
            Some(last) if last.node == node => *last = entry,
            Some(last) => {
                self.unsorted |= last.node > node;
                self.entries.push(entry);
            }
            None => self.entries.push(entry),
        }
    }

    fn store(&mut self, source: StrSource<'_>) -> Span {
        let start = self.text.len();
        match source {
            StrSource::Borrowed(text) => self.text.push_str(text),
            // writing to a string cannot fail, only a formatting impl that errors cuts the text short
            StrSource::Formatted(arguments) => _ = self.text.write_fmt(arguments),
        }
        Span {
            start: start as u32,
            len: (self.text.len() - start) as u32,
        }
    }

    /// attaches each entry to its described ancestor, takes bounds from the layout and diffs
    pub fn resolve(
        &mut self,
        nodes: &[StoredNode],
        placements: &[Rect<T>],
        clips: &[ResolvedClipId],
        resolved: &[ResolvedClip<T>],
        screen: Rect<T>,
    ) {
        if self.entries.is_empty() {
            return;
        }
        if self.unsorted {
            self.entries.sort_unstable_by_key(|entry| (entry.node, entry.order));
            self.entries.dedup_by(|later, earlier| {
                let same = later.node == earlier.node;
                if same {
                    *earlier = *later;
                }
                same
            });
        }
        self.stack.clear();
        for entry in &mut self.entries {
            while self.stack.last().is_some_and(|open| open.end < entry.node) {
                self.stack.pop();
            }
            let parent = self.stack.last_mut();
            entry.parent = parent.as_ref().map(|open| open.id);
            entry.sibling = parent.and_then(|open| open.last_child.replace(entry.id));
            entry.bounds = placements[entry.node as usize];
            entry.end = nodes[entry.node as usize].subtree_end;
            entry.clip = clips
                .get(entry.node as usize)
                .and_then(|clip| clip.index())
                .map_or(screen, |clip| resolved[clip].bounds);
            self.stack.push(Open {
                end: entry.end,
                id: entry.id,
                last_child: None,
            });
        }
        for (position, entry) in self.entries.iter().enumerate() {
            let slot = entry.id.slot as usize;
            if self.index.len() <= slot {
                self.index.resize(slot + 1, MISSING);
            }
            self.index[slot] = position as u32;
        }
        self.diff();
    }

    fn diff(&mut self) {
        self.changed.clear();
        self.removed.clear();
        for entry in &mut self.entries {
            entry.change = match find(&self.previous_index, &self.previous, entry.id) {
                None => Change::Added,
                Some(previous) if same(entry, &self.text, &self.previous[previous], &self.previous_text) => {
                    Change::None
                }
                Some(_) => Change::Altered,
            };
        }
        // a parent's children changed when one joined, left, moved in or out, or changed places
        for position in 0..self.entries.len() {
            let entry = self.entries[position];
            match find(&self.previous_index, &self.previous, entry.id).map(|previous| self.previous[previous]) {
                None => self.mark_id(entry.parent),
                Some(previous) if previous.parent != entry.parent => {
                    self.mark_id(entry.parent);
                    self.mark_id(previous.parent);
                }
                Some(previous) if previous.sibling != entry.sibling => self.mark_id(entry.parent),
                Some(_) => {}
            }
        }
        for position in 0..self.previous.len() {
            let previous = self.previous[position];
            if find(&self.index, &self.entries, previous.id).is_none() {
                self.removed.push(previous.id);
                self.mark_id(previous.parent);
            }
        }
        for (position, entry) in self.entries.iter().enumerate() {
            if entry.change != Change::None {
                self.changed.push(position as u32);
            }
        }
    }

    // marks the entry for `id` altered, if this frame still has it
    fn mark_id(&mut self, id: Option<Id>) {
        if let Some(position) = id.and_then(|id| find(&self.index, &self.entries, id)) {
            let entry = &mut self.entries[position];
            if entry.change == Change::None {
                entry.change = Change::Altered;
            }
        }
    }
}

fn find<T>(index: &[u32], entries: &[Entry<T>], id: Id) -> Option<usize> {
    let position = *index.get(id.slot as usize)? as usize;
    entries.get(position).filter(|entry| entry.id == id).map(|_| position)
}

fn same<T: Scalar>(entry: &Entry<T>, text: &str, other: &Entry<T>, other_text: &str) -> bool {
    entry.parent == other.parent
        && entry.bounds == other.bounds
        && entry.clip == other.clip
        && entry.role == other.role
        && entry.state == other.state
        && entry.actions == other.actions
        && entry.focusable == other.focusable
        && entry.label.map(|span| span.get(text)) == other.label.map(|span| span.get(other_text))
        && match (entry.value, other.value) {
            (None, None) => true,
            (Some(StoredValue::Text(a)), Some(StoredValue::Text(b))) => a.get(text) == b.get(other_text),
            (Some(StoredValue::Number(a)), Some(StoredValue::Number(b))) => a == b,
            (Some(StoredValue::Toggled(a)), Some(StoredValue::Toggled(b))) => a == b,
            _ => false,
        }
}
