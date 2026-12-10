use std::time::Duration;

use blit::{
    FrameInfo, Point, Size, Tree,
    input::{
        Input, InputMode,
        TouchPhase::{Down, Move, Up},
    },
};
use blit_tui::{
    RendererConfig, TuiContext, TuiRenderer, Ui,
    widgets::text_input::{TextInput, TextInputState},
};

#[test]
fn selection_ignores_other_contacts() {
    let mut context = TuiContext::new(TuiRenderer::new(RendererConfig::new().columns(20).rows(1)));
    let mut tree = Tree::default();
    let mut state = TextInputState::default();
    state.set_value("abcdefghij");
    let mut next = |input| {
        tree.build(
            &mut context,
            FrameInfo::new(Size::new(20, 1)),
            Duration::ZERO,
            input,
            |mut ui: Ui<'_>| {
                ui.focus();
                TextInput::new(&mut state).build(ui);
            },
        );
        tree.layout(&mut context);
        (state.cursor, state.anchor)
    };
    next(Input::None);
    for (id, phase, x, selection) in [
        (1, Down, 2, (2, 2)),
        (2, Down, 8, (2, 2)),
        (2, Move, 8, (2, 2)),
        (1, Move, 5, (5, 2)),
        (2, Move, 6, (5, 2)),
        (2, Up, 7, (5, 2)),
        (1, Up, 6, (6, 2)),
    ] {
        assert_eq!(
            next(Input::Touch {
                id,
                position: Point::new(x, 0),
                phase,
            }),
            selection
        );
    }
}

#[test]
fn line_moves_follow_visual_lines() {
    use blit::input::{Key, KeyInput};

    let mut context = TuiContext::new(TuiRenderer::new(RendererConfig::new().columns(6).rows(3)));
    let mut tree = Tree::default();
    let mut state = TextInputState::default();
    state.set_value("abc def ghi");
    let mut next = |state: &mut TextInputState, input| {
        tree.build(
            &mut context,
            FrameInfo::new(Size::new(6, 3)),
            Duration::ZERO,
            input,
            |mut ui: Ui<'_>| {
                ui.focus();
                TextInput::new(state).multiline(true).build(ui);
            },
        );
        tree.layout(&mut context);
        state.cursor
    };
    next(&mut state, Input::None);
    next(&mut state, Input::None);
    state.cursor = 5;
    state.anchor = 5;
    assert_eq!(next(&mut state, Input::Key(KeyInput::new(Key::Home))), 4);
    assert_eq!(next(&mut state, Input::Key(KeyInput::new(Key::End))), 7);
    state.cursor = 9;
    state.anchor = 9;
    assert_eq!(next(&mut state, Input::Key(KeyInput::new(Key::End))), 11);
    // a word wider than the line breaks where the next line starts so end keeps to the upper line
    state.set_value("abcdefgh ij");
    state.cursor = 2;
    state.anchor = 2;
    next(&mut state, Input::None);
    assert_eq!(next(&mut state, Input::Key(KeyInput::new(Key::End))), 6);
    assert!(state.upstream);
    assert_eq!(next(&mut state, Input::Key(KeyInput::new(Key::Home))), 0);
}

#[test]
fn single_line_scroll_clamps_to_text() {
    use blit::input::{Key, KeyInput};

    let mut context = TuiContext::new(TuiRenderer::new(RendererConfig::new().columns(5).rows(1)));
    let mut tree = Tree::default();
    let mut state = TextInputState::default();
    state.set_value("abcdefghij");
    let mut next = |state: &mut TextInputState, input| {
        tree.build(
            &mut context,
            FrameInfo::new(Size::new(5, 1)),
            Duration::ZERO,
            input,
            |mut ui: Ui<'_>| {
                ui.focus();
                TextInput::new(state).build(ui);
            },
        );
        tree.layout(&mut context);
        state.offset.x
    };
    next(&mut state, Input::None);
    next(&mut state, Input::None);
    assert_eq!(next(&mut state, Input::Key(KeyInput::new(Key::End))), 6);
    state.set_value("ab");
    assert_eq!(next(&mut state, Input::None), 0);
}

