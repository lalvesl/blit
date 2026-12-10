use blit::{
    Container, FocusGroup, FocusScope, KeyboardEvent, Role, Semantics,
    input::{Key, KeyInput},
};

use super::*;

type Stack<'a> = Container<'a, TestContext, Column>;

/// reports whether this node holds focus and whether the ring shows
#[derive(Clone, Copy)]
struct Probe {
    claim_tab: bool,
}

impl Interact<TestContext> for Probe {
    type State = ();
    type Response = (bool, bool);

    fn update(&self, _: &mut (), cx: &mut InteractCx<'_, f32>) -> Self::Response {
        if self.claim_tab
            && cx.focused()
            && matches!(cx.keyboard(), Some(KeyboardEvent::Key(key)) if key.key == Key::Tab)
        {
            cx.claim_keyboard();
        }
        if cx.contacts().any(|contact| contact.free && contact.phase == Started) {
            cx.focus();
        }
        (cx.focused(), cx.focused_visible())
    }
}

/// what focus is after a frame, a key and whether its ring shows
type Focus = Option<(u32, bool)>;

#[derive(Clone, Copy, Default)]
struct Spec {
    tab_index: Option<i32>,
    focusable: bool,
    claim_tab: bool,
}

const STOP: Spec = Spec {
    tab_index: None,
    focusable: true,
    claim_tab: false,
};

fn stop(stack: &mut Stack<'_>, key: u32, spec: Spec, focus: &mut Focus) {
    let mut ui = stack.child().key(Scope::ROOT, key).item(0.0).ui();
    if spec.focusable {
        ui.semantics(Semantics::new(Role::Button).focusable(true));
    }
    if let Some(tab_index) = spec.tab_index {
        ui.tab_index(tab_index);
    }
    let (focused, visible) = ui.interact(Probe {
        claim_tab: spec.claim_tab,
    });
    ui.insert(Fill('s', Size::new(10.0, 10.0)));
    if focused {
        *focus = Some((key, visible));
    }
}

fn keyboard(key: Key, shift: bool) -> Input<f32> {
    Input::Key(KeyInput {
        modifiers: Modifiers::new(shift, false, false, false),
        ..KeyInput::new(key)
    })
}

/// delivers one input and the settling frame after it
fn send<O>(
    tree: &mut Tree<TestContext>,
    context: &mut TestContext,
    input: Input<f32>,
    build: impl FnMut(Ui<'_>) -> O,
) -> O {
    render_inputs(tree, context, Duration::ZERO, [input, Input::None], build)
}

fn focused_key(focus: Focus) -> Option<u32> {
    focus.map(|(key, _)| key)
}

#[test]
fn tab_walks_the_stops_in_tree_order_and_wraps() {
    let (mut tree, mut context) = tree(Size::uniform(100.0));
    let build = |ui: Ui<'_>| {
        let mut focus = None;
        let mut stack = ui.layout(Column);
        stop(&mut stack, 1, STOP, &mut focus);
        // not focusable, so Tab passes it
        stop(
            &mut stack,
            9,
            Spec {
                focusable: false,
                ..STOP
            },
            &mut focus,
        );
        stop(&mut stack, 2, STOP, &mut focus);
        stop(&mut stack, 3, STOP, &mut focus);
        focused_key(focus)
    };
    render(&mut tree, &mut context, build);
    let mut tab = |shift| send(&mut tree, &mut context, keyboard(Key::Tab, shift), build);
    let forward: Vec<_> = (0..5).map(|_| tab(false)).collect();
    assert_eq!(forward, [Some(1), Some(2), Some(3), Some(1), Some(2)]);
    let backward: Vec<_> = (0..4).map(|_| tab(true)).collect();
    assert_eq!(backward, [Some(1), Some(3), Some(2), Some(1)]);
}

#[test]
fn tab_index_orders_like_html() {
    let (mut tree, mut context) = tree(Size::uniform(100.0));
    let build = |ui: Ui<'_>| {
        let mut focus = None;
        let mut stack = ui.layout(Column);
        let indexed = |tab_index| Spec {
            tab_index: Some(tab_index),
            ..STOP
        };
        stop(&mut stack, 1, STOP, &mut focus);
        stop(&mut stack, 2, indexed(2), &mut focus);
        stop(&mut stack, 3, indexed(1), &mut focus);
        // focusable by click, skipped by Tab
        stop(&mut stack, 4, indexed(-1), &mut focus);
        stop(&mut stack, 5, indexed(2), &mut focus);
        stop(&mut stack, 6, STOP, &mut focus);
        focused_key(focus)
    };
    render(&mut tree, &mut context, build);
    let mut tab = |shift| send(&mut tree, &mut context, keyboard(Key::Tab, shift), build);
    let forward: Vec<_> = (0..7).map(|_| tab(false)).collect();
    // positive indices ascending, equal ones in tree order, then the rest
    assert_eq!(forward, [Some(3), Some(2), Some(5), Some(1), Some(6), Some(3), Some(2)]);
    let backward: Vec<_> = (0..3).map(|_| tab(true)).collect();
    assert_eq!(backward, [Some(3), Some(6), Some(1)]);
}

