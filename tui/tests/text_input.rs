use std::time::Duration;

use blit::{
    FrameInfo, Point, Size, Tree,
    input::{
        Input,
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
