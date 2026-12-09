//! plans how a dom mirror of the semantic tree follows the tree (rfc 0010)
//!
//! [`Mirror::update`] turns one frame's semantic diff into [`Op`]s for the dom, remembering what
//! the dom holds so that an unchanged node costs nothing. nothing here touches the browser, so
//! all of it runs and tests natively. the dom side is `mirror.rs`

use std::collections::{HashMap, HashSet};

use blit::{Action, Actions, Id, Number, Role, SemanticNode, SemanticState, SemanticTree, Toggled, Value};

/// the element kind of a node
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tag {
    Div,
    /// a real `<input>`, so password managers, autofill and native editing work
    Input {
        password: bool,
    },
    Textarea,
}

/// a change to make to the dom, in the order given
#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    Create {
        id: Id,
        key: u32,
        tag: Tag,
    },
    /// replaces the element by one of another tag, keeping its children and place
    Retag {
        id: Id,
        tag: Tag,
    },
    /// sets an attribute, or removes it for none
    Attr {
        id: Id,
        name: &'static str,
        value: Option<String>,
    },
    /// `[left, top, width, height]` in css pixels from the container's corner
    Rect {
        id: Id,
        rect: [f64; 4],
    },
    /// the text content of an element that is read as text, such as a label
    Text {
        id: Id,
        text: String,
    },
    /// the `value` of a text input
    Value {
        id: Id,
        value: String,
    },
    /// moves the element to `parent` (the container for none) before the element `before`, or last
    Place {
        id: Id,
        parent: Option<Id>,
        before: Option<Id>,
    },
    Remove {
        id: Id,
    },
    Focus {
        id: Id,
    },
    Blur {
        id: Id,
    },
}

