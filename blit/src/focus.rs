//! keyboard focus order, scopes and groups
//!
//! nodes whose [`Semantics`] are focusable are the tab stops. [`Tree::build`] moves focus on
//! Tab, Shift+Tab and, inside a [`FocusGroup`], the arrow keys, once the interactions had the
//! chance to claim the key. this works while semantic collection is off

use alloc::vec::Vec;

use crate::*;

/// what a node does to focus around its subtree, see [`Ui::focus_scope`]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum FocusScope {
    /// Tab stays inside the subtree. focus moves in when the scope appears and returns to where it
    /// was when the scope disappears
    Trap,
}

/// arrow keys that move focus between the stops of a subtree, see [`Ui::focus_group`]
///
/// the group is a single Tab stop, which is the stop that holds focus or last held it. Home and
/// End jump to the first and last stop
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusGroup {
    /// left and right
    Horizontal,
    /// up and down
    Vertical,
    /// all four
    Both,
}

#[derive(Clone, Copy)]
struct Stop {
    node: u32,
    // the order described in this build, so a later description of a node wins
    seq: u32,
    id: Id,
    tab_index: i32,
    focusable: bool,
    // stands in for the focusable nodes of a skipped lazy subtree, see [`Lazy`]
    lazy: bool,
}

/// where an entry into a lazy subtree leads
pub enum LazyEntry {
    /// to this stop
    Focus(Id),
    /// to another skipped lazy subtree, which has to be built to look further
    Lazy(Id),
}

// a node with a scope or group and the last node of its subtree
#[derive(Clone, Copy)]
struct Span<K> {
    node: u32,
    seq: u32,
    end: u32,
    id: Id,
    kind: K,
}

impl<K> Span<K> {
    fn contains(&self, node: u32) -> bool {
        self.node <= node && node <= self.end
    }
}

struct Trap {
    id: Id,
    // what held focus when the scope appeared
    restore: Option<Id>,
    // what held focus inside the scope when it was last resolved
    held: Option<Id>,
}

/// focus order of the latest build, and what persists between builds
#[derive(Default)]
pub struct Navigation {
    stops: Vec<Stop>,
    tab_indices: Vec<(u32, i32)>,
    scopes: Vec<Span<FocusScope>>,
    groups: Vec<Span<FocusGroup>>,
    traps: Vec<Trap>,
    // the stop each group last held focus on
    remembered: Vec<(Id, Id)>,
    // the innermost open trap in the latest build, as node bounds
    active: Option<(u32, u32)>,
}

impl Navigation {
    pub fn begin(&mut self) {
        self.stops.clear();
        self.tab_indices.clear();
        self.scopes.clear();
        self.groups.clear();
    }

    /// records a node's description, which makes it a stop only if it is focusable
    pub fn stop(&mut self, node: NodeId, id: Id, focusable: bool) {
        self.stops.push(Stop {
            node: node.index() as u32,
            seq: self.stops.len() as u32,
            id,
            tab_index: 0,
            focusable,
            lazy: false,
        });
    }

    /// makes the skipped lazy node a Tab stop that stands in for what its subtree holds
    pub fn lazy_stop(&mut self, node: NodeId, id: Id) {
        self.stops.push(Stop {
            node: node.index() as u32,
            seq: self.stops.len() as u32,
            id,
            tab_index: 0,
            focusable: true,
            lazy: true,
        });
    }

    /// where focus goes when it enters the subtree of the lazy node `id`, `start..=end`, which was just built: its first
    /// (last) stop in Tab order, which is the one a Tab would reach first (last), else the stop after (before) the
    /// subtree
    pub fn enter(&self, id: Id, start: u32, end: u32, backward: bool) -> Option<LazyEntry> {
        let order = |stop: &Stop| Self::key(stop.tab_index, stop.node);
        let inside = self
            .candidates(None)
            .filter(|stop| start <= stop.node && stop.node <= end);
        let found = if backward {
            inside.max_by_key(|stop| order(stop))
        } else {
            inside.min_by_key(|stop| order(stop))
        };
        let (id, lazy) = match found {
            Some(stop) => (stop.id, stop.lazy),
            None => self.tab(Some(id), Some(if backward { start } else { end }), backward)?,
        };
        Some(if lazy {
            LazyEntry::Lazy(id)
        } else {
            LazyEntry::Focus(id)
        })
    }

    // positive indices first by index, then the rest in tree order
    fn key(tab_index: i32, node: u32) -> (u8, i32, u32) {
        if tab_index > 0 {
            (0, tab_index, node)
        } else {
            (1, 0, node)
        }
    }

