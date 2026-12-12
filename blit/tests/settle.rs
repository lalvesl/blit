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
        Input::MouseMove {
            position: at,
            modifiers: Modifiers::NONE,
        },
        false,
    );
    assert!(tree.has_pending_redraw());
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
