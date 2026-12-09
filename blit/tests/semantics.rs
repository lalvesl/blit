use std::{
    alloc::{GlobalAlloc, Layout as AllocLayout, System},
    cell::Cell as StdCell,
    fmt::Write,
};

use blit::{Action, Actions, Number, Role, SemanticState, Semantics, Toggled, Value};

use super::*;

thread_local! {
    static ALLOCATIONS: StdCell<usize> = const { StdCell::new(0) };
}

struct Counting;

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: AllocLayout) -> *mut u8 {
        _ = ALLOCATIONS.try_with(|count| count.set(count.get() + 1));
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: AllocLayout) {
        unsafe { System.dealloc(pointer, layout) }
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: AllocLayout, size: usize) -> *mut u8 {
        _ = ALLOCATIONS.try_with(|count| count.set(count.get() + 1));
        unsafe { System.realloc(pointer, layout, size) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

fn allocations(run: impl FnOnce()) -> usize {
    let before = ALLOCATIONS.with(StdCell::get);
    run();
    ALLOCATIONS.with(StdCell::get) - before
}

fn collecting() -> (Tree<TestContext>, TestContext) {
    let (mut tree, context) = tree(Size::uniform(100.0));
    tree.set_semantics(true);
    (tree, context)
}

/// a small form: a titled column with a button, a transparent wrapper around a checkbox, and an input
fn form(ui: Ui<'_>, title: &str, checked: bool, with_input: bool) {
    let mut root = ui.layout(Column);
    root.child()
        .item(0.0)
        .ui()
        .semantics(Semantics::new(Role::Heading).label(title));
    root.child().item(2.0).ui().insert(Fill('t', Size::new(40.0, 10.0)));
    {
        let mut button = root.child().item(2.0).ui();
        button.semantics(
            Semantics::new(Role::Button)
                .label("save")
                .actions(Actions::CLICK | Actions::FOCUS)
                .focusable(true),
        );
        button.insert(Fill('b', Size::new(30.0, 10.0)));
    }
    // no semantics of its own, so the checkbox attaches to the root
    {
        let mut wrapper = root.child().item(2.0).layout(Overlay);
        let mut checkbox = wrapper.child().ui();
        checkbox.semantics(
            Semantics::new(Role::CheckBox)
                .label(format_args!("agree to {} terms", 2))
                .value(Value::Toggled(if checked { Toggled::On } else { Toggled::Off }))
                .state(if checked {
                    SemanticState::CHECKED
                } else {
                    SemanticState::NONE
                })
                .actions(Actions::CLICK),
        );
        checkbox.insert(Fill('c', Size::new(10.0, 10.0)));
    }
    if with_input {
        let mut input = root.child().item(2.0).ui();
        input.semantics(
            Semantics::new(Role::TextInput)
                .value(Value::text("hello"))
                .state(SemanticState::MULTILINE)
                .actions(Actions::SET_VALUE),
        );
        input.insert(Fill('i', Size::new(50.0, 10.0)));
    }
}

fn dump(tree: &Tree<TestContext>) -> String {
    let tree = tree.semantics().expect("collecting");
    let mut out = String::new();
    let depth = |id| {
        let mut depth = 0;
        let mut parent = tree.get(id).and_then(|node| node.parent());
        while let Some(id) = parent {
            depth += 1;
            parent = tree.get(id).and_then(|node| node.parent());
        }
        depth
    };
    for node in tree.nodes() {
        let bounds = node.bounds();
        write!(out, "{}{:?}", "  ".repeat(depth(node.id())), node.role()).unwrap();
        if let Some(label) = node.label() {
            write!(out, " {label:?}").unwrap();
        }
        match node.value() {
            Some(Value::Text(text)) => write!(out, " ={text}").unwrap(),
            Some(Value::Number(Number { value, min, max })) => write!(out, " ={value} in {min}..{max}").unwrap(),
            Some(Value::Toggled(toggled)) => write!(out, " ={toggled:?}").unwrap(),
            None => {}
        }
        write!(out, " [{:?}]", node.state()).unwrap();
        write!(out, " <{:?}>", node.actions()).unwrap();
        if node.focusable() {
            out.push_str(" focusable");
        }
        writeln!(out, " @{},{} {}x{}", bounds.x, bounds.y, bounds.width, bounds.height).unwrap();
    }
    out
}

#[test]
fn describes_a_widget_tree() {
    let (mut tree, mut context) = collecting();
    render(&mut tree, &mut context, |ui| form(ui, "settings", true, true));
    assert_eq!(
        dump(&tree),
        "\
Window [NONE] <NONE> @0,0 100x100
  Heading \"settings\" [NONE] <NONE> @0,0 0x0
  Button \"save\" [NONE] <FOCUS | CLICK> focusable @0,14 30x10
  CheckBox \"agree to 2 terms\" =On [CHECKED] <CLICK> @0,26 10x10
  TextInput =hello [MULTILINE] <SET_VALUE> @0,38 50x10
"
    );
}

#[test]
fn undescribed_nodes_are_transparent() {
    let (mut tree, mut context) = collecting();
    render(&mut tree, &mut context, |ui| form(ui, "settings", false, false));
    let semantics = tree.semantics().unwrap();
    let checkbox = semantics.nodes().find(|node| node.role() == Role::CheckBox).unwrap();
    // the wrapper between them is not described
    assert_eq!(checkbox.parent(), Some(Id::ROOT));
    assert_eq!(semantics.len(), 4);
    assert_eq!(semantics.root().role(), Role::Window);
    assert_eq!(semantics.root().parent(), None);
    assert!(semantics.get(checkbox.id()).is_some());
}

#[test]
fn nested_nodes_attach_to_the_nearest_described_ancestor() {
    let (mut tree, mut context) = collecting();
    render(&mut tree, &mut context, |ui| {
        let mut list = ui.layout(Overlay);
        let mut group = list.child().layout(Overlay);
        group.semantics(Semantics::new(Role::List));
        let mut gap = group.child().layout(Overlay);
        gap.child().ui().semantics(Semantics::new(Role::ListItem));
    });
    let semantics = tree.semantics().unwrap();
    let list = semantics.nodes().find(|node| node.role() == Role::List).unwrap();
    let item = semantics.nodes().find(|node| node.role() == Role::ListItem).unwrap();
    assert_eq!((list.parent(), item.parent()), (Some(Id::ROOT), Some(list.id())));
}

#[test]
fn describing_again_replaces_and_order_does_not_matter() {
    let (mut tree, mut context) = collecting();
    render(&mut tree, &mut context, |ui| {
        let mut root = ui.layout(Overlay);
        let mut parent = root.child().layout(Overlay);
        parent
            .child()
            .ui()
            .semantics(Semantics::new(Role::Label).label("child"));
        // the parent describes itself after its child, twice
        parent.semantics(Semantics::new(Role::Group).label("first"));
        parent.semantics(Semantics::new(Role::List).label("second"));
    });
    let semantics = tree.semantics().unwrap();
    let nodes: Vec<_> = semantics
        .nodes()
        .map(|node| (node.role(), node.label(), node.parent()))
        .collect();
    assert_eq!(nodes.len(), 3);
    assert_eq!(nodes[0].0, Role::Window);
    // the root was described by neither call
    assert_eq!(nodes[1], (Role::List, Some("second"), Some(Id::ROOT)));
    assert_eq!(nodes[2].2, semantics.nodes().nth(1).map(|node| node.id()));
    assert_eq!(nodes[2].1, Some("child"));
}

#[test]
fn the_root_can_describe_itself() {
    let (mut tree, mut context) = collecting();
    render(&mut tree, &mut context, |mut ui| {
        ui.semantics(Semantics::new(Role::Dialog).label("title"));
        ui.insert(());
    });
    let semantics = tree.semantics().unwrap();
    assert_eq!(semantics.len(), 1);
    assert_eq!(semantics.root().role(), Role::Dialog);
    assert_eq!(semantics.root().label(), Some("title"));
}

#[test]
fn diffs_frames() {
    let (mut tree, mut context) = collecting();
    let ids = |tree: &Tree<TestContext>| {
        let semantics = tree.semantics().unwrap();
        (
            semantics.changed().map(|node| node.role()).collect::<Vec<_>>(),
            semantics.removed().len(),
        )
    };
    render(&mut tree, &mut context, |ui| form(ui, "settings", false, false));
    // everything is new
    let (changed, removed) = ids(&tree);
    assert_eq!(changed.len(), 4);
    assert_eq!(removed, 0);
    render(&mut tree, &mut context, |ui| form(ui, "settings", false, false));
    assert_eq!(ids(&tree), (vec![], 0));
    // only the checkbox changed
    render(&mut tree, &mut context, |ui| form(ui, "settings", true, false));
    assert_eq!(ids(&tree), (vec![Role::CheckBox], 0));
    // a title change shows up as the heading alone
    render(&mut tree, &mut context, |ui| form(ui, "options", true, false));
    assert_eq!(ids(&tree), (vec![Role::Heading], 0));
    // a new node changes itself and the parent whose children changed
    render(&mut tree, &mut context, |ui| form(ui, "options", true, true));
    assert_eq!(ids(&tree), (vec![Role::Window, Role::TextInput], 0));
    let input = tree.semantics().unwrap().nodes().last().unwrap().id();
    render(&mut tree, &mut context, |ui| form(ui, "options", true, true));
    // the removed node is reported by id and its parent changes
    render(&mut tree, &mut context, |ui| form(ui, "options", true, false));
    let semantics = tree.semantics().unwrap();
    assert_eq!(semantics.removed(), [input]);
    assert_eq!(
        semantics.changed().map(|node| node.role()).collect::<Vec<_>>(),
        [Role::Window]
    );
    assert!(semantics.get(input).is_none());
}

#[test]
fn moving_a_node_changes_its_bounds() {
    let (mut tree, mut context) = collecting();
    let gap = Cell::new(0.0);
    let build = |ui: Ui<'_>| {
        let mut root = ui.layout(Column);
        let mut node = root.child().item(gap.get()).ui();
        node.semantics(Semantics::new(Role::Button));
        node.insert(Fill('b', Size::new(10.0, 10.0)));
    };
    render(&mut tree, &mut context, build);
    render(&mut tree, &mut context, build);
    assert_eq!(tree.semantics().unwrap().changed().count(), 0);
    gap.set(5.0);
    render(&mut tree, &mut context, build);
    let semantics = tree.semantics().unwrap();
    let moved = semantics.changed().next().unwrap();
    assert_eq!((moved.role(), moved.bounds().y), (Role::Button, 5.0));
}

#[test]
fn reports_the_focused_node() {
    let (mut tree, mut context) = collecting();
    let key = 7;
    let build = |mut ui: Ui<'_>| {
        let target = ui.resolve(Scope::ROOT, key);
        ui.node(target).focus();
        let mut root = ui.layout(Overlay);
        let mut node = root.child().key(Scope::ROOT, key).ui();
        node.semantics(Semantics::new(Role::Button).focusable(true));
        node.interact(Probe3);
    };
    render(&mut tree, &mut context, build);
    render(&mut tree, &mut context, build);
    let semantics = tree.semantics().unwrap();
    let button = semantics.nodes().find(|node| node.role() == Role::Button).unwrap();
    assert_eq!(semantics.focused(), Some(button.id()));
}