    // the stops Tab can reach: not removed from the order, inside the open trap, one per group
    fn candidates(&self, focused: Option<Id>) -> impl Iterator<Item = &Stop> + Clone {
        let within = move |node: u32| self.active.is_none_or(|(start, end)| start <= node && node <= end);
        self.stops.iter().filter(move |stop| {
            stop.tab_index >= 0
                && within(stop.node)
                && self
                    .groups
                    .iter()
                    .all(|group| !group.contains(stop.node) || self.representative(group, focused) == Some(stop.id))
        })
    }

    pub fn tab_index(&mut self, node: NodeId, tab_index: i32) {
        self.tab_indices.push((node.index() as u32, tab_index));
    }

    pub fn scope(&mut self, node: NodeId, id: Id, scope: FocusScope) {
        self.scopes.push(Span {
            node: node.index() as u32,
            seq: self.scopes.len() as u32,
            end: 0,
            id,
            kind: scope,
        });
    }

    pub fn group(&mut self, node: NodeId, id: Id, group: FocusGroup) {
        self.groups.push(Span {
            node: node.index() as u32,
            seq: self.groups.len() as u32,
            end: 0,
            id,
            kind: group,
        });
    }

    /// orders what the build collected, opens and closes trap scopes and returns the focus they ask for
    ///
    /// `cleared` says the build asked to clear focus, which a closing scope does not undo.
    /// `node_of` finds the node of an id that is still built
    pub fn resolve(
        &mut self,
        nodes: &[StoredNode],
        focused: Option<Id>,
        cleared: bool,
        node_of: impl Fn(Id) -> Option<usize>,
    ) -> Option<Id> {
        let end = |node: u32| nodes[node as usize].subtree_end;
        // a node described twice keeps its later description
        self.stops.sort_unstable_by_key(|stop| (stop.node, stop.seq));
        self.stops.dedup_by(|later, earlier| {
            let same = later.node == earlier.node;
            if same {
                *earlier = *later;
            }
            same
        });
        self.stops.retain(|stop| stop.focusable);
        for &(node, tab_index) in &self.tab_indices {
            if let Ok(position) = self.stops.binary_search_by_key(&node, |stop| stop.node) {
                self.stops[position].tab_index = tab_index;
            }
        }
        fn spans<K: Copy>(spans: &mut Vec<Span<K>>, end: impl Fn(u32) -> u32) {
            spans.sort_unstable_by_key(|span| (span.node, span.seq));
            spans.dedup_by(|later, earlier| {
                let same = later.node == earlier.node;
                if same {
                    *earlier = *later;
                }
                same
            });
            for span in spans {
                span.end = end(span.node);
            }
        }
        spans(&mut self.scopes, end);
        spans(&mut self.groups, end);
        let mut request = focused;
        // a scope that closed hands focus back unless focus went somewhere that still exists
        let mut restore = None;
        // focus was inside a scope that closed, whether or not that node is still built (a fading popover)
        let mut left_held = false;
        let present = |scopes: &[Span<FocusScope>], id| scopes.iter().any(|scope| scope.id == id);
        for index in (0..self.traps.len()).rev() {
            if !present(&self.scopes, self.traps[index].id) {
                let trap = self.traps.remove(index);
                left_held |= trap.held.is_some() && trap.held == focused;
                restore = trap.restore;
            }
        }
        if let Some(restore) = restore
            && !cleared
            && (left_held || focused.is_none_or(|focused| node_of(focused).is_none()))
        {
            request = Some(restore);
        }
        for scope in &self.scopes {
            if self.traps.iter().any(|trap| trap.id == scope.id) {
                continue;
            }
            self.traps.push(Trap {
                id: scope.id,
                restore: request,
                held: None,
            });
            let inside = request
                .and_then(&node_of)
                .is_some_and(|node| scope.contains(node as u32));
            if !inside {
                let first = self.stops.iter().find(|stop| scope.contains(stop.node));
                // a trap with nothing to focus leaves nothing focused rather than something behind it
                request = first.map(|stop| stop.id);
            }
        }
        for trap in &mut self.traps {
            trap.held =
                self.scopes.iter().find(|scope| scope.id == trap.id).and_then(|scope| {
                    request.filter(|&id| node_of(id).is_some_and(|node| scope.contains(node as u32)))
                });
        }
        self.active = self
            .traps
            .last()
            .and_then(|trap| self.scopes.iter().find(|scope| scope.id == trap.id))
            .map(|scope| (scope.node, scope.end));
        for index in 0..self.groups.len() {
            let group = self.groups[index];
            if let Some(held) =
                request.filter(|&id| self.stops.iter().any(|stop| stop.id == id && group.contains(stop.node)))
            {
                match self.remembered.iter_mut().find(|(id, _)| *id == group.id) {
                    Some(entry) => entry.1 = held,
                    None => self.remembered.push((group.id, held)),
                }
            }
        }
        let groups = &self.groups;
        self.remembered
            .retain(|(group, _)| groups.iter().any(|candidate| candidate.id == *group));
        request
    }