type Attrs = Vec<(&'static str, String)>;

struct Known {
    key: u32,
    parent: Option<Id>,
    placed: bool,
    children: Vec<Id>,
    role: Role,
    tag: Tag,
    attrs: Attrs,
    hidden: bool,
    /// where the node is from the container's corner
    absolute: [f64; 4],
    /// where the element is, from its parent element's corner
    rect: Option<[f64; 4]>,
    text: Option<String>,
    value: Option<String>,
    actions: Actions,
    number: Option<Number>,
}

/// what the dom mirror holds, and which of its elements has focus
#[derive(Default)]
pub struct Mirror {
    nodes: HashMap<Id, Known>,
    keys: HashMap<u32, Id>,
    next_key: u32,
    /// css pixels per logical pixel the rects were planned with
    factor: f64,
    /// the focus blit had when last told, a change of it moves the dom focus
    blit_focus: Option<Id>,
    dom_focus: Option<Id>,
}

impl Mirror {
    /// forgets everything, the next update must carry the whole tree
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// the node an element's key names
    pub fn node(&self, key: u32) -> Option<Id> {
        self.keys.get(&key).copied()
    }

    /// appends the ops that bring the dom to this frame
    ///
    /// `factor` is css pixels per logical pixel
    pub fn update(&mut self, tree: &SemanticTree<'_, f32>, factor: f64, ops: &mut Vec<Op>) {
        // a new scale moves every rect, so every node is planned again
        let full = self.factor != factor;
        self.factor = factor;
        let focus = tree.focused();
        if full {
            self.plan(tree, || tree.nodes(), factor, focus, ops);
        } else {
            self.plan(tree, || tree.changed(), factor, focus, ops);
        }
        for &id in tree.removed() {
            if let Some(known) = self.nodes.remove(&id) {
                self.keys.remove(&known.key);
                if self.dom_focus == Some(id) {
                    self.dom_focus = None;
                }
                ops.push(Op::Remove { id });
            }
        }
        self.sync_focus(focus, ops);
    }

    fn plan<'a, I: Iterator<Item = SemanticNode<'a, f32>>>(
        &mut self,
        tree: &SemanticTree<'_, f32>,
        nodes: impl Fn() -> I,
        factor: f64,
        focus: Option<Id>,
        ops: &mut Vec<Op>,
    ) {
        let mut created = HashSet::new();
        let mut moved = Vec::new();
        for node in nodes() {
            let (new, away) = self.describe(&node, factor, focus, ops);
            if new {
                created.insert(node.id());
            }
            if away {
                moved.push(node.id());
            }
        }
        for node in nodes() {
            self.order(tree, node.id(), node.parent().is_none(), &created, ops);
        }
        // an element is placed from its parent's corner, so a parent that moved moves its children
        for node in nodes() {
            self.settle(node.id(), ops);
        }
        for id in moved {
            let children = self
                .nodes
                .get(&id)
                .map(|known| known.children.clone())
                .unwrap_or_default();
            for child in children {
                self.settle(child, ops);
            }
        }
    }

    /// the ops that make the element of `node` match it, whether it is new and whether it moved
    fn describe(
        &mut self,
        node: &SemanticNode<'_, f32>,
        factor: f64,
        focus: Option<Id>,
        ops: &mut Vec<Op>,
    ) -> (bool, bool) {
        let id = node.id();
        let desc = Desc::new(node, factor, focus == Some(id));
        let Some(known) = self.nodes.get_mut(&id) else {
            let key = self.next_key;
            self.next_key += 1;
            ops.push(Op::Create { id, key, tag: desc.tag });
            for &(name, ref value) in &desc.attrs {
                ops.push(Op::Attr {
                    id,
                    name,
                    value: Some(value.clone()),
                });
            }
            if let Some(text) = &desc.text {
                ops.push(Op::Text { id, text: text.clone() });
            }
            if let Some(value) = &desc.value {
                ops.push(Op::Value {
                    id,
                    value: value.clone(),
                });
            }
            self.keys.insert(key, id);
            self.nodes.insert(
                id,
                Known {
                    key,
                    parent: None,
                    placed: false,
                    children: Vec::new(),
                    role: node.role(),
                    tag: desc.tag,
                    attrs: desc.attrs,
                    hidden: desc.hidden,
                    absolute: desc.rect,
                    rect: None,
                    text: desc.text,
                    value: desc.value,
                    actions: node.actions(),
                    number: desc.number,
                },
            );
            return (true, false);
        };
        let focused = self.dom_focus == Some(id);
        let mut orphans = Vec::new();
        if known.tag != desc.tag {
            known.tag = desc.tag;
            // the new element has none of what the old one was given
            known.attrs.clear();
            known.rect = None;
            known.text = None;
            known.value = None;
            ops.push(Op::Retag { id, tag: desc.tag });
            if desc.tag == Tag::Div {
                // the children of an input had no place, they get one now
                known.children.clear();
            } else {
                // the children stay with the element that goes, the new one cannot hold them
                orphans = known.children.clone();
            }
            // the old element held the focus, the new one has none
            if focused {
                ops.push(Op::Focus { id });
            }
        }
        for &(name, ref value) in &desc.attrs {
            if known.attrs.iter().find(|(known, _)| *known == name).map(|(_, old)| old) != Some(value) {
                ops.push(Op::Attr {
                    id,
                    name,
                    value: Some(value.clone()),
                });
            }
        }
        for &(name, _) in &known.attrs {
            if !desc.attrs.iter().any(|(new, _)| *new == name) {
                ops.push(Op::Attr { id, name, value: None });
                // inert dropped the focus of the element, blit still has it there
                if name == "inert" && focus == Some(id) {
                    ops.push(Op::Focus { id });
                    self.dom_focus = Some(id);
                }
            }
        }
        if desc.text != known.text {
            ops.push(Op::Text {
                id,
                text: desc.text.clone().unwrap_or_default(),
            });
        }
        if desc.value != known.value {
            ops.push(Op::Value {
                id,
                value: desc.value.clone().unwrap_or_default(),
            });
        }
        known.role = node.role();
        known.attrs = desc.attrs;
        known.hidden = desc.hidden;
        let away = known.absolute != desc.rect;
        known.absolute = desc.rect;
        known.text = desc.text;
        known.value = desc.value;
        known.actions = node.actions();
        known.number = desc.number;
        for child in orphans {
            if let Some(held) = self.nodes.get_mut(&child) {
                held.placed = false;
                held.parent = None;
            }
        }
        (false, away)
    }

    /// emits the rect of a node's element when it differs from the one it has
    fn settle(&mut self, id: Id, ops: &mut Vec<Op>) {
        let Some(known) = self.nodes.get(&id) else { return };
        let origin = known
            .parent
            .and_then(|parent| self.nodes.get(&parent))
            .map_or([0.0; 4], |parent| parent.absolute);
        let round = |value: f64| (value * 100.0).round() / 100.0;
        let [x, y, width, height] = known.absolute;
        let rect = [round(x - origin[0]), round(y - origin[1]), width, height];
        if known.rect != Some(rect) {
            ops.push(Op::Rect { id, rect });
            self.nodes.get_mut(&id).expect("just found").rect = Some(rect);
        }
    }

    /// places the children of `id`, moving only those that are not where the order needs them
    ///
    /// the dom is filled from the last child backwards with `insertBefore`, so a child that keeps
    /// its next sibling and was already placed can stay
    fn order(&mut self, tree: &SemanticTree<'_, f32>, id: Id, root: bool, created: &HashSet<Id>, ops: &mut Vec<Op>) {
        if root
            && let Some(known) = self.nodes.get_mut(&id)
            && !known.placed
        {
            known.placed = true;
            ops.push(Op::Place {
                id,
                parent: None,
                before: None,
            });
        }
        let children: Vec<Id> = tree.children(id).map(|child| child.id()).collect();
        let Some(known) = self.nodes.get_mut(&id) else { return };
        if known.children == children {
            return;
        }
        // an input is a void element, its children have no place in the dom
        let holds = known.tag == Tag::Div;
        let old = std::mem::replace(&mut known.children, children.clone());
        if !holds {
            return;
        }
        let position: HashMap<Id, usize> = old.iter().enumerate().map(|(index, &child)| (child, index)).collect();
        for (index, &child) in children.iter().enumerate().rev() {
            let next = children.get(index + 1).copied();
            let Some(held) = self.nodes.get_mut(&child) else {
                continue;
            };
            let stays = held.placed
                && held.parent == Some(id)
                && !created.contains(&child)
                && position.get(&child).is_some_and(|&at| {
                    let was = old.get(at + 1).copied();
                    // the last child keeps its place when what follows it is new, which is appended after it
                    was == next || (was.is_none() && next.is_some_and(|next| created.contains(&next)))
                });
            if !stays {
                ops.push(Op::Place {
                    id: child,
                    parent: Some(id),
                    before: next,
                });
            }
            held.parent = Some(id);
            held.placed = true;
        }
    }

    /// moves the dom focus when blit's focus moved, never because the dom focus differs
    fn sync_focus(&mut self, focus: Option<Id>, ops: &mut Vec<Op>) {
        if focus == self.blit_focus {
            return;
        }
        let previous = std::mem::replace(&mut self.blit_focus, focus);
        // the node that had the focus is out of reach again when it is clipped
        if let Some(known) = previous.and_then(|id| self.nodes.get_mut(&id))
            && known.hidden
            && !known.attrs.iter().any(|(name, _)| *name == "inert")
        {
            known.attrs.push(("inert", String::new()));
            ops.push(Op::Attr {
                id: previous.expect("it has a node"),
                name: "inert",
                value: Some(String::new()),
            });
        }
        match focus {
            Some(id) if self.dom_focus != Some(id) => {
                if !self.nodes.contains_key(&id) {
                    return;
                }
                self.dom_focus = Some(id);
                ops.push(Op::Focus { id });
            }
            Some(_) => {}
            None => {
                if let Some(id) = self.dom_focus.take() {
                    ops.push(Op::Blur { id });
                }
            }
        }
    }

    /// the dom focused `id`, returns the action that makes blit follow
    pub fn focused(&mut self, id: Id) -> Option<Action> {
        let known = self.nodes.get(&id)?;
        self.dom_focus = Some(id);
        // blit already has the focus when it is what moved the dom's
        if self.blit_focus == Some(id) || !known.actions.contains(Actions::FOCUS) {
            return None;
        }
        self.blit_focus = Some(id);
        Some(Action::Focus)
    }

    /// the dom focus left `id`, blit keeps its own
    pub fn blurred(&mut self, id: Id) {
        if self.dom_focus == Some(id) {
            self.dom_focus = None;
        }
    }

    /// a `click` on the element, which assistive technology sends to activate it
    pub fn click(&self, id: Id) -> Option<Action> {
        self.nodes
            .get(&id)?
            .actions
            .contains(Actions::CLICK)
            .then_some(Action::Click)
    }

    /// an `input` event of a text element
    pub fn input(&self, id: Id, value: String) -> Option<Action> {
        let known = self.nodes.get(&id)?;
        (known.tag != Tag::Div && known.actions.contains(Actions::SET_VALUE)).then_some(Action::SetText(value))
    }

    /// whether the element is a one line text input, where enter is not an edit
    pub fn single_line(&self, id: Id) -> bool {
        self.nodes
            .get(&id)
            .is_some_and(|known| matches!(known.tag, Tag::Input { .. }))
    }

    /// whether blit's focus is on a node that has a real input, which then takes the keyboard
    pub fn focus_is_input(&self) -> bool {
        // the dom has to hold it too, or no input is there to take the keys
        self.blit_focus.is_some()
            && self.blit_focus == self.dom_focus
            && self
                .blit_focus
                .and_then(|id| self.nodes.get(&id))
                .is_some_and(|known| known.tag != Tag::Div)
    }

    /// what a key pressed on the element does, which the browser would otherwise leave to the
    /// ARIA widget pattern: enter and space press, arrows step a slider
    pub fn key(&self, id: Id, key: &str) -> Option<Action> {
        let known = self.nodes.get(&id)?;
        let has = |action: Actions| known.actions.contains(action);
        if known.tag != Tag::Div {
            // editing stays with the browser, enter on a line is what a form submits
            return (matches!(known.tag, Tag::Input { .. }) && key == "Enter" && has(Actions::CLICK))
                .then_some(Action::Click);
        }
        match key {
            "Enter" | " " if has(Actions::CLICK) => Some(Action::Click),
            "ArrowRight" | "ArrowUp" if known.number.is_some() && has(Actions::INCREMENT) => Some(Action::Increment),
            "ArrowLeft" | "ArrowDown" if known.number.is_some() && has(Actions::DECREMENT) => Some(Action::Decrement),
            "Home" | "End" if has(Actions::SET_VALUE) => {
                let number = known.number?;
                Some(Action::SetNumber(if key == "Home" { number.min } else { number.max }))
            }
            _ => None,
        }
    }
}

/// what a node looks like in the dom
struct Desc {
    tag: Tag,
    attrs: Attrs,
    hidden: bool,
    rect: [f64; 4],
    text: Option<String>,
    value: Option<String>,
    number: Option<Number>,
}

impl Desc {
    fn new(node: &SemanticNode<'_, f32>, factor: f64, focused: bool) -> Self {
        let (role, state) = (node.role(), node.state());
        let tag = match role {
            Role::TextInput if state.contains(SemanticState::MULTILINE) => Tag::Textarea,
            Role::TextInput => Tag::Input {
                password: state.contains(SemanticState::PASSWORD),
            },
            _ => Tag::Div,
        };
        let label = node.label().filter(|label| !label.is_empty());
        let value = node.value();
        let number = match value {
            Some(Value::Number(number)) => Some(number),
            _ => None,
        };
        let toggled = match value {
            Some(Value::Toggled(toggled)) => Some(toggled),
            _ if state.contains(SemanticState::MIXED) => Some(Toggled::Mixed),
            _ if state.contains(SemanticState::CHECKED) => Some(Toggled::On),
            _ => None,
        };
        let mut attrs = Attrs::new();
        let mut set = |name: &'static str, value: &str| attrs.push((name, value.to_owned()));
        if tag == Tag::Div
            && let Some(name) = aria_role(role, number.is_some(), node.focusable())
        {
            set("role", name);
        }
        if role == Role::Heading {
            set("aria-level", "2");
        }
        let read_as_text = matches!(role, Role::Label | Role::Heading | Role::Tooltip);
        if !read_as_text && let Some(label) = label {
            set("aria-label", label);
        }
        match (role, toggled) {
            (Role::CheckBox | Role::RadioButton | Role::Switch, toggled) => set("aria-checked", toggle(toggled)),
            (Role::Button, Some(toggled)) => set("aria-pressed", toggle(Some(toggled))),
            _ => {}
        }
        let can_expand = node.actions().contains(Actions::EXPAND) || node.actions().contains(Actions::COLLAPSE);
        if state.contains(SemanticState::EXPANDED) {
            set("aria-expanded", "true");
        } else if can_expand {
            set("aria-expanded", "false");
        }
        if state.contains(SemanticState::SELECTED) {
            set("aria-selected", "true");
        } else if role == Role::Tab {
            set("aria-selected", "false");
        }
        if let Some(number) = number
            && matches!(
                role,
                Role::Slider | Role::Splitter | Role::Scrollbar | Role::ProgressBar
            )
        {
            set("aria-valuenow", &number.value.to_string());
            set("aria-valuemin", &number.min.to_string());
            set("aria-valuemax", &number.max.to_string());
        }
        for (flag, name) in [
            (SemanticState::DISABLED, "aria-disabled"),
            (SemanticState::REQUIRED, "aria-required"),
            (SemanticState::READ_ONLY, "aria-readonly"),
            (SemanticState::MODAL, "aria-modal"),
        ] {
            if state.contains(flag) {
                set(name, "true");
            }
        }
        if state.contains(SemanticState::HORIZONTAL) {
            set("aria-orientation", "horizontal");
        } else if state.contains(SemanticState::VERTICAL) {
            set("aria-orientation", "vertical");
        }
        if matches!(tag, Tag::Input { password: true }) {
            set("autocomplete", "current-password");
        }
        let visible = node.visible();
        // the focused node stays reachable, whatever happens to its area
        let hide = visible.is_none() && !focused;
        // blit's focus is the one that matters, so only nodes that can take it are in the tab order
        if node.focusable() && !hide {
            set("tabindex", "0");
        } else if tag != Tag::Div {
            set("tabindex", "-1");
        }
        // a clipped node and everything in it is out of reach, which `inert` says for the whole subtree
        if hide {
            set("inert", "");
        }
        let area = visible.unwrap_or_else(|| node.bounds());
        let round = |value: f32| (f64::from(value) * factor * 100.0).round() / 100.0;
        let rect = [round(area.x), round(area.y), round(area.width), round(area.height)];
        let text = match (read_as_text, value) {
            (true, _) if label.is_some() => label.map(str::to_owned),
            (true, Some(Value::Text(text))) => Some(text.to_string()),
            _ => None,
        };
        let value = match (tag, value) {
            (Tag::Div, _) => None,
            (_, Some(Value::Text(text))) => Some(text.to_string()),
            _ => None,
        };
        Self {
            tag,
            attrs,
            hidden: visible.is_none(),
            rect,
            text,
            value,
            number,
        }
    }
}

fn toggle(toggled: Option<Toggled>) -> &'static str {
    match toggled {
        Some(Toggled::On) => "true",
        Some(Toggled::Mixed) => "mixed",
        Some(Toggled::Off) | None => "false",
    }
}

