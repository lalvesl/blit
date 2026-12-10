use std::time::Duration;

use blit::{Action, Actions, Constraints, FrameInfo, Id, Role, SemanticState, Size, Tree, Ui, Value, input::Input};
use blit_widget::{
    interact,
    popover::{Popover, PopoverState},
    scroll::{Scroll, ScrollState},
    split::{Split, SplitState},
};

struct TestContext;

impl blit::Context for TestContext {
    type Scalar = f32;
}

impl blit_widget::Context for TestContext {
    const SLOP: f32 = 6.0;
    const MOUSE_SLOP: f32 = 2.0;
}

struct Harness {
    tree: Tree<TestContext>,
}

impl Harness {
    fn new() -> Self {
        let mut tree = Tree::default();
        tree.set_semantics(true);
        Self { tree }
    }

    fn frame<O>(&mut self, input: Input<f32>, build: impl FnOnce(Ui<'_, TestContext>) -> O) -> O {
        let output = self.tree.build(
            &mut TestContext,
            FrameInfo::new(Size::uniform(200.0)),
            Duration::ZERO,
            input,
            build,
        );
        self.tree.layout(&mut TestContext);
        output
    }

    fn act(&mut self, node: Id, action: Action) -> Input<f32> {
        let _ = self
            .tree
            .semantics()
            .and_then(|tree| tree.get(node))
            .expect("described node");
        Input::Action { node, action }
    }

    fn find(&self, role: Role) -> Id {
        self.tree
            .semantics()
            .unwrap()
            .nodes()
            .find(|node| node.role() == role)
            .unwrap_or_else(|| panic!("no {role:?}"))
            .id()
    }
}

#[test]
fn click_and_focus_actions_reach_press_and_focus_interactions() {
    let mut harness = Harness::new();
    let build = |mut ui: Ui<'_, TestContext>| {
        ui.semantics(
            blit::Semantics::new(Role::Button)
                .actions(Actions::CLICK | Actions::FOCUS)
                .focusable(true),
        );
        (ui.interact(interact::press()).clicked, ui.interact(interact::focus()))
    };
    assert_eq!(harness.frame(Input::None, build), (false, false));
    assert!(harness.tree.semantics().unwrap().root().focusable());
    let focus = harness.act(Id::ROOT, Action::Focus);
    assert_eq!(harness.frame(focus, build), (false, true));
    // the frame after the action keeps the focus the action gave
    assert_eq!(harness.frame(Input::None, build), (false, true));
    let mut harness = Harness::new();
    harness.frame(Input::None, build);
    let click = harness.act(Id::ROOT, Action::Click);
    assert!(harness.frame(click, build).0);
    assert!(!harness.frame(Input::None, build).0);
}

#[test]
fn scroll_areas_scroll_by_a_viewport_when_asked() {
    let mut harness = Harness::new();
    let mut state = ScrollState::<f32>::new();
    let mut step = |harness: &mut Harness, input| {
        harness.frame(input, |ui| {
            Scroll::new(&mut state)
                .begin(ui)
                .content(|mut ui| ui.measure(|_, bounds| Size::new(bounds.max.width, 800.0)))
                .scrollbar(|_| (), |_, _| ());
        });
    };
    step(&mut harness, Input::None);
    step(&mut harness, Input::None);
    let describe = |harness: &Harness| {
        let root = harness.tree.semantics().unwrap().root();
        (root.role(), root.actions(), root.state(), root.value().map(number))
    };
    assert_eq!(
        describe(&harness),
        (
            Role::ScrollArea,
            Actions::SET_VALUE | Actions::SCROLL_DOWN,
            SemanticState::VERTICAL,
            Some((0.0, 0.0, 600.0))
        )
    );
    let down = harness.act(Id::ROOT, Action::ScrollDown);
    step(&mut harness, down);
    step(&mut harness, Input::None);
    let (_, actions, _, value) = describe(&harness);
    assert_eq!(actions, Actions::SET_VALUE | Actions::SCROLL_UP | Actions::SCROLL_DOWN);
    assert_eq!(value, Some((200.0, 0.0, 600.0)));
    let up = harness.act(Id::ROOT, Action::ScrollUp);
    step(&mut harness, up);
    step(&mut harness, Input::None);
    assert_eq!(describe(&harness).3, Some((0.0, 0.0, 600.0)));
    // a horizontal request is not for a vertical area
    let right = harness.act(Id::ROOT, Action::ScrollRight);
    step(&mut harness, right);
    step(&mut harness, Input::None);
    assert_eq!(describe(&harness).3, Some((0.0, 0.0, 600.0)));
}

fn number(value: Value<'_>) -> (f64, f64, f64) {
    match value {
        Value::Number(number) => (number.value, number.min, number.max),
        other => panic!("expected a number, got {other:?}"),
    }
}