    // the stops of `group`, in tree order
    fn members(&self, group: &Span<FocusGroup>) -> impl Iterator<Item = &Stop> {
        self.stops.iter().filter(|stop| group.contains(stop.node))
    }

    // the one stop of `group` that Tab reaches, the one holding focus or last holding it
    fn representative(&self, group: &Span<FocusGroup>, focused: Option<Id>) -> Option<Id> {
        let held = |id: Id| self.members(group).any(|stop| stop.id == id).then_some(id);
        focused
            .and_then(held)
            .or_else(|| {
                let (_, last) = self.remembered.iter().find(|(id, _)| *id == group.id)?;
                held(*last)
            })
            .or_else(|| self.members(group).next().map(|stop| stop.id))
    }

    /// the stop Tab moves to from `focused`, and whether it stands in for a skipped lazy subtree
    fn tab(&self, focused: Option<Id>, focused_node: Option<u32>, backward: bool) -> Option<(Id, bool)> {
        let within = |node: u32| self.active.is_none_or(|(start, end)| start <= node && node <= end);
        let focused_node = focused_node.filter(|&node| within(node));
        let current = focused_node.map(|node| {
            let tab_index = self
                .stops
                .iter()
                .find(|stop| Some(stop.id) == focused)
                .map_or(0, |stop| stop.tab_index);
            Self::key(tab_index, node)
        });
        let keyed = self
            .candidates(focused)
            .map(|stop| (Self::key(stop.tab_index, stop.node), (stop.id, stop.lazy)));
        let step = match (current, backward) {
            (Some(current), false) => keyed
                .clone()
                .filter(|(key, _)| *key > current)
                .min_by_key(|(key, _)| *key),
            (Some(current), true) => keyed
                .clone()
                .filter(|(key, _)| *key < current)
                .max_by_key(|(key, _)| *key),
            (None, _) => None,
        };
        step.or_else(|| {
            if backward {
                keyed.max_by_key(|(key, _)| *key)
            } else {
                keyed.min_by_key(|(key, _)| *key)
            }
        })
        .map(|(_, stop)| stop)
    }

    /// the stop an arrow key or Home or End moves to inside the group around `focused`
    fn arrow(&self, key: input::Key, focused: Id) -> Option<Id> {
        use input::Key::*;
        let stop = self.stops.iter().find(|stop| stop.id == focused)?;
        // the innermost group, which opens last
        let group = self.groups.iter().rev().find(|group| group.contains(stop.node))?;
        let (horizontal, vertical) = match group.kind {
            FocusGroup::Horizontal => (true, false),
            FocusGroup::Vertical => (false, true),
            FocusGroup::Both => (true, true),
        };
        let count = self.members(group).count();
        let position = self.members(group).position(|member| member.id == focused)?;
        let target = match key {
            ArrowRight if horizontal => (position + 1) % count,
            ArrowDown if vertical => (position + 1) % count,
            ArrowLeft if horizontal => (position + count - 1) % count,
            ArrowUp if vertical => (position + count - 1) % count,
            Home => 0,
            End => count - 1,
            _ => return None,
        };
        self.members(group).nth(target).map(|member| member.id)
    }
}

impl<C: Context> Tree<C> {
    // moves focus for an unclaimed key
    pub(crate) fn navigate(&mut self, input: &Input<C::Scalar>) {
        let Input::Key(KeyInput {
            key,
            modifiers,
            pressed: true,
            ..
        }) = *input
        else {
            return;
        };
        if modifiers.control() || modifiers.alt() || modifiers.super_key() {
            return;
        }
        let focused = self.interaction.focused;
        let target = match key {
            input::Key::Tab => {
                // a Tab while focus is still on its way into a skipped subtree goes on from there
                let from = self.lazy_enter.as_ref().map(|chain| chain.id).or(focused);
                let node = from.and_then(|id| self.slots.node(id)).map(|node| node.index() as u32);
                match self.navigation.tab(from, node, modifiers.shift()) {
                    // a skipped lazy subtree is built, and focus enters it once it is
                    Some((id, true)) => {
                        self.wake_lazy(id, modifiers.shift());
                        None
                    }
                    Some((id, false)) => {
                        self.lazy_enter = None;
                        Some(id)
                    }
                    None => None,
                }
            }
            _ if modifiers.shift() => None,
            key => focused.and_then(|focused| self.navigation.arrow(key, focused)),
        };
        if let Some(target) = target {
            self.interaction.focused = Some(target);
        }
    }
}