#[test]
fn text_inputs_describe_themselves_and_take_text_from_assistive_technology() {
    use blit::{Action, Actions, Id, Role, SemanticState, Value};

    let mut context = TuiContext::new(TuiRenderer::new(RendererConfig::new().columns(20).rows(1)));
    let mut tree = Tree::default();
    tree.set_semantics(true);
    let mut state = TextInputState::default();
    state.set_value("abc");
    let mut next = |state: &mut TextInputState, input| {
        tree.build(
            &mut context,
            FrameInfo::new(Size::new(20, 1)),
            Duration::ZERO,
            input,
            |ui: Ui<'_>| {
                TextInput::new(state).label("name").build(ui);
            },
        );
        tree.layout(&mut context);
        tree.semantics().map(|tree| {
            let root = tree.root();
            let value = match root.value() {
                Some(Value::Text(text)) => Some(text.to_string()),
                _ => None,
            };
            (
                root.role(),
                root.label().map(str::to_owned),
                value,
                root.actions(),
                root.focusable(),
                root.state(),
            )
        })
    };
    let (role, label, value, actions, focusable, state_flags) = next(&mut state, Input::None).unwrap();
    assert_eq!(
        (role, label.as_deref(), value.as_deref()),
        (Role::TextInput, Some("name"), Some("abc"))
    );
    assert_eq!(actions, Actions::FOCUS | Actions::SET_VALUE);
    assert!(focusable);
    assert_eq!(state_flags, SemanticState::NONE);
    let set = Input::Action {
        node: Id::ROOT,
        action: Action::SetText("hello".into()),
    };
    let (_, _, value, ..) = next(&mut state, set).unwrap();
    assert_eq!((state.value(), value.as_deref()), ("hello", Some("hello")));
    assert_eq!((state.cursor, state.anchor), (5, 5));
    // the action focuses the input without editing it
    let focus = Input::Action {
        node: Id::ROOT,
        action: Action::Focus,
    };
    next(&mut state, focus);
    assert_eq!(state.value(), "hello");
}

struct Harness {
    context: TuiContext,
    tree: Tree<TuiContext>,
    state: TextInputState,
    password: bool,
    mode: InputMode,
}

impl Harness {
    fn new(value: &str) -> Self {
        let mut state = TextInputState::default();
        state.set_value(value);
        let mut harness = Self {
            context: TuiContext::new(TuiRenderer::new(RendererConfig::new().columns(12).rows(1))),
            tree: Tree::default(),
            state,
            password: false,
            mode: InputMode::Text,
        };
        harness.next(Input::None);
        harness.next(Input::None);
        harness
    }

    fn next(&mut self, input: Input<i32>) -> String {
        let (state, password, mode) = (&mut self.state, self.password, self.mode);
        self.tree.build(
            &mut self.context,
            FrameInfo::new(Size::new(12, 1)),
            Duration::ZERO,
            input,
            |mut ui: Ui<'_>| {
                ui.focus();
                TextInput::new(state).password(password).input_mode(mode).build(ui);
            },
        );
        self.tree.layout(&mut self.context);
        self.context.renderer.begin_frame();
        self.tree.paint(
            &mut self.context,
            |cx, area, _| cx.renderer.push_clip(area),
            |cx| cx.renderer.pop_clip(),
        );
        self.context.renderer.end_frame();
        self.context.renderer.plain_text().trim_end().into()
    }
}

#[test]
fn password_masks_the_drawn_text() {
    let mut harness = Harness::new("");
    harness.password = true;
    harness.next(Input::Text("a\u{e9}".into()));
    assert_eq!(harness.next(Input::Text("z".into())), "\u{2022}\u{2022}\u{2022}");
    assert_eq!(harness.state.value(), "a\u{e9}z");
    assert_eq!(harness.tree.text_input().unwrap().caret.x, 3);
    assert!(harness.tree.text_input().unwrap().password);
}

#[test]
fn password_cut_and_word_moves_keep_the_secret() {
    use blit::input::{Key, KeyInput, Modifiers};

    let mut harness = Harness::new("one two");
    harness.password = true;
    let key = |key, modifiers| {
        let mut input = KeyInput::new(key);
        input.modifiers = modifiers;
        Input::Key(input)
    };
    harness.next(key(Key::Character('a'), Modifiers::CONTROL));
    harness.next(key(Key::Character('x'), Modifiers::CONTROL));
    assert_eq!(harness.state.value(), "one two");
    harness.next(key(Key::ArrowLeft, Modifiers::CONTROL));
    assert_eq!(harness.state.cursor, 0);
    harness.next(key(Key::ArrowRight, Modifiers::CONTROL));
    assert_eq!(harness.state.cursor, 7);
    harness.state.cursor = 0;
    harness.state.anchor = 0;
    harness.password = false;
    harness.next(key(Key::ArrowRight, Modifiers::CONTROL));
    assert_eq!(harness.state.cursor, 3);
}