#[test]
fn split_dividers_move_by_a_step_when_asked() {
    let mut harness = Harness::new();
    let mut state = SplitState::<f32>::new();
    let mut step = |harness: &mut Harness, input| {
        harness.frame(input, |ui| {
            Split::new(&mut state)
                .divider_extent(4.0)
                .minimum_second(20.0)
                .step(30.0)
                .begin(ui)
                .first(|mut ui| ui.insert(()))
                .divider(|mut ui, _| {
                    ui.constrain(Constraints::tight(Size::new(4.0, 200.0)));
                })
                .second(|mut ui| ui.insert(()));
        });
    };
    step(&mut harness, Input::None);
    step(&mut harness, Input::None);
    let divider = |harness: &Harness| {
        let node = harness
            .tree
            .semantics()
            .unwrap()
            .get(harness.find(Role::Splitter))
            .unwrap();
        (node.state(), node.actions(), node.value().map(number), node.parent())
    };
    assert_eq!(
        divider(&harness),
        (
            SemanticState::VERTICAL,
            Actions::FOCUS | Actions::INCREMENT | Actions::DECREMENT | Actions::SET_VALUE,
            Some((98.0, 0.0, 176.0)),
            Some(Id::ROOT)
        )
    );
    let id = harness.find(Role::Splitter);
    let increment = harness.act(id, Action::Increment);
    step(&mut harness, increment);
    step(&mut harness, Input::None);
    assert_eq!(divider(&harness).2.map(|value| value.0), Some(128.0));
    let decrement = harness.act(id, Action::Decrement);
    step(&mut harness, decrement);
    step(&mut harness, Input::None);
    assert_eq!(divider(&harness).2.map(|value| value.0), Some(98.0));
}

#[test]
fn popovers_expand_and_collapse_when_asked() {
    let mut harness = Harness::new();
    let mut state = PopoverState::new();
    let mut step = |harness: &mut Harness, input| {
        harness.frame(input, |ui| {
            Popover::new(&mut state)
                .label(format_args!("{} actions", "file"))
                .content_role(Role::Menu)
                .width(50.0)
                .height(50.0)
                .begin(ui)
                .trigger(|mut ui, _, _| {
                    ui.constrain(Constraints::tight(Size::new(20.0, 10.0)));
                })
                .content(|mut ui| {
                    ui.constrain(Constraints::tight(Size::new(50.0, 50.0)));
                });
        });
    };
    step(&mut harness, Input::None);
    step(&mut harness, Input::None);
    let trigger = harness.find(Role::Button);
    let semantics = harness.tree.semantics().unwrap();
    let node = semantics.get(trigger).unwrap();
    assert_eq!(node.label(), Some("file actions"));
    assert_eq!(node.actions(), Actions::FOCUS | Actions::CLICK | Actions::EXPAND);
    assert_eq!(node.state(), SemanticState::NONE);
    assert!(semantics.nodes().all(|node| node.role() != Role::Menu));
    let expand = harness.act(trigger, Action::Expand);
    step(&mut harness, expand);
    let semantics = harness.tree.semantics().unwrap();
    let node = semantics.get(trigger).unwrap();
    assert_eq!(node.actions(), Actions::FOCUS | Actions::CLICK | Actions::COLLAPSE);
    assert_eq!(node.state(), SemanticState::EXPANDED);
    let menu = semantics.nodes().find(|node| node.role() == Role::Menu).unwrap();
    assert_eq!((menu.label(), menu.parent()), (Some("file actions"), Some(Id::ROOT)));
    let click = harness.act(trigger, Action::Click);
    step(&mut harness, click);
    assert!(
        harness
            .tree
            .semantics()
            .unwrap()
            .nodes()
            .all(|node| node.role() != Role::Menu)
    );
    let expand = harness.act(trigger, Action::Expand);
    step(&mut harness, expand);
    let collapse = harness.act(trigger, Action::Collapse);
    step(&mut harness, collapse);
    assert!(
        harness
            .tree
            .semantics()
            .unwrap()
            .nodes()
            .all(|node| node.role() != Role::Menu)
    );
}

fn dump(tree: &Tree<TestContext>) -> String {
    use std::fmt::Write;

    let tree = tree.semantics().unwrap();
    let mut out = String::new();
    for node in tree.nodes() {
        let mut depth = 0;
        let mut parent = node.parent();
        while let Some(id) = parent {
            depth += 1;
            parent = tree.get(id).and_then(|node| node.parent());
        }
        let bounds = node.bounds();
        write!(out, "{}{:?}", "  ".repeat(depth), node.role()).unwrap();
        if let Some(label) = node.label() {
            write!(out, " {label:?}").unwrap();
        }
        if let Some(value) = node.value() {
            let (value, min, max) = number(value);
            write!(out, " ={value} in {min}..{max}").unwrap();
        }
        writeln!(
            out,
            " [{:?}] <{:?}> @{},{} {}x{}",
            node.state(),
            node.actions(),
            bounds.x,
            bounds.y,
            bounds.width,
            bounds.height
        )
        .unwrap();
    }
    out
}