#[test]
fn tab_from_a_skipped_node_continues_in_tree_order() {
    let (mut tree, mut context) = tree(Size::uniform(100.0));
    let target = Cell::new(None);
    let build = |mut ui: Ui<'_>| {
        if let Some(key) = target.take() {
            let id = ui.resolve(Scope::ROOT, key);
            ui.node(id).focus();
        }
        let mut focus = None;
        let mut stack = ui.layout(Column);
        stop(&mut stack, 1, STOP, &mut focus);
        stop(
            &mut stack,
            2,
            Spec {
                tab_index: Some(-1),
                ..STOP
            },
            &mut focus,
        );
        stop(&mut stack, 3, STOP, &mut focus);
        focused_key(focus)
    };
    render(&mut tree, &mut context, build);
    target.set(Some(2));
    render(&mut tree, &mut context, build);
    assert_eq!(render(&mut tree, &mut context, build), Some(2));
    assert_eq!(send(&mut tree, &mut context, keyboard(Key::Tab, false), build), Some(3));
    target.set(Some(2));
    render(&mut tree, &mut context, build);
    render(&mut tree, &mut context, build);
    assert_eq!(send(&mut tree, &mut context, keyboard(Key::Tab, true), build), Some(1));
}

#[test]
fn a_widget_that_claims_tab_keeps_focus() {
    let (mut tree, mut context) = tree(Size::uniform(100.0));
    let build = |ui: Ui<'_>| {
        let mut focus = None;
        let mut stack = ui.layout(Column);
        stop(&mut stack, 1, STOP, &mut focus);
        stop(
            &mut stack,
            2,
            Spec {
                claim_tab: true,
                ..STOP
            },
            &mut focus,
        );
        stop(&mut stack, 3, STOP, &mut focus);
        focused_key(focus)
    };
    render(&mut tree, &mut context, build);
    let mut tab = |shift| send(&mut tree, &mut context, keyboard(Key::Tab, shift), build);
    assert_eq!(tab(false), Some(1));
    assert_eq!(tab(false), Some(2));
    // the focused widget wants the key, so focus stays
    assert_eq!(tab(false), Some(2));
    assert_eq!(tab(true), Some(2));
}

#[test]
fn only_a_keyboard_arrival_shows_the_ring() {
    let (mut tree, mut context) = tree(Size::uniform(100.0));
    let area = Cell::new(None);
    let build = |mut ui: Ui<'_>| {
        let id = ui.resolve(Scope::ROOT, 2);
        area.set(ui.node(id).area());
        let mut focus = None;
        let mut stack = ui.layout(Column);
        stop(&mut stack, 1, STOP, &mut focus);
        stop(&mut stack, 2, STOP, &mut focus);
        focus
    };
    render(&mut tree, &mut context, build);
    assert_eq!(
        send(&mut tree, &mut context, keyboard(Key::Tab, false), build),
        Some((1, true))
    );
    let area = area.get().expect("laid out");
    let center = Point::new(area.x + area.width / 2.0, area.y + area.height / 2.0);
    let down = Input::MouseDown {
        position: center,
        button: MouseButton::Primary,
        modifiers: Modifiers::NONE,
    };
    assert_eq!(send(&mut tree, &mut context, down, build), Some((2, false)));
    // the next key brings the ring back
    assert_eq!(
        send(&mut tree, &mut context, keyboard(Key::Tab, false), build),
        Some((1, true))
    );
}

#[test]
fn a_trap_holds_tab_inside_and_gives_focus_back() {
    let (mut tree, mut context) = tree(Size::uniform(100.0));
    let open = Cell::new(false);
    let build = |ui: Ui<'_>| {
        let mut focus = None;
        let mut stack = ui.layout(Column);
        stop(&mut stack, 1, STOP, &mut focus);
        if open.get() {
            let mut dialog = stack.child().item(0.0).layout(Column);
            dialog.focus_scope(FocusScope::Trap);
            stop(&mut dialog, 10, STOP, &mut focus);
            stop(&mut dialog, 11, STOP, &mut focus);
        }
        stop(&mut stack, 2, STOP, &mut focus);
        focused_key(focus)
    };
    render(&mut tree, &mut context, build);
    let mut tab = |shift| send(&mut tree, &mut context, keyboard(Key::Tab, shift), build);
    assert_eq!(tab(false), Some(1));
    assert_eq!(tab(false), Some(2));
    open.set(true);
    // opening pulls focus in
    assert_eq!(send(&mut tree, &mut context, Input::None, build), Some(10));
    let mut tab = |shift| send(&mut tree, &mut context, keyboard(Key::Tab, shift), build);
    assert_eq!(tab(false), Some(11));
    assert_eq!(tab(false), Some(10), "Tab wraps inside the trap");
    assert_eq!(tab(true), Some(11), "Shift+Tab wraps inside the trap");
    open.set(false);
    // closing returns focus to what held it before
    assert_eq!(send(&mut tree, &mut context, Input::None, build), Some(2));
    assert_eq!(send(&mut tree, &mut context, keyboard(Key::Tab, false), build), Some(1));
}