/// the ARIA role of a node's element, none where the element's own meaning is right
fn aria_role(role: Role, numeric: bool, focusable: bool) -> Option<&'static str> {
    Some(match role {
        // these require a value that a node without one cannot give, a group is what it still is
        Role::Slider | Role::Scrollbar if !numeric => "group",
        Role::Splitter if !numeric && focusable => "group",
        Role::Window => return None,
        Role::Group | Role::ScrollArea => "group",
        Role::Button => "button",
        Role::CheckBox => "checkbox",
        Role::RadioButton => "radio",
        Role::Switch => "switch",
        Role::TextInput => "textbox",
        Role::Slider => "slider",
        Role::Splitter | Role::Separator => "separator",
        Role::Label => return None,
        Role::Heading => "heading",
        Role::Image => "img",
        Role::Link => "link",
        Role::List => "list",
        Role::ListItem => "listitem",
        Role::Scrollbar => "scrollbar",
        Role::Dialog => "dialog",
        Role::Menu => "menu",
        Role::MenuItem => "menuitem",
        Role::Tab => "tab",
        Role::TabList => "tablist",
        Role::TabPanel => "tabpanel",
        Role::ProgressBar => "progressbar",
        Role::Tooltip => "tooltip",
        _ => "group",
    })
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use blit::{FrameInfo, Scope, Semantics, Size, Tree, Ui, input::Input};
    use blit_widget::layout::flex;

    use super::*;

    struct Cx;

    impl blit::Context for Cx {
        type Scalar = f32;
    }

    type Test<'a> = Ui<'a, Cx>;

    #[derive(Clone, Copy)]
    struct Probe;

    impl blit::Interact<Cx> for Probe {
        type State = ();
        type Response = ();

        fn update(&self, _: &mut (), _: &mut blit::InteractCx<'_, f32>) {}
    }

    /// what a row of the test ui describes itself as
    #[derive(Clone, Debug)]
    struct Row {
        key: u32,
        role: Role,
        label: String,
        state: SemanticState,
        value: Option<Number>,
        focus: bool,
        blur: bool,
    }

    fn row(key: u32, role: Role, label: &str) -> Row {
        Row {
            key,
            role,
            label: label.into(),
            state: SemanticState::NONE,
            value: None,
            focus: false,
            blur: false,
        }
    }

    fn build(rows: &[Row]) -> impl FnMut(Test<'_>) + '_ {
        move |mut ui| {
            if let Some(row) = rows.iter().find(|row| row.focus) {
                let target = ui.resolve(Scope::ROOT, row.key);
                ui.node(target).focus();
            }
            if rows.iter().any(|row| row.blur) {
                ui.clear_focus();
            }
            let mut column = ui.layout(flex::column());
            for row in rows {
                let mut node = column
                    .child()
                    .key(Scope::ROOT, row.key)
                    .item(flex::item().width(100.0).height(10.0))
                    .ui();
                let mut semantics = Semantics::new(row.role)
                    .label(row.label.as_str())
                    .state(row.state)
                    .actions(Actions::CLICK | Actions::FOCUS | Actions::SET_VALUE | Actions::INCREMENT)
                    .focusable(true);
                if let Some(number) = row.value {
                    semantics = semantics.value(Value::Number(number));
                }
                node.semantics(semantics);
                node.interact(Probe);
            }
        }
    }

    fn frame(tree: &mut Tree<Cx>, rows: &[Row]) {
        let info = FrameInfo::new(Size::new(100.0, 10_000.0));
        tree.build(&mut Cx, info, Duration::ZERO, Input::None, build(rows));
        tree.layout(&mut Cx);
    }

    fn start(rows: &[Row]) -> (Tree<Cx>, Mirror, Vec<Op>) {
        let mut tree = Tree::default();
        tree.set_semantics(true);
        frame(&mut tree, rows);
        let mut mirror = Mirror::default();
        let mut ops = Vec::new();
        mirror.update(&tree.semantics().unwrap(), 1.0, &mut ops);
        (tree, mirror, ops)
    }

    fn next(tree: &mut Tree<Cx>, mirror: &mut Mirror, rows: &[Row]) -> Vec<Op> {
        frame(tree, rows);
        let mut ops = Vec::new();
        mirror.update(&tree.semantics().unwrap(), 1.0, &mut ops);
        ops
    }

    fn id_of(tree: &Tree<Cx>, label: &str) -> Id {
        tree.semantics()
            .unwrap()
            .nodes()
            .find(|node| node.label() == Some(label))
            .unwrap()
            .id()
    }

    fn attr(ops: &[Op], label: &str, name: &str) -> Option<String> {
        // the id of the element with this label is found through its aria-label op
        let id = ops
            .iter()
            .find_map(|op| match op {
                Op::Attr {
                    id,
                    name: "aria-label",
                    value,
                } if value.as_deref() == Some(label) => Some(*id),
                Op::Text { id, text } if text == label => Some(*id),
                _ => None,
            })
            .unwrap();
        ops.iter().find_map(|op| match op {
            Op::Attr {
                id: other,
                name: found,
                value,
            } if *other == id && *found == name => Some(value.clone()),
            _ => None,
        })?
    }

    #[test]
    fn roles_and_states_become_aria() {
        let mut slider = row(3, Role::Slider, "volume");
        slider.value = Some(Number::new(3.0, 0.0, 10.0));
        let mut checked = row(2, Role::CheckBox, "agree");
        checked.state = SemanticState::CHECKED | SemanticState::DISABLED;
        let rows = [row(1, Role::Button, "save"), checked, slider];
        let (_, _, ops) = start(&rows);
        assert_eq!(attr(&ops, "save", "role").as_deref(), Some("button"));
        assert_eq!(attr(&ops, "save", "tabindex").as_deref(), Some("0"));
        assert_eq!(attr(&ops, "agree", "role").as_deref(), Some("checkbox"));
        assert_eq!(attr(&ops, "agree", "aria-checked").as_deref(), Some("true"));
        assert_eq!(attr(&ops, "agree", "aria-disabled").as_deref(), Some("true"));
        assert_eq!(attr(&ops, "volume", "aria-valuenow").as_deref(), Some("3"));
        assert_eq!(attr(&ops, "volume", "aria-valuemin").as_deref(), Some("0"));
        assert_eq!(attr(&ops, "volume", "aria-valuemax").as_deref(), Some("10"));
        assert_eq!(attr(&ops, "save", "aria-checked"), None);
    }

    #[test]
    fn labels_are_text_and_inputs_are_real() {
        let mut password = row(2, Role::TextInput, "password");
        password.state = SemanticState::PASSWORD;
        let mut notes = row(3, Role::TextInput, "notes");
        notes.state = SemanticState::MULTILINE;
        let rows = [row(1, Role::Label, "hello"), password, notes];
        let (_, _, ops) = start(&rows);
        assert!(
            ops.iter()
                .any(|op| matches!(op, Op::Text { text, .. } if text == "hello"))
        );
        assert!(
            !ops.iter()
                .any(|op| matches!(op, Op::Attr { value: Some(v), name: "aria-label", .. } if v == "hello"))
        );
        let tags: Vec<Tag> = ops
            .iter()
            .filter_map(|op| match op {
                Op::Create { tag, .. } => Some(*tag),
                _ => None,
            })
            .collect();
        assert_eq!(tags, [Tag::Div, Tag::Div, Tag::Input { password: true }, Tag::Textarea]);
        assert_eq!(
            attr(&ops, "password", "autocomplete").as_deref(),
            Some("current-password")
        );
        assert_eq!(attr(&ops, "password", "role"), None);
    }

    #[test]
    fn first_frame_creates_everything_then_nothing() {
        let rows = [row(1, Role::Button, "a"), row(2, Role::Button, "b")];
        let (mut tree, mut mirror, ops) = start(&rows);
        let creates = ops.iter().filter(|op| matches!(op, Op::Create { .. })).count();
        assert_eq!(creates, 3);
        // the root goes into the container and each button into the root
        assert_eq!(ops.iter().filter(|op| matches!(op, Op::Place { .. })).count(), 3);
        assert_eq!(next(&mut tree, &mut mirror, &rows), []);
    }

    #[test]
    fn a_change_touches_only_what_changed() {
        let mut rows = vec![row(1, Role::Button, "a"), row(2, Role::Button, "b")];
        let (mut tree, mut mirror, _) = start(&rows);
        let b = id_of(&tree, "b");
        rows[1].label = "c".into();
        assert_eq!(
            next(&mut tree, &mut mirror, &rows),
            [Op::Attr {
                id: b,
                name: "aria-label",
                value: Some("c".into())
            }]
        );
        rows[1].role = Role::Link;
        assert_eq!(
            next(&mut tree, &mut mirror, &rows),
            [Op::Attr {
                id: b,
                name: "role",
                value: Some("link".into())
            }]
        );
        rows[1].state = SemanticState::EXPANDED;
        let ops = next(&mut tree, &mut mirror, &rows);
        assert_eq!(
            ops,
            [Op::Attr {
                id: b,
                name: "aria-expanded",
                value: Some("true".into())
            }]
        );
        rows[1].state = SemanticState::NONE;
        let ops = next(&mut tree, &mut mirror, &rows);
        assert_eq!(
            ops,
            [Op::Attr {
                id: b,
                name: "aria-expanded",
                value: None
            }]
        );
    }

    #[test]
    fn moving_a_node_moves_its_rect() {
        let mut rows = vec![row(1, Role::Button, "a"), row(2, Role::Button, "b")];
        let (mut tree, mut mirror, _) = start(&rows);
        let b = id_of(&tree, "b");
        rows.remove(0);
        let ops = next(&mut tree, &mut mirror, &rows);
        assert!(ops.contains(&Op::Rect {
            id: b,
            rect: [0.0, 0.0, 100.0, 10.0]
        }));
        assert!(ops.iter().any(|op| matches!(op, Op::Remove { .. })));
    }

    #[test]
    fn appending_a_row_costs_one_row() {
        let mut rows: Vec<Row> = (0..50)
            .map(|key| row(key, Role::ListItem, &format!("row {key}")))
            .collect();
        let (mut tree, mut mirror, _) = start(&rows);
        rows.push(row(50, Role::ListItem, "row 50"));
        let ops = next(&mut tree, &mut mirror, &rows);
        let new = id_of(&tree, "row 50");
        assert!(ops.iter().all(|op| match op {
            Op::Create { id, .. } | Op::Attr { id, .. } | Op::Rect { id, .. } | Op::Place { id, .. } => *id == new,
            _ => false,
        }));
        assert!(ops.contains(&Op::Place {
            id: new,
            parent: Some(tree.semantics().unwrap().root().id()),
            before: None
        }));
    }

    /// applies ops to a model of the dom and compares it with the tree
    #[derive(Default)]
    struct Dom {
        children: HashMap<Option<Id>, Vec<Id>>,
        parents: HashMap<Id, Option<Id>>,
    }

    impl Dom {
        fn apply(&mut self, ops: &[Op]) {
            for op in ops {
                match *op {
                    Op::Place { id, parent, before } => {
                        self.detach(id);
                        let list = self.children.entry(parent).or_default();
                        let at = before.and_then(|before| list.iter().position(|&other| other == before));
                        list.insert(at.unwrap_or(list.len()), id);
                        self.parents.insert(id, parent);
                    }
                    Op::Remove { id } => self.detach(id),
                    _ => {}
                }
            }
        }

        fn detach(&mut self, id: Id) {
            if let Some(parent) = self.parents.remove(&id) {
                self.children.get_mut(&parent).unwrap().retain(|&other| other != id);
            }
        }
    }

    fn assert_matches(dom: &Dom, tree: &Tree<Cx>) {
        let semantics = tree.semantics().unwrap();
        for node in semantics.nodes() {
            let want: Vec<Id> = semantics.children(node.id()).map(|child| child.id()).collect();
            let got = dom.children.get(&Some(node.id())).cloned().unwrap_or_default();
            assert_eq!(got, want, "children of {:?}", node.label());
        }
        assert_eq!(dom.children.get(&None).map(Vec::len), Some(1));
    }

    #[test]
    fn random_edits_keep_the_dom_in_order() {
        let mut seed = 0x2545_f491_4f6c_dd1d_u64;
        let mut random = move |bound: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % bound as u64) as usize
        };
        let mut rows: Vec<Row> = (0..12)
            .map(|key| row(key, Role::ListItem, &format!("r{key}")))
            .collect();
        let (mut tree, mut mirror, ops) = start(&rows);
        let mut dom = Dom::default();
        dom.apply(&ops);
        assert_matches(&dom, &tree);
        let mut fresh = 100;
        for _ in 0..300 {
            for _ in 0..=random(3) {
                match random(4) {
                    0 if rows.len() > 1 => drop(rows.remove(random(rows.len()))),
                    1 => {
                        fresh += 1;
                        rows.insert(random(rows.len() + 1), row(fresh, Role::ListItem, &format!("r{fresh}")));
                    }
                    2 if rows.len() > 1 => {
                        let moved = rows.remove(random(rows.len()));
                        rows.insert(random(rows.len() + 1), moved);
                    }
                    _ => {
                        let at = random(rows.len());
                        rows[at].label.push('x');
                    }
                }
            }
            let ops = next(&mut tree, &mut mirror, &rows);
            dom.apply(&ops);
            assert_matches(&dom, &tree);
        }
    }

    #[test]
    fn focus_follows_blit_once() {
        let mut rows = vec![row(1, Role::Button, "a"), row(2, Role::Button, "b")];
        let (mut tree, mut mirror, _) = start(&rows);
        let (a, b) = (id_of(&tree, "a"), id_of(&tree, "b"));
        rows[0].focus = true;
        frame(&mut tree, &rows);
        assert_eq!(next(&mut tree, &mut mirror, &rows), [Op::Focus { id: a }]);
        // still focused, nothing to say
        assert_eq!(next(&mut tree, &mut mirror, &rows), []);
        // the dom moved focus by itself, blit follows and there is no echo
        assert_eq!(mirror.focused(b), Some(Action::Focus));
        rows[0].focus = false;
        rows[1].focus = true;
        frame(&mut tree, &rows);
        assert_eq!(next(&mut tree, &mut mirror, &rows), []);
        // a dom focus for what blit already focuses asks for nothing
        assert_eq!(mirror.focused(b), None);
        // blit lost its focus: the dom lets go too
        rows[1].focus = false;
        rows[1].blur = true;
        frame(&mut tree, &rows);
        assert_eq!(next(&mut tree, &mut mirror, &rows), [Op::Blur { id: b }]);
    }

    #[test]
    fn a_focused_text_node_takes_the_dom_focus() {
        let mut rows = vec![row(1, Role::TextInput, "name")];
        let (mut tree, mut mirror, _) = start(&rows);
        rows[0].focus = true;
        frame(&mut tree, &rows);
        let id = id_of(&tree, "name");
        assert_eq!(next(&mut tree, &mut mirror, &rows), [Op::Focus { id }]);
        assert!(mirror.focus_is_input());
        assert!(mirror.single_line(id));
    }

    #[test]
    fn a_retag_keeps_the_focus() {
        let mut rows = vec![row(1, Role::TextInput, "name")];
        let (mut tree, mut mirror, _) = start(&rows);
        rows[0].focus = true;
        frame(&mut tree, &rows);
        next(&mut tree, &mut mirror, &rows);
        let id = id_of(&tree, "name");
        rows[0].state = SemanticState::PASSWORD;
        let ops = next(&mut tree, &mut mirror, &rows);
        let retag = ops.iter().position(|op| matches!(op, Op::Retag { .. })).unwrap();
        assert_eq!(ops[retag + 1], Op::Focus { id });
    }

    #[test]
    fn a_slider_without_a_number_is_a_group() {
        let rows = [row(1, Role::Slider, "volume")];
        let (_, _, ops) = start(&rows);
        assert_eq!(attr(&ops, "volume", "role").as_deref(), Some("group"));
        assert_eq!(attr(&ops, "volume", "aria-valuenow"), None);
    }

    #[test]
    fn rects_are_from_the_parent_element() {
        let (mut tree, mut mirror) = (Tree::<Cx>::default(), Mirror::default());
        tree.set_semantics(true);
        let nested = |shift: f32| {
            move |ui: Test<'_>| {
                let mut root = ui.layout(flex::column()).pad(20.0 + shift);
                let mut group = root
                    .child()
                    .key(Scope::ROOT, 1u32)
                    .item(flex::item().height(60.0))
                    .layout(flex::column())
                    .pad(5.0);
                group.semantics(Semantics::new(Role::Group).label("group"));
                let mut button = group
                    .child()
                    .key(Scope::ROOT, 2u32)
                    .item(flex::item().height(10.0))
                    .ui();
                button.semantics(Semantics::new(Role::Button).label("button"));
            }
        };
        let rects = |ops: &[Op]| -> Vec<(Id, [f64; 4])> {
            ops.iter()
                .filter_map(|op| match op {
                    Op::Rect { id, rect } => Some((*id, *rect)),
                    _ => None,
                })
                .collect()
        };
        let run = |tree: &mut Tree<Cx>, mirror: &mut Mirror, build: &mut dyn FnMut(Test<'_>)| {
            let info = FrameInfo::new(Size::new(200.0, 200.0));
            tree.build(&mut Cx, info, Duration::ZERO, Input::None, build);
            tree.layout(&mut Cx);
            let mut ops = Vec::new();
            mirror.update(&tree.semantics().unwrap(), 1.0, &mut ops);
            ops
        };
        let ops = run(&mut tree, &mut mirror, &mut nested(0.0));
        let (group, button) = (id_of(&tree, "group"), id_of(&tree, "button"));
        let semantics = tree.semantics().unwrap();
        let (group_at, button_at) = (
            semantics.get(group).unwrap().bounds(),
            semantics.get(button).unwrap().bounds(),
        );
        let rects_now = rects(&ops);
        let of = |id| rects_now.iter().find(|(other, _)| *other == id).unwrap().1;
        assert_eq!(
            of(group),
            [
                f64::from(group_at.x),
                f64::from(group_at.y),
                f64::from(group_at.width),
                f64::from(group_at.height)
            ]
        );
        // a child is placed from its parent's corner
        assert_eq!(of(button)[0], f64::from(button_at.x - group_at.x));
        assert_eq!(of(button)[1], f64::from(button_at.y - group_at.y));
        assert_ne!(of(button)[0], f64::from(button_at.x));
        // the parent moves and the child is placed again against it, not otherwise
        let ops = run(&mut tree, &mut mirror, &mut nested(10.0));
        let rects_moved = rects(&ops);
        assert_eq!(rects_moved.iter().filter(|(id, _)| *id == button).count(), 0);
        assert_eq!(rects_moved.iter().filter(|(id, _)| *id == group).count(), 1);
    }

    fn step(tree: &mut Tree<Cx>, mirror: &mut Mirror, build: impl FnMut(Test<'_>)) -> Vec<Op> {
        let info = FrameInfo::new(Size::new(200.0, 200.0));
        tree.build(&mut Cx, info, Duration::ZERO, Input::None, build);
        tree.layout(&mut Cx);
        let mut ops = Vec::new();
        mirror.update(&tree.semantics().unwrap(), 1.0, &mut ops);
        ops
    }

    /// four inputs in a clipped view of `height`, of which `focus` is asked to take focus
    fn clipped(height: f32, focus: Option<u32>) -> impl Fn(Test<'_>) {
        move |mut ui| {
            if let Some(key) = focus {
                let target = ui.resolve(Scope::ROOT, key);
                ui.node(target).focus();
            }
            let mut root = ui.layout(flex::column());
            let mut view = root
                .child()
                .key(Scope::ROOT, 100u32)
                .item(flex::item().height(height))
                .layout(flex::column());
            view.clip();
            for key in 0..4u32 {
                let mut node = view
                    .child()
                    .key(Scope::ROOT, key)
                    .item(flex::item().width(100.0).height(10.0))
                    .ui();
                node.semantics(
                    Semantics::new(Role::TextInput)
                        .label(format_args!("row {key}"))
                        .focusable(true),
                );
                node.interact(Probe);
            }
        }
    }

    fn inert(id: Id, value: Option<&str>) -> Op {
        Op::Attr {
            id,
            name: "inert",
            value: value.map(str::to_owned),
        }
    }

    #[test]
    fn a_focused_node_is_never_made_inert() {
        let (mut tree, mut mirror) = (Tree::<Cx>::default(), Mirror::default());
        tree.set_semantics(true);
        step(&mut tree, &mut mirror, clipped(40.0, Some(3)));
        step(&mut tree, &mut mirror, clipped(40.0, Some(3)));
        let row3 = id_of(&tree, "row 3");
        assert!(mirror.focus_is_input());
        // row 3 is clipped away while it has the focus
        let ops = step(&mut tree, &mut mirror, clipped(20.0, Some(3)));
        assert!(!ops.contains(&inert(row3, Some(""))));
        assert!(mirror.focus_is_input());
        // once the focus leaves it, it is out of reach like the others that are clipped
        let mut ops = step(&mut tree, &mut mirror, clipped(20.0, Some(0)));
        ops.extend(step(&mut tree, &mut mirror, clipped(20.0, Some(0))));
        assert!(ops.contains(&inert(row3, Some(""))), "{ops:?}");
    }

    #[test]
    fn focus_comes_back_when_a_clipped_node_shows() {
        let (mut tree, mut mirror) = (Tree::<Cx>::default(), Mirror::default());
        tree.set_semantics(true);
        let ops = step(&mut tree, &mut mirror, clipped(20.0, None));
        let row3 = id_of(&tree, "row 3");
        assert!(ops.contains(&inert(row3, Some(""))));
        // blit focuses it while the dom cannot
        step(&mut tree, &mut mirror, clipped(20.0, Some(3)));
        step(&mut tree, &mut mirror, clipped(20.0, Some(3)));
        let ops = step(&mut tree, &mut mirror, clipped(40.0, Some(3)));
        let at = ops.iter().position(|op| *op == inert(row3, None)).unwrap();
        assert_eq!(ops[at + 1], Op::Focus { id: row3 });
    }

    fn grouped(role: Role) -> impl Fn(Test<'_>) {
        move |ui| {
            let mut root = ui.layout(flex::column());
            let mut group = root
                .child()
                .key(Scope::ROOT, 1u32)
                .item(flex::item().height(20.0))
                .layout(flex::column());
            group.semantics(Semantics::new(role).label("group"));
            let mut button = group
                .child()
                .key(Scope::ROOT, 2u32)
                .item(flex::item().height(10.0))
                .ui();
            button.semantics(Semantics::new(Role::Button).label("button"));
        }
    }

    #[test]
    fn retagging_moves_the_children_of_an_input_out_and_back() {
        let (mut tree, mut mirror) = (Tree::<Cx>::default(), Mirror::default());
        tree.set_semantics(true);
        step(&mut tree, &mut mirror, grouped(Role::Group));
        let (group, button) = (id_of(&tree, "group"), id_of(&tree, "button"));
        let place = Op::Place {
            id: button,
            parent: Some(group),
            before: None,
        };
        let ops = step(&mut tree, &mut mirror, grouped(Role::TextInput));
        assert!(ops.iter().any(|op| matches!(
            op,
            Op::Retag {
                tag: Tag::Input { .. },
                ..
            }
        )));
        assert!(!ops.contains(&place));
        assert!(!mirror.nodes[&button].placed);
        let ops = step(&mut tree, &mut mirror, grouped(Role::Group));
        assert!(ops.iter().any(|op| matches!(op, Op::Retag { tag: Tag::Div, .. })));
        assert!(ops.contains(&place));
        assert!(mirror.nodes[&button].placed);
    }

    #[test]
    fn a_parent_that_moves_places_a_child_that_stays() {
        let (mut tree, mut mirror) = (Tree::<Cx>::default(), Mirror::default());
        tree.set_semantics(true);
        // the padding moves from the group's inside to its outside, the button does not move
        let build = |shift: f32| {
            move |ui: Test<'_>| {
                let mut root = ui.layout(flex::column()).pad(20.0 + shift);
                let mut group = root
                    .child()
                    .key(Scope::ROOT, 1u32)
                    .item(flex::item().height(60.0))
                    .layout(flex::column())
                    .pad(15.0 - shift);
                group.semantics(Semantics::new(Role::Group).label("group"));
                let mut button = group
                    .child()
                    .key(Scope::ROOT, 2u32)
                    .item(flex::item().width(30.0).height(10.0))
                    .ui();
                button.semantics(Semantics::new(Role::Button).label("button"));
            }
        };
        step(&mut tree, &mut mirror, build(0.0));
        let (group, button) = (id_of(&tree, "group"), id_of(&tree, "button"));
        let before = tree.semantics().unwrap().get(button).unwrap().bounds();
        let ops = step(&mut tree, &mut mirror, build(10.0));
        let semantics = tree.semantics().unwrap();
        let (group_at, button_at) = (
            semantics.get(group).unwrap().bounds(),
            semantics.get(button).unwrap().bounds(),
        );
        assert_eq!((button_at.x, button_at.y), (before.x, before.y));
        assert_ne!(group_at.x, 20.0);
        let rects: Vec<_> = ops
            .iter()
            .filter_map(|op| match op {
                Op::Rect { id, rect } if *id == button => Some(*rect),
                _ => None,
            })
            .collect();
        assert_eq!(
            rects,
            [[
                f64::from(button_at.x - group_at.x),
                f64::from(button_at.y - group_at.y),
                30.0,
                10.0
            ]]
        );
    }

    #[test]
    fn dom_events_become_actions() {
        let mut slider = row(2, Role::Slider, "volume");
        slider.value = Some(Number::new(3.0, 0.0, 10.0));
        let rows = [row(1, Role::Button, "save"), slider, row(3, Role::TextInput, "name")];
        let (tree, mirror, _) = start(&rows);
        let (save, volume, name) = (id_of(&tree, "save"), id_of(&tree, "volume"), id_of(&tree, "name"));
        assert_eq!(mirror.click(save), Some(Action::Click));
        assert_eq!(mirror.key(save, "Enter"), Some(Action::Click));
        assert_eq!(mirror.key(save, " "), Some(Action::Click));
        assert_eq!(mirror.key(save, "ArrowRight"), None);
        assert_eq!(mirror.key(volume, "ArrowUp"), Some(Action::Increment));
        // the test nodes do not advertise decrement
        assert_eq!(mirror.key(volume, "ArrowDown"), None);
        assert_eq!(mirror.key(volume, "End"), Some(Action::SetNumber(10.0)));
        assert_eq!(mirror.key(volume, "Home"), Some(Action::SetNumber(0.0)));
        assert_eq!(mirror.input(name, "bob".into()), Some(Action::SetText("bob".into())));
        assert_eq!(mirror.input(save, "bob".into()), None);
        assert_eq!(mirror.key(name, "Enter"), Some(Action::Click));
        assert_eq!(mirror.key(name, "a"), None);
        let key = mirror.nodes[&name].key;
        assert_eq!(mirror.node(key), Some(name));
    }

    #[test]
    fn a_new_scale_places_everything_again() {
        let rows = [row(1, Role::Button, "a")];
        let (tree, mut mirror, _) = start(&rows);
        let mut ops = Vec::new();
        mirror.update(&tree.semantics().unwrap(), 2.0, &mut ops);
        assert!(ops.contains(&Op::Rect {
            id: id_of(&tree, "a"),
            rect: [0.0, 0.0, 200.0, 20.0]
        }));
        assert!(!ops.iter().any(|op| matches!(op, Op::Create { .. })));
    }

    /// the cost of planning a thousand rows, run with `cargo test -p blit-web --release -- --ignored --nocapture`
    #[test]
    #[ignore = "timing"]
    fn planning_cost_on_a_large_list() {
        let mut rows: Vec<Row> = (0..1000)
            .map(|key| row(key, Role::ListItem, &format!("row {key}")))
            .collect();
        let (mut tree, mut mirror, _) = start(&rows);
        let time = |name: &str, tree: &mut Tree<Cx>, mirror: &mut Mirror, rows: &[Row]| {
            frame(tree, rows);
            let started = Instant::now();
            let mut ops = Vec::new();
            for _ in 0..100 {
                ops.clear();
                frame(tree, rows);
                mirror.update(&tree.semantics().unwrap(), 1.0, &mut ops);
            }
            let total = started.elapsed() / 100;
            let started = Instant::now();
            for _ in 0..100 {
                ops.clear();
                mirror.update(&tree.semantics().unwrap(), 1.0, &mut ops);
            }
            println!(
                "{name}: {} ops, planning {:?} per frame, build and layout {total:?}",
                ops.len(),
                started.elapsed() / 100
            );
        };
        time("steady", &mut tree, &mut mirror, &rows);
        let mut toggled = false;
        let started = Instant::now();
        for _ in 0..100 {
            toggled = !toggled;
            rows[500].label = format!("row 500 {toggled}");
            let ops = next(&mut tree, &mut mirror, &rows);
            assert_eq!(ops.len(), 1);
        }
        println!(
            "one label changes per frame: {:?} per frame including build",
            started.elapsed() / 100
        );
        rows.insert(10, row(5000, Role::ListItem, "new"));
        let ops = next(&mut tree, &mut mirror, &rows);
        let places = ops.iter().filter(|op| matches!(op, Op::Place { .. })).count();
        let rects = ops.iter().filter(|op| matches!(op, Op::Rect { .. })).count();
        println!(
            "one row inserted: {} ops, {places} places, {rects} rects (every row below moved)",
            ops.len()
        );
        let mut full = Mirror::default();
        let mut ops = Vec::new();
        let started = Instant::now();
        full.update(&tree.semantics().unwrap(), 1.0, &mut ops);
        println!("enable, whole tree: {} ops in {:?}", ops.len(), started.elapsed());
    }
}
