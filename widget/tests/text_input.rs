use std::time::Duration;

use blit::{
    KeyboardEvent,
    input::{Key, KeyInput, Modifiers},
};
use blit_widget::text_input::{Edit, MASK, Map, State, default_keymap};

fn state(value: &str) -> State<f32> {
    let mut state = State::new();
    state.set_value(value);
    state
}

fn apply(state: &mut State<f32>, edit: Edit) {
    state.update(Some(edit), "", false, Duration::ZERO);
}

#[test]
fn word_moves_skip_spaces_and_punctuation() {
    let mut state = state("hello, big  world");
    for end in [5, 6, 10, 17] {
        apply(&mut state, Edit::MoveWordRight { extend: false });
        assert_eq!(state.cursor, end);
    }
    for start in [12, 7, 5, 0] {
        apply(&mut state, Edit::MoveWordLeft { extend: false });
        assert_eq!(state.cursor, start);
    }
}

#[test]
fn word_moves_extend_the_selection() {
    let mut state = state("one two");
    apply(&mut state, Edit::MoveWordRight { extend: true });
    apply(&mut state, Edit::MoveWordRight { extend: true });
    assert_eq!(state.selected_text(), "one two");
}

#[test]
fn word_deletes_remove_to_the_boundary() {
    let mut state = state("one two three");
    state.cursor = 7;
    state.anchor = 7;
    apply(&mut state, Edit::DeleteWordBackward);
    assert_eq!(state.value(), "one  three");
    apply(&mut state, Edit::DeleteWordForward);
    assert_eq!(state.value(), "one ");
}

#[test]
fn word_moves_respect_graphemes() {
    let mut state = state("caf\u{e9} \u{1f468}\u{200d}\u{1f469} x");
    apply(&mut state, Edit::MoveWordRight { extend: false });
    assert_eq!(state.cursor, "caf\u{e9}".len());
    apply(&mut state, Edit::MoveWordLeft { extend: false });
    assert_eq!(state.cursor, 0);
}

#[test]
fn control_and_alt_arrows_move_by_word() {
    let key = |modifiers| {
        let mut key = KeyInput::new(Key::ArrowRight);
        key.modifiers = modifiers;
        default_keymap(KeyboardEvent::Key(key), false)
    };
    let word = Some(Edit::MoveWordRight { extend: false });
    assert_eq!(key(Modifiers::CONTROL), word);
    if !cfg!(target_os = "macos") {
        assert_eq!(key(Modifiers::ALT), word);
    }
    let mut backspace = KeyInput::new(Key::Backspace);
    backspace.modifiers = Modifiers::ALT;
    if !cfg!(target_os = "macos") {
        assert_eq!(
            default_keymap(KeyboardEvent::Key(backspace), false),
            Some(Edit::DeleteWordBackward)
        );
    }
}

#[test]
fn password_map_masks_every_grapheme() {
    let state = state("a\u{1f468}\u{200d}\u{1f469}b");
    let map = Map::new(&state, true);
    assert_eq!(map.text(&state), format!("{MASK}{MASK}{MASK}"));
    let width = MASK.len_utf8();
    let family = "a\u{1f468}\u{200d}\u{1f469}".len();
    assert_eq!(map.to_display(&state, family), 2 * width);
    assert_eq!(map.from_display(&state, 2 * width), family);
    assert_eq!(map.from_display(&state, 9 * width), state.value().len());
    assert_eq!(Map::new(&state, false).text(&state), state.value());
}

#[test]
fn preedit_is_spliced_at_the_caret() {
    let mut state = state("abcd");
    state.cursor = 2;
    state.anchor = 2;
    state.set_preedit("\u{4e2d}\u{6587}", Some((3, 3)));
    let map = Map::new(&state, false);
    assert_eq!(map.text(&state), "ab\u{4e2d}\u{6587}cd");
    assert_eq!(map.preedit_range(&state), Some(2..8));
    assert_eq!(map.caret(&state), 5);
    assert_eq!(map.to_display(&state, 4), 10);
    assert_eq!(map.from_display(&state, 10), 4);
    assert_eq!(map.from_display(&state, 5), 2);
    assert_eq!(state.value(), "abcd");
    let selection = map.selection(&state);
    assert_eq!(selection.0, selection.1);
}

#[test]
fn preedit_masks_around_but_not_inside() {
    let mut state = state("ab");
    state.cursor = 1;
    state.anchor = 1;
    state.set_preedit("xy", None);
    let map = Map::new(&state, true);
    assert_eq!(map.text(&state), format!("{MASK}xy{MASK}"));
    assert_eq!(map.caret(&state), MASK.len_utf8() + 2);
}

#[test]
fn commit_replaces_the_preedit() {
    let mut state = state("ab");
    state.cursor = 1;
    state.anchor = 1;
    state.set_preedit("zh", Some((2, 2)));
    state.update(Some(Edit::Insert), "\u{4e2d}", false, Duration::ZERO);
    assert_eq!(state.preedit(), None);
    assert_eq!(state.value(), "a\u{4e2d}b");
    state.set_preedit("x", None);
    state.set_preedit("", None);
    assert_eq!(state.preedit(), None);
}

#[test]
fn preedit_keeps_its_start_while_it_changes() {
    let mut state = state("ab");
    state.cursor = 1;
    state.anchor = 1;
    state.set_preedit("n", None);
    state.set_preedit("ni", None);
    assert_eq!(Map::new(&state, false).text(&state), "anib");
}
