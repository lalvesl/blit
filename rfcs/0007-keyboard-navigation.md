# RFC 0007 — Keyboard navigation and focus management

|                |                                          |
| -------------- | ---------------------------------------- |
| **Status**     | PLANNED                                  |
| **Area**       | `blit`, `widget` |
| **Branch**     | `feat/focus-navigation` (base `feat/semantics`) |
| **Depends on** | 0006 |
| **Created**    | 2026-12-08                               |

## Summary

Move focus with Tab and Shift+Tab, show a visible focus ring, activate with
Enter/Space, navigate composite widgets with arrows, close with Escape, and
trap focus inside modal surfaces.

## Motivation

Focus exists — a node takes it on press or tap
(`widget/src/interact/focus.rs`), and `Ui::focus` / `clear_focus` work — and
`Key::Tab` reaches widgets (`blit/src/input.rs`), but nothing moves focus
between nodes. A form cannot be filled with the keyboard.

## Design

- **Order.** Default order is tree order of nodes whose semantics are
  `focusable` (0006). `Ui::tab_index(i32)` overrides it within a scope,
  following HTML's model (positive first, then 0 in tree order; negative =
  focusable but skipped by Tab).
- **Traversal.** The tree handles Tab/Shift+Tab after the frame's widgets had
  a chance to consume the key (a multi-line editor may want Tab).
- **Focus scopes.** `Ui::focus_scope(FocusScope::Trap)` keeps Tab inside
  (dialogs, popovers) and restores focus to the previously focused node when
  the scope disappears.
- **Focus visible.** `focused_visible()` is true only when focus arrived by
  keyboard, so widgets draw a ring for keyboard users and none for mouse
  clicks (`:focus-visible` semantics).
- **Activation.** Button-like interactions treat Enter and Space as a press.
- **Composite widgets.** Lists, tabs, radio groups and menus use arrows with a
  roving focus inside, one Tab stop for the group.

## Done when

- [ ] Tab / Shift+Tab traversal with tests (order, `tab_index`, wrap-around).
- [ ] Focus trap + restore in `popover`, with tests.
- [ ] `focused_visible` and a focus ring on built-in widgets.
- [ ] Demo usable end to end without a pointer.
