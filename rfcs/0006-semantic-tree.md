# RFC 0006 — Semantic tree

|                |                                          |
| -------------- | ---------------------------------------- |
| **Status**     | PLANNED                                  |
| **Area**       | `blit` (core), `widget`, `gui/widget` |
| **Branch**     | `feat/semantics` (base `rfc/roadmap`) |
| **Depends on** | 0001 |
| **Created**    | 2026-12-08                               |

## Summary

Let every node optionally describe *what it is* — role, label, value, state,
available actions — alongside how it lays out and paints. The result is a
per-frame semantic tree that platform hosts translate for screen readers
(0009, 0010) and that keyboard navigation reads to find focusable nodes
(0007). The core stays `no_std` and dependency-free: semantics are plain data.

## Motivation

blit has no accessibility. A screen reader sees an empty window (native) or an
opaque `<canvas>` (web). Adding semantics after dozens of widgets exist means
revisiting each of them, so this lands first.

## Design

```rust
// in `blit`
pub struct Semantics {
    pub role: Role,                 // Button, CheckBox, TextInput, Slider, Label, List, Dialog, …
    pub label: Option<StrSource>,
    pub value: Option<Value>,       // text, number with range, toggled state
    pub state: SemanticState,       // bitflags: DISABLED, CHECKED, EXPANDED, SELECTED, PASSWORD, REQUIRED, …
    pub actions: Actions,           // bitflags: FOCUS, CLICK, INCREMENT, DECREMENT, SET_VALUE, SCROLL_*, …
    pub focusable: bool,
}

impl<C: Context> Ui<'_, C> {
    pub fn semantics(&mut self, semantics: Semantics);
}
```

- Stored per node in the existing tree; bounds come from the solved layout,
  so the semantic tree costs nothing extra to position.
- Nodes without semantics are transparent: their semantic children attach to
  the nearest described ancestor.
- Assistive-technology actions arrive as input (`Input::Action { node, action }`)
  and reach widgets the same way pointer and keyboard events do, so a widget
  handles "screen reader clicked me" in its normal interaction code.
- The tree is diffed per frame (node ids are already stable across frames);
  hosts receive only changes.
- Every built-in widget gets semantics: button-like interactions, `TextInput`,
  scroll areas, popovers (as dialogs/menus), split panes.

## Alternatives considered

- **Use `accesskit` types in the core.** Rejected: adds a dependency to the
  `no_std` core and ties the web path to a native-oriented schema. The core
  type is small; 0009 maps it to AccessKit.

## Open questions

- Live regions (toasts, status text) in the first version, or later?
- Cost when no assistive technology is attached: hosts can skip collecting
  the tree entirely; measure.

## Done when

- [ ] `Semantics` API in `blit`, with tests for tree collection and diffing.
- [ ] All widgets in `widget` and `gui/widget` describe themselves.
- [ ] A test dumps the semantic tree of the demo and snapshots it.
- [ ] Zero cost (no allocation per frame) when semantics are disabled.
