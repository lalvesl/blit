use core::time::Duration;

use blit::{
    Point, Rect, Ui,
    input::{Input, Key, MouseButton, TouchPhase},
};
use unicode_segmentation::UnicodeSegmentation;

use crate::{Clipboard, Context, interact};

/// presses closer than this in time and place extend a click run
const MULTI_CLICK_WINDOW: Duration = Duration::from_millis(500);

/// the selection in static text
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub cursor: usize,
    pub anchor: usize,
    click: Option<Click>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Click {
    time: Duration,
    offset: usize,
    count: u8,
}

impl State {
    pub fn new() -> Self {
        Self::default()
    }

    /// the selected byte range, empty when nothing is selected
    pub fn range(&self) -> (usize, usize) {
        (self.cursor.min(self.anchor), self.cursor.max(self.anchor))
    }

    pub fn selected<'a>(&self, text: &'a str) -> &'a str {
        let (start, end) = self.range();
        let start = text.floor_char_boundary(start);
        &text[start..text.floor_char_boundary(end).max(start)]
    }

    pub fn select_all(&mut self, text: &str) {
        self.anchor = 0;
        self.cursor = text.len();
    }

    pub fn clear(&mut self) {
        self.anchor = self.cursor;
        self.click = None;
    }

    /// counts a press at `offset`, selecting the word under a double click and the line under a triple click
    fn press(&mut self, text: &str, offset: usize, extend: bool, now: Duration) {
        let count = match self.click {
            Some(click) if !extend && now.saturating_sub(click.time) < MULTI_CLICK_WINDOW && click.offset == offset => {
                click.count % 3 + 1
            }
            _ => 1,
        };
        self.click = Some(Click {
            time: now,
            offset,
            count,
        });
        match count {
            1 => {
                self.cursor = offset;
                if !extend {
                    self.anchor = offset;
                }
            }
            2 => (self.anchor, self.cursor) = word_at(text, offset),
            _ => (self.anchor, self.cursor) = line_at(text, offset),
        }
    }
}

/// drives selection by pointer, select all, and copy for static text
///
/// `offset_at` maps a position in the text's area to a byte offset. returns whether the text has focus
pub fn drive<C: Context + Clipboard>(
    ui: &mut Ui<'_, C>,
    state: &mut State,
    text: &str,
    offset_at: impl FnOnce(&mut C, Rect<C::Scalar>, Point<C::Scalar>) -> usize,
) -> bool {
    let press = ui.interact(interact::press());
    let focused = ui.interact(interact::focus());
    let drag = ui.interact(interact::drag());
    let command = ui.interact(
        interact::keyboard(|event| match event {
            blit::KeyboardEvent::Key(key) if key.pressed => {
                let shortcut = if cfg!(target_os = "macos") {
                    key.modifiers.super_key()
                } else {
                    key.modifiers.control()
                };
                match key.key {
                    Key::Character('a' | 'A') if shortcut => Some(true),
                    Key::Character('c' | 'C') if shortcut => Some(false),
                    _ => None,
                }
            }
            _ => None,
        })
        .require_focus(true),
    );
    state.cursor = text.floor_char_boundary(state.cursor);
    state.anchor = text.floor_char_boundary(state.anchor);
    if focused {
        match command {
            Some(true) => state.select_all(text),
            Some(false) => {
                let selected = state.selected(text);
                if !selected.is_empty() {
                    ui.context_mut().copy(selected);
                }
            }
            None => {}
        }
    }
    let now = ui.time();
    let pointer = if press.activated {
        match ui.input() {
            Input::MouseDown {
                position,
                button: MouseButton::Primary,
                modifiers,
            } => Some((*position, modifiers.shift())),
            Input::Touch {
                position,
                phase: TouchPhase::Down,
                ..
            } => Some((*position, false)),
            _ => None,
        }
    } else {
        None
    };
    let area = ui.area();
    if let (Some(area), Some((position, extend))) = (area, pointer) {
        let offset = offset_at(ui.context_mut(), area, position);
        state.press(text, offset, extend, now);
    } else if let Some(area) = area
        && (drag.active || drag.released)
        && state.click.is_some_and(|click| click.count == 1)
    {
        state.cursor = offset_at(ui.context_mut(), area, drag.position);
    } else if !focused && !press.activated && !drag.active {
        state.clear();
    }
    focused
}

/// the word, or the run of spaces, around `offset`
fn word_at(text: &str, offset: usize) -> (usize, usize) {
    let offset = text.floor_char_boundary(offset);
    text.split_word_bound_indices()
        .map(|(start, segment)| (start, start + segment.len()))
        .find(|&(_, end)| offset < end)
        .or_else(|| {
            text.split_word_bound_indices()
                .next_back()
                .map(|(start, s)| (start, start + s.len()))
        })
        .unwrap_or((0, 0))
}

/// the line, without its break, around `offset`
fn line_at(text: &str, offset: usize) -> (usize, usize) {
    let offset = text.floor_char_boundary(offset);
    let start = text[..offset].rfind('\n').map_or(0, |index| index + 1);
    let end = text[offset..].find('\n').map_or(text.len(), |index| offset + index);
    (start, end)
}
