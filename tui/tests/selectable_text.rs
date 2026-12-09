use std::time::Duration;

use blit::{
    FrameInfo, Point, Size, Tree,
    input::{Input, Modifiers, MouseButton},
};
use blit_tui::{
    RendererConfig, TuiContext, TuiRenderer, Ui,
    widgets::selectable_text::{SelectableText, SelectableTextState},
};

struct Harness {
    context: TuiContext,
    tree: Tree<TuiContext>,
    state: SelectableTextState,
    time: Duration,
}

impl Harness {
    fn new() -> Self {
        let mut harness = Self {
            context: TuiContext::new(TuiRenderer::new(RendererConfig::new().columns(14).rows(2))),
            tree: Tree::default(),
            state: SelectableTextState::default(),
            time: Duration::ZERO,
        };
        harness.next(Input::None);
        harness.next(Input::None);
        harness
    }

    fn next(&mut self, input: Input<i32>) -> (usize, usize) {
        let state = &mut self.state;
        self.tree.build(
            &mut self.context,
            FrameInfo::new(Size::new(14, 2)),
            self.time,
            input,
            |ui: Ui<'_>| SelectableText::new(state, "hello big\nworld").build(ui),
        );
        self.tree.layout(&mut self.context);
        self.state.range()
    }

    fn click(&mut self, x: i32, y: i32, shift: bool) -> (usize, usize) {
        let position = Point::new(x, y);
        let modifiers = Modifiers::new(shift, false, false, false);
        let range = self.next(Input::MouseDown {
            position,
            button: MouseButton::Primary,
            modifiers,
        });
        self.next(Input::MouseUp {
            position,
            button: MouseButton::Primary,
            modifiers,
            leave: false,
        });
        self.time += Duration::from_millis(100);
        range
    }
}

#[test]
fn drag_selects_a_range() {
    let mut harness = Harness::new();
    harness.next(Input::MouseDown {
        position: Point::new(1, 0),
        button: MouseButton::Primary,
        modifiers: Modifiers::NONE,
    });
    for x in [4, 7] {
        harness.next(Input::MouseMove {
            position: Point::new(x, 0),
            modifiers: Modifiers::NONE,
        });
    }
    let range = harness.next(Input::MouseUp {
        position: Point::new(7, 0),
        button: MouseButton::Primary,
        modifiers: Modifiers::NONE,
        leave: false,
    });
    assert_eq!(range, (1, 7));
    assert_eq!(harness.state.selected("hello big\nworld"), "ello b");
}

#[test]
fn double_click_selects_a_word_and_triple_a_line() {
    let mut harness = Harness::new();
    assert_eq!(harness.click(7, 0, false), (7, 7));
    assert_eq!(harness.click(7, 0, false), (6, 9));
    assert_eq!(harness.click(7, 0, false), (0, 9));
    assert_eq!(harness.click(7, 0, false), (7, 7));
    harness.time += Duration::from_secs(2);
    assert_eq!(harness.click(7, 0, false), (7, 7));
}

#[test]
fn shift_click_extends_and_second_line_selects() {
    let mut harness = Harness::new();
    harness.click(2, 0, false);
    assert_eq!(harness.click(4, 0, true), (2, 4));
    harness.time += Duration::from_secs(2);
    assert_eq!(harness.click(1, 1, false), (11, 11));
}

#[test]
fn shift_click_does_not_count_as_a_multi_click() {
    let mut harness = Harness::new();
    harness.click(7, 0, false);
    assert_eq!(harness.click(7, 0, true), (7, 7));
}