#[derive(Clone, Copy)]
struct Probe3;

impl Interact<TestContext> for Probe3 {
    type State = ();
    type Response = ();

    fn update(&self, _: &mut (), _: &mut InteractCx<'_, f32>) {}
}

#[derive(Clone, Copy)]
struct Actions3;

impl Interact<TestContext> for Actions3 {
    type State = ();
    type Response = Option<Actions>;

    fn update(&self, _: &mut (), cx: &mut InteractCx<'_, f32>) -> Option<Actions> {
        cx.action().map(Action::kind)
    }
}

#[test]
fn actions_reach_the_node_through_interaction() {
    let (mut tree, mut context) = collecting();
    let build = |mut ui: Ui<'_>| {
        let ids = [0, 1].map(|key| ui.resolve(Scope::ROOT, key));
        let mut root = ui.layout(Column);
        let mut handled = [None; 2];
        for (index, handled) in handled.iter_mut().enumerate() {
            let mut node = root.child().key(Scope::ROOT, index).item(0.0).ui();
            node.semantics(Semantics::new(Role::Button).actions(Actions::CLICK));
            node.insert(Fill('b', Size::new(10.0, 10.0)));
            *handled = node.interact(Actions3);
        }
        (handled, ids)
    };
    render(&mut tree, &mut context, build);
    let (_, [first, second]) = render(&mut tree, &mut context, build);
    let mut act = |node, action| {
        let input = Input::Action { node, action };
        render_inputs(&mut tree, &mut context, Duration::ZERO, [input], build).0
    };
    assert_eq!(act(second, Action::Click), [None, Some(Actions::CLICK)]);
    assert_eq!(act(first, Action::Increment), [Some(Actions::INCREMENT), None]);
    assert_eq!(
        act(first, Action::SetText("x".into())),
        [Some(Actions::SET_VALUE), None]
    );
    assert_eq!(act(Id::ROOT, Action::Click), [None, None]);
    assert_eq!(act(second, Action::Collapse), [None, Some(Actions::COLLAPSE)]);
}

