//! translates the semantic tree into accesskit and accesskit requests into inputs

use accesskit::{
    Action as AccessAction, ActionData, ActionRequest, Node, NodeId, Orientation, Rect, Role as AccessRole,
    Toggled as AccessToggled, Tree, TreeId, TreeUpdate,
};
use accesskit_winit::{Adapter, Event};
use blit::{Action, Actions, Id, Role, SemanticNode, SemanticState, SemanticTree, Toggled, Value, input::Input};
use winit::{
    event::WindowEvent,
    event_loop::{ActiveEventLoop, EventLoopProxy},
    window::Window,
};

/// the adapter of one window and what it has been told so far
pub struct Access {
    adapter: Adapter,
    full: bool,
    focus: Option<NodeId>,
}

impl Access {
    /// must run before the window is first shown
    pub fn new<T: From<Event> + Send + 'static>(
        event_loop: &ActiveEventLoop,
        window: &Window,
        proxy: EventLoopProxy<T>,
    ) -> Self {
        Self {
            adapter: Adapter::with_event_loop_proxy(event_loop, window, proxy),
            full: true,
            focus: None,
        }
    }

    pub fn process_event(&mut self, window: &Window, event: &WindowEvent) {
        self.adapter.process_event(window, event);
    }

    /// makes the next update carry the whole tree, as a newly attached technology needs
    pub fn reset(&mut self) {
        self.full = true;
        self.focus = None;
    }

    /// sends the frame's changes, `scale` converts the tree's coordinates to physical pixels
    pub fn update(&mut self, tree: &SemanticTree<'_, f32>, scale: f32) {
        if !needs_update(self.full, self.focus, tree) {
            return;
        }
        let focus = focus(tree);
        let full = self.full;
        let mut sent = false;
        self.adapter.update_if_active(|| {
            sent = true;
            update(tree, scale, full)
        });
        if sent {
            self.full = false;
            self.focus = Some(focus);
        }
    }
}

/// the id of a node as an accesskit node id
pub fn node_id(id: Id) -> NodeId {
    NodeId(id.to_bits())
}

/// the node an accesskit node id names
pub fn id_of(node: NodeId) -> Option<Id> {
    Id::from_bits(node.0)
}

/// whether a frame has anything to tell accesskit, given what it was last told
fn needs_update(full: bool, told_focus: Option<NodeId>, tree: &SemanticTree<'_, f32>) -> bool {
    full || tree.changed().len() != 0 || !tree.removed().is_empty() || told_focus != Some(focus(tree))
}

fn focus(tree: &SemanticTree<'_, f32>) -> NodeId {
    node_id(tree.focused().unwrap_or_else(|| tree.root().id()))
}

/// the update that brings accesskit's copy of the tree to this frame
///
/// `full` carries every node, otherwise only the nodes that changed. a node whose children changed
/// is itself among them, which is how accesskit learns of removals and reordering
pub fn update(tree: &SemanticTree<'_, f32>, scale: f32, full: bool) -> TreeUpdate {
    let nodes = if full {
        collect(tree, tree.nodes(), scale)
    } else {
        collect(tree, tree.changed(), scale)
    };
    TreeUpdate {
        nodes,
        tree: full.then(|| {
            let mut access = Tree::new(node_id(tree.root().id()));
            access.toolkit_name = Some("blit".into());
            access
        }),
        tree_id: TreeId::ROOT,
        focus: focus(tree),
    }
}

fn collect<'a>(
    tree: &SemanticTree<'_, f32>,
    nodes: impl Iterator<Item = SemanticNode<'a, f32>>,
    scale: f32,
) -> Vec<(NodeId, Node)> {
    nodes
        .map(|node| {
            let children = tree.children(node.id()).map(|child| node_id(child.id())).collect();
            (node_id(node.id()), translate(&node, children, scale))
        })
        .collect()
}