#[test]
fn a_group_is_one_tab_stop_with_arrow_roving() {
    let (mut tree, mut context) = tree(Size::uniform(100.0));
    let build = |ui: Ui<'_>| {
        let mut focus = None;
        let mut stack = ui.layout(Column);
        stop(&mut stack, 1, STOP, &mut focus);
        let mut group = stack.child().item(0.0).layout(Column);
        group.focus_group(FocusGroup::Vertical);
        for key in [10, 11, 12] {
            stop(&mut group, key, STOP, &mut focus);
        }
        drop(group);
        stop(&mut stack, 2, STOP, &mut focus);
        focused_key(focus)
    };
    render(&mut tree, &mut context, build);
    let mut key = |key, shift| send(&mut tree, &mut context, keyboard(key, shift), build);
    assert_eq!(key(Key::Tab, false), Some(1));
    assert_eq!(key(Key::Tab, false), Some(10));
    assert_eq!(key(Key::ArrowDown, false), Some(11));
    assert_eq!(key(Key::ArrowRight, false), Some(11), "the group is vertical");
    assert_eq!(key(Key::ArrowDown, false), Some(12));
    assert_eq!(key(Key::ArrowDown, false), Some(10), "arrows wrap");
    assert_eq!(key(Key::End, false), Some(12));
    assert_eq!(key(Key::Home, false), Some(10));
    assert_eq!(key(Key::ArrowUp, false), Some(12));
    // Tab leaves the group, and returns to where it was left
    assert_eq!(key(Key::Tab, false), Some(2));
    assert_eq!(key(Key::Tab, true), Some(12));
    assert_eq!(key(Key::Tab, true), Some(1));
}

#[test]
fn clearing_focus_wins_over_a_closing_trap() {
    let (mut tree, mut context) = tree(Size::uniform(100.0));
    let (open, clear) = (Cell::new(true), Cell::new(false));
    let build = |mut ui: Ui<'_>| {
        if clear.replace(false) {
            ui.clear_focus();
        }
        let mut focus = None;
        let mut stack = ui.layout(Column);
        stop(&mut stack, 1, STOP, &mut focus);
        if open.get() {
            let mut dialog = stack.child().item(0.0).layout(Column);
            dialog.focus_scope(FocusScope::Trap);
            stop(&mut dialog, 10, STOP, &mut focus);
        }
        focused_key(focus)
    };
    render(&mut tree, &mut context, build);
    assert_eq!(render(&mut tree, &mut context, build), Some(10));
    open.set(false);
    clear.set(true);
    render(&mut tree, &mut context, build);
    assert_eq!(render(&mut tree, &mut context, build), None);
}

#[test]
fn a_trap_without_stops_leaves_nothing_focused() {
    let (mut tree, mut context) = tree(Size::uniform(100.0));
    let open = Cell::new(false);
    let build = |ui: Ui<'_>| {
        let mut focus = None;
        let mut stack = ui.layout(Column);
        stop(&mut stack, 1, STOP, &mut focus);
        if open.get() {
            let mut dialog = stack.child().item(0.0).layout(Column);
            dialog.focus_scope(FocusScope::Trap);
        }
        focused_key(focus)
    };
    render(&mut tree, &mut context, build);
    assert_eq!(send(&mut tree, &mut context, keyboard(Key::Tab, false), build), Some(1));
    open.set(true);
    assert_eq!(send(&mut tree, &mut context, Input::None, build), None);
    // nothing to reach inside, and nothing behind the trap either
    assert_eq!(send(&mut tree, &mut context, keyboard(Key::Tab, false), build), None);
    open.set(false);
    assert_eq!(send(&mut tree, &mut context, Input::None, build), Some(1));
}