#[test]
fn semantics_cost_nothing_while_off() {
    let (mut tree, mut context) = tree(Size::uniform(100.0));
    let build = |ui: Ui<'_>| form(ui, "settings", true, true);
    // the first frames grow every buffer
    for _ in 0..3 {
        render(&mut tree, &mut context, build);
    }
    assert!(tree.semantics().is_none());
    let off = allocations(|| {
        for _ in 0..5 {
            render_inputs(&mut tree, &mut context, Duration::ZERO, [Input::None], build);
        }
    });
    // collecting too leaves a steady frame without allocations once the buffers have grown
    tree.set_semantics(true);
    for _ in 0..3 {
        render(&mut tree, &mut context, build);
    }
    let on = allocations(|| {
        for _ in 0..5 {
            render_inputs(&mut tree, &mut context, Duration::ZERO, [Input::None], build);
        }
    });
    assert_eq!((off, on), (0, 0), "a steady frame must not allocate for semantics");
    tree.set_semantics(false);
    assert!(tree.semantics().is_none());
}

#[test]
fn numbers_survive_the_round_trip() {
    let (mut tree, mut context) = collecting();
    render(&mut tree, &mut context, |mut ui| {
        ui.semantics(Semantics::new(Role::Slider).value(Value::Number(Number::new(3.0, 0.0, 10.0))));
        ui.insert(());
    });
    let value = tree.semantics().unwrap().root().value();
    assert!(matches!(
        value,
        Some(Value::Number(Number {
            value: 3.0,
            min: 0.0,
            max: 10.0
        }))
    ));
}
