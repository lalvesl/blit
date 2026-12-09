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

- [ ] Password field with tests (masking, copy disabled, semantics).
- [ ] Preedit on `desktop` (winit `Ime::Preedit`) with candidate-window placement.
- [ ] Selectable static text with tests.
- [ ] Word navigation tests; a mixed LTR/RTL caret test.
