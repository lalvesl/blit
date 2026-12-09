# RFC 0008 — Text editing: selection, IME, password, bidi

|                |                                          |
| -------------- | ---------------------------------------- |
| **Status**     | PLANNED                                  |
| **Area**       | `gui`, `gui/widget`, `widget`, `desktop`, `gui/text-parley` |
| **Branch**     | `feat/text-editing` (base `rfc/roadmap`) |
| **Depends on** | 0001 |
| **Created**    | 2026-12-08                               |

## Summary

Bring text handling up to what users expect: selectable and copyable static
text, IME composition shown in place, password fields, word-wise navigation,
and caret movement that respects right-to-left text.

## Motivation

- `TextInput` (`gui/widget/src/text_input.rs`, `widget/src/text_input.rs`)
  has caret, selection and clipboard, but no masking for passwords.
- Static text cannot be selected or copied.
- IME: `desktop` handles `Ime::Commit` only (`desktop/src/event_loop.rs`), so
  the text being composed (Chinese, Japanese, Korean, dead-key accents on some
  layouts) is invisible until committed, and the candidate window is not
  positioned at the caret.

## Design

- **Password.** `TextInput::password(true)`: renders a mask character per
  grapheme, disables copy/cut, sets the `PASSWORD` semantic state (0006) so
  screen readers do not echo it and the web host uses `type=password`.
- **Number.** Stays a filtered `TextInput` (component libraries build it);
  this RFC adds `input_mode(InputMode::Decimal | Numeric | Email | Url | …)`,
  a hint the web host maps to `inputmode` and mobile hosts to keyboard type.
- **IME preedit.** New input `Input::Composition { text, cursor }`; the
  focused input draws it underlined at the caret and replaces it on commit.
  The widget reports its caret rect so hosts can place the candidate window
  (`Window::set_ime_cursor_area` on winit, hidden-textarea position on web).
- **Selectable text.** `Text::selectable(true)` adds drag/double-click/
  triple-click selection and copy using the existing
  `TextSystem::offset_at_position` / `range_rects`.
- **Word navigation.** Ctrl/Alt+arrows and Ctrl/Alt+Backspace by word
  boundaries (Unicode segmentation, from the text system).
- **Bidi.** Caret and selection follow visual order in mixed-direction text;
  parley and the canvas already shape bidi correctly.

## Done when

- [ ] Password field with tests (masking, copy disabled, semantics). Masking and copy/cut disabled are done and tested; the semantic state waits for 0006.
- [x] Preedit on `desktop` (winit `Ime::Preedit`) with candidate-window placement. The event mapping is unit tested; the window calls were not exercised, as no display is available here.
- [x] Selectable static text with tests.
- [x] Word navigation tests; a mixed LTR/RTL caret test.

## Implementation notes

- **Password.** `TextInput::password(true)` (gui and tui) draws one `MASK` per
  grapheme, turns copy and cut into no-ops, and maps word moves and word
  deletes to the line ends and single deletes. `widget::text_input::Map`
  converts offsets between the value and the drawn text, so the text system
  queries keep working on masked text. The `PASSWORD` semantic state is not
  wired: that happens once 0006 lands.
- **Input mode.** `TextInput::input_mode(InputMode)` and the password flag reach
  the host through `Ui::request_text_input` / `Tree::text_input()`, which also
  carries the caret rect, the node `Id` (the desktop host restarts the input
  method when it changes), and for non-password inputs the value and selection,
  which is what a web host needs to mirror into its hidden textarea. That makes
  `Tree::text_input()` the replacement for the web host's `WebContext::text_field`
  stopgap. Passwords report an empty value. The desktop host reads it after each build. No web or
  mobile host exists yet to map `InputMode` to `inputmode` or a keyboard type.
- **Preedit.** `Input::Composition { text, cursor }` replaces the composition,
  an empty text ends it. The state keeps it until commit (`Input::Text`) and
  the drawn text splices it in at the selection start, underlined in gui and
  highlighted in tui. Passwords ignore compositions, and any
  edit or paste ends one. Escape during a composition is untested: winit
  filters it for the input method. The desktop host enables the input method only while a
  text input is focused (`set_ime_allowed`), sets `ImePurpose::Password` for
  passwords, and calls `set_ime_cursor_area` with the caret rect.
- **Word navigation** already existed with Ctrl (Option on macOS); Alt now also
  works on other platforms. Tests were added.
- **Selectable text** is `SelectableText` in `blit-gui-widget` and `blit-tui`
  over `widget::selectable`, not `Text::selectable(true)`: `blit-gui` must not
  depend on `blit-widget`, which owns the interactions and the clipboard. The
  selection lives in a caller-owned `SelectableTextState`.
- **Bidi.** Left and right arrows pick the neighboring boundary that is on that
  side on screen (`visual_target`), falling back to the logical neighbor when a
  neighbor is on another line. The text system already reports visual caret
  geometry, covered by a parley test. Not done: Home/End and selection
  collapse on a plain arrow still use the logical order, and a boundary between
  runs of different direction has two visual positions of which only one is
  reachable.

## Remaining

- Wire the `PASSWORD` semantic state after 0006.
- Map `InputMode` and the password flag in a web or mobile host.
- Bidi: visual Home/End, collapsing a selection toward the pressed side, and
  both caret positions at a direction change.