#[test]
fn composition_draws_at_the_caret_until_committed() {
    let mut harness = Harness::new("ab");
    harness.state.cursor = 1;
    harness.state.anchor = 1;
    harness.mode = InputMode::Email;
    let drawn = harness.next(Input::Composition {
        text: "xyz".into(),
        cursor: Some((2, 2)),
    });
    assert_eq!(drawn, "axyzb");
    assert_eq!(harness.state.value(), "ab");
    let request = harness.tree.text_input().unwrap();
    assert_eq!((request.caret.x, request.mode), (3, InputMode::Email));
    let drawn = harness.next(Input::Text("Q".into()));
    assert_eq!(drawn, "aQb");
    assert_eq!(harness.state.preedit(), None);
    assert_eq!(harness.state.cursor, 2);
}

#[test]
fn text_input_is_requested_only_while_focused() {
    let mut harness = Harness::new("ab");
    assert!(harness.tree.text_input().is_some());
    let state = &mut harness.state;
    for clear in [true, false] {
        harness.tree.build(
            &mut harness.context,
            FrameInfo::new(Size::new(12, 1)),
            Duration::ZERO,
            Input::None,
            |mut ui: Ui<'_>| {
                if clear {
                    ui.clear_focus();
                }
                TextInput::new(state).build(ui);
            },
        );
        harness.tree.layout(&mut harness.context);
    }
    assert_eq!(harness.tree.text_input(), None);
}

#[test]
fn password_ignores_compositions_and_hides_its_value() {
    let mut harness = Harness::new("pw");
    harness.password = true;
    let drawn = harness.next(Input::Composition {
        text: "xyz".into(),
        cursor: None,
    });
    assert_eq!(drawn, "\u{2022}\u{2022}");
    assert_eq!(harness.state.preedit(), None);
    let request = harness.tree.text_input().unwrap();
    assert_eq!(request.value, "");
    harness.password = false;
    harness.next(Input::None);
    let request = harness.tree.text_input().unwrap();
    assert_eq!((request.value.as_str(), request.selection), ("pw", (0, 0)));
}

#[test]
fn request_names_the_focused_input_and_its_selection() {
    let mut harness = Harness::new("hello");
    harness.state.cursor = 4;
    harness.state.anchor = 1;
    harness.next(Input::None);
    let request = harness.tree.text_input().unwrap();
    assert_eq!((request.value.as_str(), request.selection), ("hello", (1, 4)));
    let id = request.id;
    harness.next(Input::None);
    assert_eq!(harness.tree.text_input().unwrap().id, id);
}

#[test]
fn editing_ends_a_composition() {
    use blit::input::{Key, KeyInput};

    let mut harness = Harness::new("ab");
    harness.state.cursor = 2;
    harness.state.anchor = 2;
    harness.next(Input::Composition {
        text: "x".into(),
        cursor: None,
    });
    assert_eq!(harness.state.preedit(), Some("x"));
    harness.next(Input::Key(KeyInput::new(Key::Backspace)));
    assert_eq!(harness.state.preedit(), None);
    assert_eq!(harness.state.value(), "a");
}

#[test]
fn password_inputs_are_marked_and_keep_their_value_from_assistive_technology() {
    use blit::SemanticState;

    let mut context = TuiContext::new(TuiRenderer::new(RendererConfig::new().columns(20).rows(1)));
    let mut tree = Tree::default();
    tree.set_semantics(true);
    let mut state = TextInputState::default();
    state.set_value("secret");
    tree.build(
        &mut context,
        FrameInfo::new(Size::new(20, 1)),
        Duration::ZERO,
        Input::None,
        |ui: Ui<'_>| {
            TextInput::new(&mut state).password(true).label("pin").build(ui);
        },
    );
    tree.layout(&mut context);
    let semantics = tree.semantics().unwrap();
    let root = semantics.root();
    assert_eq!(root.state(), SemanticState::PASSWORD);
    assert!(root.value().is_none());
    assert_eq!(root.label(), Some("pin"));
}
