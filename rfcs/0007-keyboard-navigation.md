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

- [x] Tab / Shift+Tab traversal with tests (order, `tab_index`, wrap-around).
- [x] Focus trap + restore in `popover`, with tests.
- [x] `focused_visible` and a focus ring on built-in widgets. The widgets paint no frame of their own, so
      they report `focus_visible` (press, split dividers, text input) and the demos draw the ring.
- [ ] Demo usable end to end without a pointer. Buttons, option groups, popover triggers, split dividers and
      text inputs are reachable; resize grips, scroll list rows and the drag and drop board are not.

## Implementation notes

- Tab stops are collected by `Ui::semantics` whether or not semantic collection is on, so keyboard
  navigation does not need the semantic tree. A node that describes itself as `focusable` and not
  `DISABLED` is a stop; describing a node twice keeps the later description's stop.
- `Tree::build` moves focus after the frame's interactions ran: only when no interaction claimed the key
  (`InteractCx::claim_keyboard`) and without control, alt or super held. The new focus shows in the next
  frame's responses, like focus set during a build, so a host builds a settling frame after the key.
- Order follows HTML: positive `tab_index` ascending (ties in tree order), then the rest in tree order,
  negative skipped. Tab from a node that is not a candidate continues from its place in tree order. The
  sequence wraps. Tab does not leave a trap, and focus outside it re-enters at the first or last stop.
- `Ui::tab_index` is not scoped beyond traps: the order is global to the build.
- `Ui::focus_scope(FocusScope::Trap)`: when a scope id appears focus moves to its first stop (unless focus
  is already inside) and the previous focus is remembered. When it disappears focus goes back, unless it
  went somewhere that still exists. Traps nest as a stack. `Popover` traps its content when it closes on
  click (`PopoverClose::Click`) and is not `open_on_hover`; other popovers can call `focus_scope` on their
  content.
- Roving focus is `Ui::focus_group(FocusGroup)`: the group is one Tab stop (the focused member, else the
  last focused, else the first) and arrows and Home/End move among its stops with wrap-around. It is generic
  infrastructure; `Popover` with `content_role(Role::Menu)` makes its content a vertical group, and the
  demos' `select` makes its options a group.
- `focused_visible` is "the latest navigating or activating key (Tab, arrows, Home, End, Enter, Space, Escape)
  came after the last mouse or touch press"; typing does not turn it on. It is
  per tree, not per node, which matches `:focus-visible` closely enough for painting a ring.
- `interact::press` clicks on Enter and Space for a focused node and claims the key, and reports `focused`
  and `focus_visible`. `press().keyboard(false)` turns it off; text inputs do, since they use Enter.
- Popover triggers and split dividers are focusable now (0006 left them out "for 0007"). Dividers move by
  `step` with arrows along their axis and jump with Home and End. Escape closes an open popover that is not
  `PopoverClose::Manual`, claiming the key only while open. A hover popover opens on Enter or Space
  from a keyboard-focused trigger, and its content follows the trigger in tab order.
- The popover, split and menu scenarios, and a page that composes a group, a hover popover and a split, are
  driven by key events only in `widget/tests/keyboard.rs`. The example binaries are not run by a test.
- A multi-line text input leaves Tab unclaimed, so Tab moves focus out of it, like an HTML textarea.
- A later description of a node replaces its earlier one for focus too, so describing it as not focusable or
  disabled removes the stop. A trap that holds no stop leaves nothing focused while it is open, and clearing focus
  in the build that closes a trap is not undone by the restore.
- The TUI needs nothing special: it already delivers `Key::Tab` with the shift modifier, and its text input
  leaves Tab unclaimed.

## Remaining

- Resize grips, scroll list rows, scrollbars and the demos' drag and drop cards are not focusable, so the
  demos are not fully keyboard reachable.
- Tabs, radio groups and menus have no widget of their own in `widget`; only the group infrastructure,
  the `select` helper of the demos and the popover menu use it.
- Stops are not skipped when clipped out of view or hidden; scrolling a focused node into view on Tab is not
  done (`ScrollIntoView` still has no consumer).
- The TUI and the GUI text input draw no focus ring of their own.