fn translate(node: &SemanticNode<'_, f32>, children: Vec<NodeId>, scale: f32) -> Node {
    let state = node.state();
    let actions = node.actions();
    let mut access = Node::new(role(node.role(), state));
    access.set_children(children);
    if let Some(label) = node.label().filter(|label| !label.is_empty()) {
        access.set_label(label);
    }
    let visible = node.visible();
    if visible.is_none() {
        access.set_hidden();
    }
    let bounds = visible.unwrap_or_else(|| node.bounds());
    access.set_bounds(Rect {
        x0: f64::from(bounds.x * scale),
        y0: f64::from(bounds.y * scale),
        x1: f64::from((bounds.x + bounds.width) * scale),
        y1: f64::from((bounds.y + bounds.height) * scale),
    });
    match node.value() {
        Some(Value::Text(text)) => access.set_value(text.to_string()),
        Some(Value::Number(number)) => {
            access.set_numeric_value(number.value);
            access.set_min_numeric_value(number.min);
            access.set_max_numeric_value(number.max);
        }
        Some(Value::Toggled(toggled)) => access.set_toggled(toggled_of(toggled)),
        None => {}
    }
    if state.contains(SemanticState::DISABLED) {
        access.set_disabled();
    }
    if access.toggled().is_none() && has_toggle(node.role(), state) {
        access.set_toggled(if state.contains(SemanticState::MIXED) {
            AccessToggled::Mixed
        } else {
            AccessToggled::from(state.contains(SemanticState::CHECKED))
        });
    }
    if state.contains(SemanticState::EXPANDED) {
        access.set_expanded(true);
    } else if actions.contains(Actions::EXPAND) {
        access.set_expanded(false);
    }
    if state.contains(SemanticState::SELECTED) {
        access.set_selected(true);
    }
    if state.contains(SemanticState::REQUIRED) {
        access.set_required();
    }
    if state.contains(SemanticState::READ_ONLY) {
        access.set_read_only();
    }
    if state.contains(SemanticState::MODAL) {
        access.set_modal();
    }
    if state.contains(SemanticState::HORIZONTAL) {
        access.set_orientation(Orientation::Horizontal);
    } else if state.contains(SemanticState::VERTICAL) {
        access.set_orientation(Orientation::Vertical);
    }
    for (flag, action) in ACTIONS {
        if actions.contains(flag) {
            access.add_action(action);
        }
    }
    if node.focusable() && !actions.contains(Actions::FOCUS) {
        access.add_action(AccessAction::Focus);
    }
    access
}

fn toggled_of(toggled: Toggled) -> AccessToggled {
    match toggled {
        Toggled::Off => AccessToggled::False,
        Toggled::On => AccessToggled::True,
        Toggled::Mixed => AccessToggled::Mixed,
    }
}

/// whether the node is a toggle, so that being unchecked still gets announced
fn has_toggle(role: Role, state: SemanticState) -> bool {
    matches!(role, Role::CheckBox | Role::RadioButton | Role::Switch)
        || state.contains(SemanticState::CHECKED)
        || state.contains(SemanticState::MIXED)
}

fn role(role: Role, state: SemanticState) -> AccessRole {
    match role {
        Role::Group => AccessRole::Group,
        Role::Window => AccessRole::Window,
        Role::Button => AccessRole::Button,
        Role::CheckBox => AccessRole::CheckBox,
        Role::RadioButton => AccessRole::RadioButton,
        Role::Switch => AccessRole::Switch,
        Role::TextInput if state.contains(SemanticState::PASSWORD) => AccessRole::PasswordInput,
        Role::TextInput if state.contains(SemanticState::MULTILINE) => AccessRole::MultilineTextInput,
        Role::TextInput => AccessRole::TextInput,
        Role::Slider => AccessRole::Slider,
        Role::Splitter | Role::Separator => AccessRole::Splitter,
        Role::Label => AccessRole::Label,
        Role::Heading => AccessRole::Heading,
        Role::Image => AccessRole::Image,
        Role::Link => AccessRole::Link,
        Role::List => AccessRole::List,
        Role::ListItem => AccessRole::ListItem,
        Role::ScrollArea => AccessRole::ScrollView,
        Role::Scrollbar => AccessRole::ScrollBar,
        Role::Dialog => AccessRole::Dialog,
        Role::Menu => AccessRole::Menu,
        Role::MenuItem => AccessRole::MenuItem,
        Role::Tab => AccessRole::Tab,
        Role::TabList => AccessRole::TabList,
        Role::TabPanel => AccessRole::TabPanel,
        Role::ProgressBar => AccessRole::ProgressIndicator,
        Role::Tooltip => AccessRole::Tooltip,
        _ => AccessRole::GenericContainer,
    }
}

