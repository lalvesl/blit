use super::*;

const TICK: Duration = Duration::from_millis(100);

#[derive(Clone, Copy)]
struct Watch;

impl<C: Context> blit::Interact<C> for Watch {
    type State = ();
    type Response = bool;

    fn update(&self, _: &mut (), cx: &mut blit::InteractCx<'_, C::Scalar>) -> bool {
        cx.hovered()
    }
}

/// a node with an interval, `grow` makes it taller on every tick
fn page(ui: Ui<'_>, grow: bool) {
    let mut root = ui.layout(Column);
    let mut node = root.child().item(0.0).ui();
    // an interactive node: its flag is set when the layout resolves
    node.interact(Watch);
    let ticks = node.interval(TICK).count();
    let height = if grow { 10.0 + ticks as f32 } else { 10.0 };
    node.insert(Fill('t', Size::new(20.0, height)));
}

fn frame(tree: &mut Tree<TestContext>, context: &mut TestContext, at: Duration, input: Input<f32>, grow: bool) {
    render_inputs(tree, context, at, [input], |ui| page(ui, grow));
}

/// builds until the tree stops asking, returns how many builds that took
fn settle(tree: &mut Tree<TestContext>, context: &mut TestContext, at: Duration, grow: bool) -> usize {
    let mut frames = 0;
    while tree.has_pending_redraw() {
        frame(tree, context, at, Input::None, grow);
        frames += 1;
        assert!(frames < 10, "never settles");
    }
    frames
}

#[test]
fn a_tick_that_changes_nothing_costs_one_frame() {
    let (mut tree, mut context) = tree(Size::new(40.0, 40.0));
    frame(&mut tree, &mut context, Duration::ZERO, Input::None, false);
    settle(&mut tree, &mut context, Duration::ZERO, false);
    assert_eq!(tree.next_timer_deadline(), Some(TICK));
    // the timer wakes the host: one build, and no settling build after it
    frame(&mut tree, &mut context, TICK, Input::None, false);
    assert!(!tree.has_pending_redraw(), "nothing moved, nothing to settle");
    assert_eq!(tree.next_timer_deadline(), Some(TICK * 2));
}

#[test]
fn a_tick_that_changes_the_layout_still_settles() {
    let (mut tree, mut context) = tree(Size::new(40.0, 40.0));
    frame(&mut tree, &mut context, Duration::ZERO, Input::None, true);
    settle(&mut tree, &mut context, Duration::ZERO, true);
    frame(&mut tree, &mut context, TICK, Input::None, true);
    assert!(
        tree.has_pending_redraw(),
        "the node grew, interactions bind to the new layout"
    );
    assert_eq!(settle(&mut tree, &mut context, TICK, true), 1);
}

#[test]
fn input_always_settles() {
    let (mut tree, mut context) = tree(Size::new(40.0, 40.0));
    frame(&mut tree, &mut context, Duration::ZERO, Input::None, false);
    settle(&mut tree, &mut context, Duration::ZERO, false);
    let at = Point::new(5.0, 5.0);
    frame(
        &mut tree,
        &mut context,
        Duration::ZERO,
        Input::MouseDown {
            position: at,
            button: MouseButton::Primary,
            modifiers: Modifiers::NONE,
        },
        false,
    );
    assert!(tree.has_pending_redraw());
}

#[test]
fn a_hover_that_changes_nothing_else_does_not_settle() {
    let (mut tree, mut context) = tree(Size::new(40.0, 40.0));
    frame(&mut tree, &mut context, Duration::ZERO, Input::None, false);
    settle(&mut tree, &mut context, Duration::ZERO, false);
    let move_to = |x| Input::MouseMove {
        position: Point::new(x, 5.0),
        modifiers: Modifiers::NONE,
    };
    frame(&mut tree, &mut context, Duration::ZERO, move_to(5.0), false);
    assert!(
        !tree.has_pending_redraw(),
        "the node was entered, the tree is as it was"
    );
    frame(&mut tree, &mut context, Duration::ZERO, Input::MouseLeave, false);
    assert!(!tree.has_pending_redraw());
    // a layout change with the move still settles
    frame(&mut tree, &mut context, TICK, Input::None, true);
    settle(&mut tree, &mut context, TICK, true);
    frame(&mut tree, &mut context, TICK, Input::None, true);
    settle(&mut tree, &mut context, TICK * 2, true);
    frame(&mut tree, &mut context, TICK * 2, move_to(6.0), true);
    assert!(tree.has_pending_redraw(), "the node grew with the move");
}

#[test]
fn a_resize_settles() {
    let (mut tree, mut context) = tree(Size::new(40.0, 40.0));
    frame(&mut tree, &mut context, Duration::ZERO, Input::None, false);
    settle(&mut tree, &mut context, Duration::ZERO, false);
    context.info = FrameInfo::new(Size::new(50.0, 40.0));
    frame(&mut tree, &mut context, Duration::ZERO, Input::None, false);
    assert!(tree.has_pending_redraw());
}

#[derive(Clone, Copy, PartialEq)]
enum Change {
    Nothing,
    Focus,
    Inert,
}

/// the same interactive node every frame, which a tick marks inert or asks to focus
fn changing(ui: Ui<'_>, change: Change) -> bool {
    let mut root = ui.layout(Column);
    let mut node = root.child().item(0.0).ui();
    node.interact(Watch);
    let ticks = node.interval(TICK).count();
    match change {
        Change::Focus if ticks >= 1 => node.focus(),
        Change::Inert if ticks >= 1 => {
            node.inert();
        }
        _ => {}
    }
    node.insert(Fill('t', Size::new(20.0, 10.0)));
    node.focused()
}

fn tick_after(change: Change) -> (bool, bool) {
    let (mut tree, mut context) = tree(Size::new(40.0, 40.0));
    let build = |tree: &mut Tree<TestContext>, context: &mut TestContext, at| {
        render_inputs(tree, context, at, [Input::None], |ui| changing(ui, change))
    };
    build(&mut tree, &mut context, Duration::ZERO);
    while tree.has_pending_redraw() {
        build(&mut tree, &mut context, Duration::ZERO);
    }
    let on_tick = build(&mut tree, &mut context, TICK);
    let pending = tree.has_pending_redraw();
    let after = if pending {
        build(&mut tree, &mut context, TICK)
    } else {
        on_tick
    };
    (pending, after)
}

#[test]
fn a_tick_that_changes_nothing_but_asks_nothing_does_not_settle() {
    assert_eq!(tick_after(Change::Nothing), (false, false));
}

#[test]
fn a_tick_that_moves_focus_settles_and_focus_shows_without_new_input() {
    let (pending, focused) = tick_after(Change::Focus);
    assert!(pending, "focus moved, the next build shows it");
    assert!(focused, "the settling build sees the node focused");
}

#[test]
fn a_tick_that_makes_a_node_inert_settles() {
    let (pending, _) = tick_after(Change::Inert);
    assert!(pending, "hit testing changed with the same nodes and places");
}
