//! a mouse move draws a frame only when something can tell, see `Tree::pointer_move_needs_frame`

use super::*;

#[derive(Clone, Copy)]
struct Over;

impl<C: Context> Interact<C> for Over {
    type State = ();
    type Response = bool;

    fn update(&self, _: &mut (), cx: &mut InteractCx<'_, C::Scalar>) -> bool {
        cx.hovered()
    }
}

#[derive(Clone, Copy)]
struct Follow;

impl<C: Context> Interact<C> for Follow {
    type State = ();
    type Response = bool;

    const TRACK: bool = true;

    fn update(&self, _: &mut (), cx: &mut InteractCx<'_, C::Scalar>) -> bool {
        cx.hovered()
    }
}

#[derive(Clone, Copy, Default)]
struct Page {
    /// the third node follows the pointer
    follow: bool,
}

/// what the app saw in its latest build
#[derive(Clone, Copy, Default, PartialEq, Debug)]
struct Seen {
    hovered: [bool; 3],
    mouse: Option<Point<f32>>,
    waited: bool,
}

/// the frame loop of a host: a move asks the tree, the frames that follow run until the tree settles or sleeps
struct Host {
    tree: Tree<TestContext>,
    context: TestContext,
    page: Page,
    time: Duration,
    frames: usize,
    /// the moves that were built
    built: usize,
    seen: Seen,
}

const DELAY: Duration = Duration::from_millis(500);

impl Host {
    fn new(page: Page) -> Self {
        let (tree, context) = tree(Size::new(100.0, 100.0));
        let mut host = Self {
            tree,
            context,
            page,
            time: Duration::ZERO,
            frames: 0,
            built: 0,
            seen: Seen::default(),
        };
        host.frame(Input::None);
        host.run();
        host.frames = 0;
        host
    }

    fn frame(&mut self, input: Input<f32>) {
        let page = self.page;
        let mut seen = Seen::default();
        render_inputs(&mut self.tree, &mut self.context, self.time, [input], |ui| {
            seen.mouse = ui.mouse_position();
            let mut root = ui.layout(Column);
            for index in 0..3 {
                let mut node = root.child().item(0.0).ui();
                if index == 2 && page.follow {
                    seen.hovered[index] = node.interact(Follow);
                } else {
                    seen.hovered[index] = node.interact(Over);
                }
                if index == 1 {
                    // like a tooltip: starts when the hover starts, stops when it ends
                    seen.waited = seen.hovered[index] && node.timer(DELAY).count() >= 1;
                }
                node.insert(Fill('a', Size::new(20.0, 20.0)));
            }
        });
        self.seen = seen;
        self.frames += 1;
    }

    /// builds until nothing is pending, then returns
    fn run(&mut self) {
        let mut guard = 0;
        while self.tree.has_pending_redraw() || self.tree.next_timer_deadline().is_some_and(|due| due <= self.time) {
            self.frame(Input::None);
            guard += 1;
            assert!(guard < 10);
        }
    }

    fn pointer(&mut self, x: f32, y: f32) {
        let position = Point::new(x, y);
        if self.tree.pointer_move_needs_frame(position) {
            self.built += 1;
            self.frame(Input::MouseMove {
                position,
                modifiers: Modifiers::NONE,
            });
        }
        self.run();
    }

    fn input(&mut self, input: Input<f32>) {
        self.frame(input);
        self.run();
    }

    fn at(&mut self, millis: u64) {
        self.time = Duration::from_millis(millis);
        self.run();
    }
}

/// the first node is 20 high, the second from 20 to 40, the third from 40 to 60, nothing below 60 or right of 20
#[test]
fn walking_over_empty_space_and_over_one_button_draws_nothing() {
    let mut host = Host::new(Page::default());
    host.pointer(70.0, 90.0);
    assert_eq!(host.frames, 0, "no widget there, no widget before");
    for step in 0..30 {
        host.pointer(50.0 + step as f32, 70.0 + (step % 7) as f32);
    }
    assert_eq!(host.frames, 0);
    // the position was kept all the same
    host.at(1);
    host.input(Input::None);
    assert_eq!(host.seen.mouse, Some(Point::new(79.0, 70.0 + 29.0 % 7.0)));
    // onto a button: one frame, along it: none
    host.frames = 0;
    host.pointer(5.0, 5.0);
    assert_eq!(
        host.frames, 1,
        "entering draws exactly one frame, no settling build after it"
    );
    assert!(host.seen.hovered[0]);
    for step in 0..15 {
        host.pointer(5.0 + step as f32, 2.0 + step as f32);
    }
    assert_eq!(host.frames, 1);
}

#[test]
fn entering_and_leaving_a_button_is_one_frame_each() {
    let mut host = Host::new(Page::default());
    host.pointer(5.0, 25.0);
    assert_eq!((host.frames, host.seen.hovered), (1, [false, true, false]));
    host.pointer(10.0, 30.0);
    assert_eq!(host.frames, 1);
    host.pointer(10.0, 90.0);
    assert_eq!((host.frames, host.seen.hovered), (2, [false; 3]));
    host.pointer(10.0, 5.0);
    assert_eq!((host.frames, host.seen.hovered), (3, [true, false, false]));
    // from one button straight onto the next
    host.pointer(10.0, 45.0);
    assert_eq!((host.frames, host.seen.hovered), (4, [false, false, true]));
    // the window is left
    host.input(Input::MouseLeave);
    assert_eq!(host.frames, 5);
    assert_eq!(host.seen.hovered, [false; 3]);
    assert!(!host.tree.has_pending_redraw());
    // a first move after that over nothing draws nothing
    host.pointer(90.0, 90.0);
    assert_eq!(host.frames, 5);
}