const ACTIONS: [(Actions, AccessAction); 12] = [
    (Actions::FOCUS, AccessAction::Focus),
    (Actions::CLICK, AccessAction::Click),
    (Actions::INCREMENT, AccessAction::Increment),
    (Actions::DECREMENT, AccessAction::Decrement),
    (Actions::SET_VALUE, AccessAction::SetValue),
    (Actions::SCROLL_UP, AccessAction::ScrollUp),
    (Actions::SCROLL_DOWN, AccessAction::ScrollDown),
    (Actions::SCROLL_LEFT, AccessAction::ScrollLeft),
    (Actions::SCROLL_RIGHT, AccessAction::ScrollRight),
    (Actions::SCROLL_INTO_VIEW, AccessAction::ScrollIntoView),
    (Actions::EXPAND, AccessAction::Expand),
    (Actions::COLLAPSE, AccessAction::Collapse),
];

/// the input an assistive technology's request stands for, none when blit has no such action or
/// the request targets another tree
///
/// an id that is dead by the time the input is built is dropped by the tree, see `actions_for_removed_nodes_are_dropped` in blit's tests
pub fn input(request: &ActionRequest) -> Option<Input<f32>> {
    if request.target_tree != TreeId::ROOT {
        return None;
    }
    let node = id_of(request.target_node)?;
    let action = match (request.action, &request.data) {
        (AccessAction::Focus, _) => Action::Focus,
        (AccessAction::Click, _) => Action::Click,
        (AccessAction::Increment, _) => Action::Increment,
        (AccessAction::Decrement, _) => Action::Decrement,
        (AccessAction::SetValue, Some(ActionData::Value(text))) => Action::SetText(text.to_string()),
        (AccessAction::SetValue, Some(ActionData::NumericValue(number))) => Action::SetNumber(*number),
        (AccessAction::ScrollUp, _) => Action::ScrollUp,
        (AccessAction::ScrollDown, _) => Action::ScrollDown,
        (AccessAction::ScrollLeft, _) => Action::ScrollLeft,
        (AccessAction::ScrollRight, _) => Action::ScrollRight,
        (AccessAction::ScrollIntoView, _) => Action::ScrollIntoView,
        (AccessAction::Expand, _) => Action::Expand,
        (AccessAction::Collapse, _) => Action::Collapse,
        _ => return None,
    };
    Some(Input::Action { node, action })
}

#[cfg(test)]
mod tests {
    use std::{collections::HashMap, time::Duration};

    use blit::{
        Axis, Constraints, Container, Fit, FrameInfo, Layout, LayoutCx, Number, Scope, Semantics, Size,
        Tree as BlitTree, Ui,
    };

    use super::*;

    struct Overlay;

    impl Layout<()> for Overlay {
        type Item = ();

        fn fit(&self, cx: &mut LayoutCx<'_, ()>, axis: Axis) -> Fit<f32> {
            let mut extent = Fit::ZERO;
            for child in cx.children() {
                extent = extent.max(cx.fit(child, axis));
            }
            extent
        }

        fn distribute(&self, cx: &mut LayoutCx<'_, ()>, axis: Axis, extent: f32) {
            for child in cx.children() {
                cx.set_extent(child, cx.fit(child, axis).natural.min(extent));
                cx.set_offset(child, 0.0);
            }
        }
    }

    fn leaf(parent: &mut Container<'_, (), Overlay>, key: u32, semantics: Semantics<'_>) {
        let mut node = parent.child().key(Scope::ROOT, key).ui();
        node.semantics(semantics);
        node.constrain(Constraints::tight(Size::new(10.0, 4.0)));
    }

    /// what accesskit would hold after applying updates
    #[derive(Default)]
    struct Mirror {
        nodes: HashMap<NodeId, Node>,
        root: Option<NodeId>,
        focus: Option<NodeId>,
    }

    impl Mirror {
        fn apply(&mut self, update: TreeUpdate) {
            if let Some(tree) = update.tree {
                self.root = Some(tree.root);
                self.nodes.clear();
            }
            for (id, node) in update.nodes {
                self.nodes.insert(id, node);
            }
            self.focus = Some(update.focus);
            // accesskit drops what the root no longer reaches
            let mut reachable = Vec::new();
            let mut pending = vec![self.root.unwrap()];
            while let Some(id) = pending.pop() {
                let node = self
                    .nodes
                    .get(&id)
                    .expect("a referenced child is missing from the tree");
                pending.extend(node.children());
                reachable.push(id);
            }
            self.nodes.retain(|id, _| reachable.contains(id));
        }
    }