#[test]
fn composed_widgets_dump_as_one_tree() {
    let mut harness = Harness::new();
    let mut split = SplitState::<f32>::new();
    let mut scroll = ScrollState::<f32>::new();
    let mut popover = PopoverState::new().open(true);
    let mut step = |harness: &mut Harness| {
        harness.frame(Input::None, |ui| {
            Split::new(&mut split)
                .divider_extent(4.0)
                .begin(ui)
                .first(|ui| {
                    Scroll::new(&mut scroll)
                        .begin(ui)
                        .content(|mut ui| ui.measure(|_, bounds| Size::new(bounds.max.width, 500.0)))
                        .scrollbar(|_| (), |_, _| ());
                })
                .divider(|mut ui, _| {
                    ui.constrain(Constraints::tight(Size::new(4.0, 200.0)));
                })
                .second(|ui| {
                    Popover::new(&mut popover)
                        .label("more")
                        .width(30.0)
                        .height(20.0)
                        .begin(ui)
                        .trigger(|mut ui, _, _| {
                            ui.constrain(Constraints::tight(Size::new(40.0, 10.0)));
                        })
                        .content(|mut ui| {
                            ui.constrain(Constraints::tight(Size::new(30.0, 20.0)));
                        });
                });
        });
    };
    step(&mut harness);
    step(&mut harness);
    assert_eq!(
        dump(&harness.tree),
        "\
Window [NONE] <NONE> @0,0 200x200
  ScrollArea =0 in 0..300 [VERTICAL] <SET_VALUE | SCROLL_DOWN> @0,0 98x200
  Splitter =98 in 0..196 [VERTICAL] <FOCUS | INCREMENT | DECREMENT | SET_VALUE> @98,0 4x200
  Button \"more\" [EXPANDED] <FOCUS | CLICK | COLLAPSE> @102,0 40x10
  Dialog \"more\" [NONE] <COLLAPSE> @102,10 30x20
"
    );
}

#[test]
fn set_number_moves_splits_and_scroll_areas() {
    let mut harness = Harness::new();
    let mut state = SplitState::<f32>::new();
    let mut step = |harness: &mut Harness, input| {
        harness.frame(input, |ui| {
            Split::new(&mut state)
                .divider_extent(4.0)
                .begin(ui)
                .first(|mut ui| ui.insert(()))
                .divider(|mut ui, _| {
                    ui.constrain(Constraints::tight(Size::new(4.0, 200.0)));
                })
                .second(|mut ui| ui.insert(()));
        });
    };
    step(&mut harness, Input::None);
    step(&mut harness, Input::None);
    let id = harness.find(Role::Splitter);
    assert!(
        harness
            .tree
            .semantics()
            .unwrap()
            .get(id)
            .unwrap()
            .actions()
            .contains(Actions::SET_VALUE)
    );
    let set = harness.act(id, Action::SetNumber(60.0));
    step(&mut harness, set);
    step(&mut harness, Input::None);
    let value = harness.tree.semantics().unwrap().get(id).unwrap().value().map(number);
    assert_eq!(value.map(|value| value.0), Some(60.0));

    let mut scroll = ScrollState::<f32>::new();
    let mut step = |harness: &mut Harness, input| {
        harness.frame(input, |ui| {
            Scroll::new(&mut scroll)
                .begin(ui)
                .content(|mut ui| ui.measure(|_, bounds| Size::new(bounds.max.width, 800.0)))
                .scrollbar(|_| (), |_, _| ());
        });
    };
    let mut harness = Harness::new();
    step(&mut harness, Input::None);
    step(&mut harness, Input::None);
    let root = harness.tree.semantics().unwrap().root();
    assert!(root.actions().contains(Actions::SET_VALUE));
    let set = harness.act(Id::ROOT, Action::SetNumber(150.0));
    step(&mut harness, set);
    step(&mut harness, Input::None);
    let value = harness.tree.semantics().unwrap().root().value().map(number);
    assert_eq!(value, Some((150.0, 0.0, 600.0)));
}

#[test]
fn popover_content_collapses_when_asked() {
    let mut harness = Harness::new();
    let mut state = PopoverState::new().open(true);
    let mut step = |harness: &mut Harness, input| {
        harness.frame(input, |ui| {
            Popover::new(&mut state)
                .width(50.0)
                .height(50.0)
                .begin(ui)
                .trigger(|mut ui, _, _| {
                    ui.constrain(Constraints::tight(Size::new(20.0, 10.0)));
                })
                .content(|mut ui| {
                    ui.constrain(Constraints::tight(Size::new(50.0, 50.0)));
                });
        });
    };
    step(&mut harness, Input::None);
    step(&mut harness, Input::None);
    let dialog = harness.find(Role::Dialog);
    let node = harness.tree.semantics().unwrap().get(dialog).unwrap();
    assert_eq!(node.actions(), Actions::COLLAPSE);
    let collapse = harness.act(dialog, Action::Collapse);
    step(&mut harness, collapse);
    assert!(
        harness
            .tree
            .semantics()
            .unwrap()
            .nodes()
            .all(|node| node.role() != Role::Dialog)
    );
}