#[test]
fn nested_traps_unwind_in_order() {
    let (mut tree, mut context) = tree(Size::uniform(100.0));
    // 0 closed, 1 outer open, 2 both open
    let level = Cell::new(0);
    let build = |ui: Ui<'_>| {
        let mut focus = None;
        let mut stack = ui.layout(Column);
        stop(&mut stack, 1, STOP, &mut focus);
        if level.get() >= 1 {
            let mut outer = stack.child().item(0.0).layout(Column);
            outer.focus_scope(FocusScope::Trap);
            stop(&mut outer, 10, STOP, &mut focus);
            if level.get() >= 2 {
                let mut inner = outer.child().item(0.0).layout(Column);
                inner.focus_scope(FocusScope::Trap);
                stop(&mut inner, 20, STOP, &mut focus);
            }
        }
        focused_key(focus)
    };
    let mut settle = |level_now, input| {
        level.set(level_now);
        send(&mut tree, &mut context, input, build)
    };
    settle(0, Input::None);
    assert_eq!(settle(0, keyboard(Key::Tab, false)), Some(1));
    assert_eq!(settle(1, Input::None), Some(10));
    assert_eq!(settle(2, Input::None), Some(20));
    assert_eq!(
        settle(1, Input::None),
        Some(10),
        "the inner trap hands focus back to the outer"
    );
    assert_eq!(settle(0, Input::None), Some(1));
    // both opening in one frame, then both closing in one frame
    assert_eq!(settle(2, Input::None), Some(20));
    assert_eq!(settle(0, Input::None), Some(1));
}

#[test]
fn a_repeated_key_moves_focus_again_but_typing_shows_no_ring() {
    let (mut tree, mut context) = tree(Size::uniform(100.0));
    let build = |ui: Ui<'_>| {
        let mut focus = None;
        let mut stack = ui.layout(Column);
        stop(&mut stack, 1, STOP, &mut focus);
        stop(&mut stack, 2, STOP, &mut focus);
        focus
    };
    render(&mut tree, &mut context, build);
    let typing = Input::Key(KeyInput::new(Key::Character('x')));
    assert_eq!(send(&mut tree, &mut context, typing, build), None);
    let tab = keyboard(Key::Tab, false);
    assert_eq!(send(&mut tree, &mut context, tab, build), Some((1, true)));
    // the ring comes from navigating, and typing afterwards keeps it
    assert_eq!(
        send(
            &mut tree,
            &mut context,
            Input::Key(KeyInput::new(Key::Character('x'))),
            build
        ),
        Some((1, true))
    );
}

#[test]
fn a_later_description_can_remove_a_stop_and_semantics_collection_changes_nothing() {
    for collecting in [false, true] {
        let (mut tree, mut context) = tree(Size::uniform(100.0));
        tree.set_semantics(collecting);
        let build = |ui: Ui<'_>| {
            let mut focus = None;
            let mut stack = ui.layout(Column);
            stop(&mut stack, 1, STOP, &mut focus);
            {
                let mut ui = stack.child().key(Scope::ROOT, 2u32).item(0.0).ui();
                ui.semantics(Semantics::new(Role::Button).focusable(true));
                ui.semantics(Semantics::new(Role::Button).state(blit::SemanticState::DISABLED));
                ui.interact(Probe { claim_tab: false });
                ui.insert(Fill('s', Size::new(10.0, 10.0)));
            }
            stop(&mut stack, 3, STOP, &mut focus);
            focused_key(focus)
        };
        render(&mut tree, &mut context, build);
        let mut tab = || send(&mut tree, &mut context, keyboard(Key::Tab, false), build);
        assert_eq!(
            [tab(), tab(), tab()],
            [Some(1), Some(3), Some(1)],
            "collecting: {collecting}"
        );
    }
}

#[test]
fn an_inert_subtree_is_not_a_tab_stop_and_has_no_semantics() {
    let (mut tree, mut context) = tree(Size::uniform(100.0));
    tree.set_semantics(true);
    let build = |ui: Ui<'_>| {
        let mut focus = None;
        let mut stack = ui.layout(Column);
        stop(&mut stack, 1, STOP, &mut focus);
        {
            let mut ui = stack.child().key(Scope::ROOT, 2u32).item(0.0).ui();
            ui.inert();
            let mut inner = ui.layout(Column);
            stop(&mut inner, 5, STOP, &mut focus);
        }
        stop(&mut stack, 3, STOP, &mut focus);
        focused_key(focus)
    };
    render(&mut tree, &mut context, build);
    let mut tab = || send(&mut tree, &mut context, keyboard(Key::Tab, false), build);
    assert_eq!([tab(), tab(), tab()], [Some(1), Some(3), Some(1)]);
    let tree = tree.semantics().expect("semantics collected");
    let buttons = tree.nodes().filter(|node| node.role() == Role::Button).count();
    assert_eq!(buttons, 2, "the inert button is not described");
}