    fn frame(tree: &mut BlitTree<()>, build: impl FnOnce(Ui<'_, ()>)) {
        tree.build(
            &mut (),
            FrameInfo::new(Size::new(100.0, 100.0)),
            Duration::ZERO,
            Input::None,
            build,
        );
        tree.layout(&mut ());
    }

    fn collecting() -> BlitTree<()> {
        let mut tree = BlitTree::default();
        tree.set_semantics(true);
        tree
    }

    fn full(tree: &BlitTree<()>, scale: f32) -> Mirror {
        let mut mirror = Mirror::default();
        mirror.apply(update(&tree.semantics().unwrap(), scale, true));
        mirror
    }

    fn assert_same(mirror: &Mirror, tree: &BlitTree<()>) {
        let expected = full(tree, 1.0);
        assert_eq!(mirror.root, expected.root);
        assert_eq!(mirror.focus, expected.focus);
        assert_eq!(mirror.nodes.len(), expected.nodes.len());
        for (id, node) in &expected.nodes {
            assert_eq!(mirror.nodes.get(id), Some(node), "node {id:?} differs");
        }
    }

    fn translated(semantics: Semantics<'_>) -> Node {
        let mut tree = collecting();
        frame(&mut tree, |mut ui| {
            ui.semantics(Semantics::new(Role::Group));
            let mut root = ui.layout(Overlay);
            leaf(&mut root, 1, semantics);
        });
        let mirror = full(&tree, 1.0);
        let tree = tree.semantics().unwrap();
        let id = tree.nodes().find(|node| node.parent().is_some()).unwrap().id();
        mirror.nodes[&node_id(id)].clone()
    }

    #[test]
    fn roles_translate() {
        let plain = SemanticState::NONE;
        assert_eq!(role(Role::Button, plain), AccessRole::Button);
        assert_eq!(role(Role::ScrollArea, plain), AccessRole::ScrollView);
        assert_eq!(role(Role::ProgressBar, plain), AccessRole::ProgressIndicator);
        assert_eq!(role(Role::Separator, plain), AccessRole::Splitter);
        assert_eq!(role(Role::TextInput, plain), AccessRole::TextInput);
        assert_eq!(
            role(Role::TextInput, SemanticState::MULTILINE),
            AccessRole::MultilineTextInput
        );
        assert_eq!(
            role(Role::TextInput, SemanticState::PASSWORD | SemanticState::MULTILINE),
            AccessRole::PasswordInput
        );
    }

    #[test]
    fn state_translates() {
        let node = translated(
            Semantics::new(Role::TextInput)
                .label("name")
                .value(Value::text("ada"))
                .state(SemanticState::REQUIRED | SemanticState::READ_ONLY | SemanticState::DISABLED),
        );
        assert_eq!(node.role(), AccessRole::TextInput);
        assert_eq!(node.label(), Some("name"));
        assert_eq!(node.value(), Some("ada"));
        assert!(node.is_required() && node.is_read_only() && node.is_disabled());
        assert!(!node.is_modal() && !node.is_hidden());

        let unchecked = translated(Semantics::new(Role::CheckBox));
        assert_eq!(unchecked.toggled(), Some(AccessToggled::False));
        let mixed = translated(Semantics::new(Role::CheckBox).state(SemanticState::MIXED));
        assert_eq!(mixed.toggled(), Some(AccessToggled::Mixed));
        let checked = translated(Semantics::new(Role::Switch).state(SemanticState::CHECKED));
        assert_eq!(checked.toggled(), Some(AccessToggled::True));
        let valued = translated(Semantics::new(Role::CheckBox).value(Value::Toggled(Toggled::On)));
        assert_eq!(valued.toggled(), Some(AccessToggled::True));
        assert_eq!(translated(Semantics::new(Role::Button)).toggled(), None);

        let collapsed = translated(Semantics::new(Role::Group).actions(Actions::EXPAND));
        assert_eq!(collapsed.is_expanded(), Some(false));
        let expanded = translated(Semantics::new(Role::Group).state(SemanticState::EXPANDED));
        assert_eq!(expanded.is_expanded(), Some(true));
        assert_eq!(translated(Semantics::new(Role::Group)).is_expanded(), None);

        let selected = translated(Semantics::new(Role::Tab).state(SemanticState::SELECTED));
        assert_eq!(selected.is_selected(), Some(true));
        let vertical = translated(Semantics::new(Role::Scrollbar).state(SemanticState::VERTICAL));
        assert_eq!(vertical.orientation(), Some(Orientation::Vertical));
        let modal = translated(Semantics::new(Role::Dialog).state(SemanticState::MODAL));
        assert!(modal.is_modal());
    }

    #[test]
    fn numbers_and_actions_translate() {
        let node = translated(
            Semantics::new(Role::Slider)
                .value(Value::Number(Number::new(3.0, 1.0, 9.0)))
                .actions(Actions::INCREMENT | Actions::DECREMENT | Actions::SET_VALUE)
                .focusable(true),
        );
        assert_eq!(node.numeric_value(), Some(3.0));
        assert_eq!(node.min_numeric_value(), Some(1.0));
        assert_eq!(node.max_numeric_value(), Some(9.0));
        for action in [
            AccessAction::Increment,
            AccessAction::Decrement,
            AccessAction::SetValue,
            AccessAction::Focus,
        ] {
            assert!(node.supports_action(action), "{action:?}");
        }
        assert!(!node.supports_action(AccessAction::Click));
    }

    #[test]
    fn bounds_are_physical_pixels() {
        let mut tree = collecting();
        frame(&mut tree, |mut ui| {
            ui.semantics(Semantics::new(Role::Window));
            let mut root = ui.layout(Overlay);
            leaf(&mut root, 1, Semantics::new(Role::Button));
        });
        let semantics = tree.semantics().unwrap();
        let button = semantics.nodes().find(|node| node.role() == Role::Button).unwrap();
        let logical = button.bounds();
        let update = update(&semantics, 2.0, true);
        let (_, node) = update.nodes.iter().find(|(id, _)| *id == node_id(button.id())).unwrap();
        let bounds = node.bounds().unwrap();
        assert_eq!(bounds.x0, f64::from(logical.x * 2.0));
        assert_eq!(bounds.x1, f64::from((logical.x + logical.width) * 2.0));
        assert_eq!(bounds.y1 - bounds.y0, f64::from(logical.height * 2.0));
    }

    #[test]
    fn requests_for_another_tree_are_dropped() {
        let request = ActionRequest {
            action: AccessAction::Click,
            target_tree: TreeId(accesskit::Uuid::from_u128(1)),
            target_node: node_id(Id::ROOT),
            data: None,
        };
        assert_eq!(input(&request), None);
    }

    #[test]
    fn actions_round_trip() {
        let target = Id::ROOT;
        let request = |action, data| ActionRequest {
            action,
            target_tree: TreeId::ROOT,
            target_node: node_id(target),
            data,
        };
        for (flag, action) in ACTIONS {
            let data = (action == AccessAction::SetValue).then(|| ActionData::Value("x".into()));
            let Some(Input::Action { node, action: blit }) = input(&request(action, data)) else {
                panic!("{action:?} has no input");
            };
            assert_eq!(node, target);
            assert_eq!(blit.kind(), flag);
        }
        assert_eq!(
            input(&request(AccessAction::SetValue, Some(ActionData::Value("hi".into())))),
            Some(Input::Action {
                node: target,
                action: Action::SetText("hi".into())
            })
        );
        assert_eq!(
            input(&request(AccessAction::SetValue, Some(ActionData::NumericValue(2.5)))),
            Some(Input::Action {
                node: target,
                action: Action::SetNumber(2.5)
            })
        );
        assert_eq!(input(&request(AccessAction::SetValue, None)), None);
        assert_eq!(input(&request(AccessAction::ShowContextMenu, None)), None);
        let unknown = ActionRequest {
            target_node: NodeId(0),
            ..request(AccessAction::Click, None)
        };
        assert_eq!(input(&unknown), None);
    }

    /// a list in `order` and a group in `parents` holding the button, which may live under either
    fn scene(tree: &mut BlitTree<()>, order: &[u32], button_in_menu: bool, with_menu: bool, label: &str) {
        frame(tree, |mut ui| {
            ui.semantics(Semantics::new(Role::Window));
            let mut root = ui.layout(Overlay);
            {
                let mut list = root.child().key(Scope::ROOT, 100u32).layout(Overlay);
                list.semantics(Semantics::new(Role::List));
                for &key in order {
                    leaf(
                        &mut list,
                        key,
                        Semantics::new(Role::ListItem).label(format_args!("item {key} {label}")),
                    );
                }
                if !button_in_menu {
                    leaf(&mut list, 50, Semantics::new(Role::Button).label("go"));
                }
            }
            if with_menu {
                let mut menu = root.child().key(Scope::ROOT, 200u32).layout(Overlay);
                menu.semantics(Semantics::new(Role::Menu));
                if button_in_menu {
                    leaf(&mut menu, 50, Semantics::new(Role::Button).label("go"));
                }
            }
        });
    }

    #[test]
    fn incremental_updates_match_a_full_rebuild() {
        let mut tree = collecting();
        let mut mirror = Mirror::default();
        let steps: [(&[u32], bool, bool, &str); 8] = [
            (&[1, 2, 3], false, true, "a"),
            (&[1, 2, 3], false, true, "a"),
            // relabelled
            (&[1, 2, 3], false, true, "b"),
            // reordered
            (&[3, 1, 2], false, true, "b"),
            // an item removed
            (&[3, 2], false, true, "b"),
            // an item added
            (&[3, 4, 2], false, true, "b"),
            // the button changes parent
            (&[3, 4, 2], true, true, "b"),
            // the menu and its button disappear
            (&[3, 4, 2], false, false, "b"),
        ];
        for (index, (order, in_menu, with_menu, label)) in steps.into_iter().enumerate() {
            scene(&mut tree, order, in_menu, with_menu, label);
            mirror.apply(update(&tree.semantics().unwrap(), 1.0, index == 0));
            assert_same(&mirror, &tree);
        }
    }

    #[test]
    fn a_changed_parent_resends_its_children() {
        let mut tree = collecting();
        scene(&mut tree, &[1, 2, 3], false, false, "a");
        scene(&mut tree, &[1, 2, 3], false, false, "a");
        scene(&mut tree, &[3, 2, 1], false, false, "a");
        let semantics = tree.semantics().unwrap();
        let update = update(&semantics, 1.0, false);
        assert_eq!(update.tree, None);
        let [(id, list)] = &update.nodes[..] else {
            panic!("only the list changes, got {}", update.nodes.len());
        };
        let list_id = semantics.nodes().find(|node| node.role() == Role::List).unwrap().id();
        assert_eq!(*id, node_id(list_id));
        let labels: Vec<_> = list
            .children()
            .iter()
            .map(|child| {
                semantics
                    .get(id_of(*child).unwrap())
                    .unwrap()
                    .label()
                    .unwrap()
                    .to_owned()
            })
            .collect();
        assert_eq!(labels, ["item 3 a", "item 2 a", "item 1 a", "go"]);
    }

    #[test]
    fn focus_follows_the_focused_node() {
        let mut tree = collecting();
        scene(&mut tree, &[1], false, false, "a");
        let semantics = tree.semantics().unwrap();
        assert_eq!(focus(&semantics), node_id(semantics.root().id()));
    }

    #[derive(Clone, Copy)]
    struct Probe;

    impl blit::Interact<()> for Probe {
        type State = ();
        type Response = ();

        fn update(&self, _: &mut (), _: &mut blit::InteractCx<'_, f32>) {}
    }

    /// buttons keyed `buttons`, with `focus` asked to take focus, and an undescribed widget keyed 99
    fn focus_scene(tree: &mut BlitTree<()>, buttons: &[u32], focus: Option<u32>) {
        // focus settles one frame after it is asked for
        for _ in 0..2 {
            focus_frame(tree, buttons, focus);
        }
    }

    fn focus_frame(tree: &mut BlitTree<()>, buttons: &[u32], focus: Option<u32>) {
        {
            frame(tree, |mut ui| {
                if let Some(key) = focus {
                    let target = ui.resolve(Scope::ROOT, key);
                    ui.node(target).focus();
                }
                let mut root = ui.layout(Overlay);
                for &key in buttons {
                    let mut node = root.child().key(Scope::ROOT, key).ui();
                    node.semantics(Semantics::new(Role::Button).focusable(true));
                    node.constrain(Constraints::tight(Size::new(10.0, 4.0)));
                    node.interact(Probe);
                }
                if focus == Some(99) {
                    let mut node = root.child().key(Scope::ROOT, 99u32).ui();
                    node.constrain(Constraints::tight(Size::new(10.0, 4.0)));
                    node.interact(Probe);
                }
            });
        }
    }

    fn button_id(tree: &BlitTree<()>, label_index: usize) -> NodeId {
        let semantics = tree.semantics().unwrap();
        let nodes: Vec<_> = semantics.nodes().filter(|node| node.role() == Role::Button).collect();
        node_id(nodes[label_index].id())
    }

    #[test]
    fn a_focused_button_is_the_focus() {
        let mut tree = collecting();
        let mut mirror = Mirror::default();
        focus_scene(&mut tree, &[7, 8], None);
        mirror.apply(update(&tree.semantics().unwrap(), 1.0, true));
        assert_eq!(mirror.focus, Some(node_id(tree.semantics().unwrap().root().id())));
        focus_scene(&mut tree, &[7, 8], Some(8));
        let semantics = tree.semantics().unwrap();
        let focused = semantics.focused().expect("the button is focused");
        assert_eq!(node_id(focused), button_id(&tree, 1));
        mirror.apply(update(&semantics, 1.0, false));
        assert_eq!(mirror.focus, Some(button_id(&tree, 1)));
        assert_same(&mirror, &tree);
    }

    #[test]
    fn moving_focus_alone_sends_an_update() {
        let mut tree = collecting();
        focus_scene(&mut tree, &[7, 8], Some(7));
        let told = Some(focus(&tree.semantics().unwrap()));
        assert_eq!(told, Some(button_id(&tree, 0)));
        assert!(!needs_update(false, told, &tree.semantics().unwrap()));
        focus_scene(&mut tree, &[7, 8], Some(8));
        let semantics = tree.semantics().unwrap();
        assert_eq!(semantics.changed().len(), 0);
        assert!(semantics.removed().is_empty());
        assert!(needs_update(false, told, &semantics));
        assert_eq!(update(&semantics, 1.0, false).focus, button_id(&tree, 1));
    }

    #[test]
    fn updates_are_needed_for_the_first_frame_and_for_changes() {
        let mut tree = collecting();
        focus_scene(&mut tree, &[7], Some(7));
        let semantics = tree.semantics().unwrap();
        assert!(needs_update(true, Some(focus(&semantics)), &semantics));
        assert!(needs_update(false, None, &semantics));
        focus_frame(&mut tree, &[7, 8], Some(7));
        let semantics = tree.semantics().unwrap();
        assert!(needs_update(false, Some(focus(&semantics)), &semantics));
    }

    #[test]
    fn focus_falls_back_to_the_root_when_the_node_goes() {
        let mut tree = collecting();
        let mut mirror = Mirror::default();
        focus_scene(&mut tree, &[7, 8], Some(7));
        mirror.apply(update(&tree.semantics().unwrap(), 1.0, true));
        assert_eq!(mirror.focus, Some(button_id(&tree, 0)));
        focus_frame(&mut tree, &[8], None);
        let semantics = tree.semantics().unwrap();
        let root = node_id(semantics.root().id());
        let update = update(&semantics, 1.0, false);
        assert_eq!(update.focus, root);
        assert!(update.nodes.iter().any(|(id, _)| *id == root));
        mirror.apply(update);
        assert_same(&mirror, &tree);
    }

    #[test]
    fn focus_on_an_undescribed_widget_is_the_root() {
        let mut tree = collecting();
        focus_scene(&mut tree, &[7], Some(99));
        let semantics = tree.semantics().unwrap();
        assert_eq!(semantics.focused(), None);
        assert_eq!(update(&semantics, 1.0, true).focus, node_id(semantics.root().id()));
    }

    #[test]
    fn idle_frames_change_nothing() {
        let mut tree = collecting();
        scene(&mut tree, &[1, 2], false, false, "a");
        scene(&mut tree, &[1, 2], false, false, "a");
        let incremental = update(&tree.semantics().unwrap(), 1.0, false);
        assert!(incremental.nodes.is_empty());
    }
}