#[test]
fn a_pressed_button_draws_every_move() {
    let mut host = Host::new(Page::default());
    host.pointer(5.0, 5.0);
    host.frames = 0;
    host.input(Input::MouseDown {
        position: Point::new(5.0, 5.0),
        button: MouseButton::Primary,
        modifiers: Modifiers::NONE,
    });
    let pressed = host.frames;
    host.built = 0;
    for step in 0..5 {
        host.pointer(6.0 + step as f32, 6.0);
        assert_eq!(host.built, step + 1, "a live contact");
    }
    // and outside the button, over nothing
    host.pointer(90.0, 90.0);
    assert_eq!(host.built, 6);
    host.input(Input::MouseUp {
        position: Point::new(90.0, 90.0),
        button: MouseButton::Primary,
        modifiers: Modifiers::NONE,
        leave: false,
    });
    assert!(pressed >= 1);
    host.frames = 0;
    host.pointer(91.0, 91.0);
    assert_eq!(host.frames, 0, "released, quiet again");
}

#[test]
fn a_continuous_wheel_sequence_draws_every_move() {
    let mut host = Host::new(Page::default());
    host.input(Input::Scroll {
        position: Point::new(90.0, 90.0),
        delta: Point::new(0.0, 1.0),
        modifiers: Modifiers::NONE,
        continuous: true,
        phase: ScrollPhase::Started,
    });
    host.built = 0;
    host.pointer(91.0, 90.0);
    assert_eq!(host.built, 1);
    host.input(Input::Scroll {
        position: Point::new(91.0, 90.0),
        delta: Point::ZERO,
        modifiers: Modifiers::NONE,
        continuous: true,
        phase: ScrollPhase::Ended,
    });
    host.frames = 0;
    host.pointer(92.0, 90.0);
    assert_eq!(host.frames, 0);
}

#[test]
fn a_tracking_widget_draws_every_move_over_it() {
    let mut host = Host::new(Page { follow: true });
    host.pointer(5.0, 45.0);
    assert_eq!(host.frames, 1);
    for step in 1..=10 {
        host.pointer(5.0 + step as f32, 45.0);
        assert_eq!(host.frames, 1 + step);
        assert_eq!(host.seen.mouse, Some(Point::new(5.0 + step as f32, 45.0)));
    }
    // not over it: no
    host.frames = 0;
    host.pointer(5.0, 5.0);
    assert_eq!(host.frames, 1, "left the tracking widget for a button");
    host.pointer(6.0, 5.0);
    assert_eq!(host.frames, 1, "and the other widgets still do not draw");
}

#[test]
fn a_hover_timer_starts_with_the_hover_and_still_fires() {
    let mut host = Host::new(Page::default());
    host.pointer(5.0, 25.0);
    assert!(!host.seen.waited);
    assert_eq!(host.tree.next_timer_deadline(), Some(DELAY));
    // the pointer keeps moving on the node, with no frames
    host.time = Duration::from_millis(200);
    host.pointer(8.0, 26.0);
    host.pointer(9.0, 27.0);
    assert_eq!(host.frames, 1);
    host.at(500);
    assert!(host.seen.waited, "the tooltip appears");
    assert_eq!(host.frames, 2);
    // leaving puts it away, and coming back starts it over
    host.pointer(90.0, 90.0);
    assert!(!host.seen.waited);
    host.time = Duration::from_millis(600);
    host.pointer(5.0, 25.0);
    assert!(!host.seen.waited);
    host.at(1099);
    assert!(!host.seen.waited);
    host.at(1100);
    assert!(host.seen.waited);
}

#[test]
fn a_click_after_moves_without_frames_hits_where_the_pointer_is() {
    let mut host = Host::new(Page::default());
    host.pointer(90.0, 90.0);
    host.pointer(70.0, 80.0);
    host.pointer(10.0, 30.0);
    host.frames = 0;
    // a press carries its own position and lands on the second node
    host.input(Input::MouseDown {
        position: Point::new(10.0, 30.0),
        button: MouseButton::Primary,
        modifiers: Modifiers::NONE,
    });
    assert_eq!(host.seen.hovered, [false, true, false]);
    host.input(Input::MouseUp {
        position: Point::new(10.0, 30.0),
        button: MouseButton::Primary,
        modifiers: Modifiers::NONE,
        leave: false,
    });
    // and one without a move first still sees the position the skipped moves left
    host.pointer(10.0, 50.0);
    host.pointer(11.0, 51.0);
    host.input(Input::None);
    assert_eq!(host.seen.mouse, Some(Point::new(11.0, 51.0)));
    assert_eq!(host.seen.hovered, [false, false, true]);
}

#[test]
fn a_frame_for_another_reason_reads_the_latest_position() {
    let mut host = Host::new(Page::default());
    host.pointer(5.0, 5.0);
    // the node moves away under the pointer: moves over the place it left do not matter, the next frame is right
    host.pointer(6.0, 6.0);
    host.tree.request_frame();
    host.run();
    assert_eq!(host.seen.mouse, Some(Point::new(6.0, 6.0)));
    assert!(host.seen.hovered[0]);
}
