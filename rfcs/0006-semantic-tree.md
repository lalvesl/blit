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

- [x] `Semantics` API in `blit`, with tests for tree collection and diffing.
- [ ] All widgets in `widget` and `gui/widget` describe themselves. Scroll
      areas and lists, split dividers, popover triggers and content and text
      inputs do. Resize grips, scrollbar parts and list rows do not yet.
- [ ] A test dumps the semantic tree of the demo and snapshots it. A snapshot
      of a composed split, scroll and popover tree exists in `widget/tests`,
      but the example apps are binaries and are not covered.
- [x] Zero cost (no allocation per frame) when semantics are disabled.

## Implementation notes

- `Semantics<'a>` borrows its text; `Ui::semantics` copies it into a tree-owned
  buffer, only while collection is on (`Tree::set_semantics`). Buffers keep
  their capacity, so a steady frame allocates nothing with collection on or
  off (tested with a counting allocator).
- The root always exists as a `Window`, so every other node has a parent. A node
  that never calls `semantics` is transparent, and describing a node twice in a
  build keeps the later description.
- `Tree::semantics()` returns a `SemanticTree` after `layout`: nodes in tree
  order with bounds from the solved layout, `changed()` (added or altered nodes,
  plus parents whose children joined, left, moved to or from them or changed
  order; a reordered child is not itself reported), `removed()` ids (every described descendant of a removed subtree),
  `children(id)`, `focused()` and per node `clip()`/`visible()` from the layout's
  clips. Each entry records its previous described sibling while resolving, so
  the diff is linear and allocation free.
- Actions are `Input::Action { node, action }`. A widget reads them with
  `InteractCx::action()` in its interaction. Interactions must be `Copy`, so
  the payload of `SetNumber` and `SetText` stays in `Ui::input()`;
  `interact::action()` reports only which kind arrived.
- `press` reports an assistive click as `clicked`, `focus` takes focus on
  `Focus` and `Click`, and `scroll` reports `Response::pages` (the response is
  now `#[non_exhaustive]`) for the scroll actions. Popover triggers handle `Click`, `Expand` and `Collapse`, split
  dividers `Increment`, `Decrement` and `SetNumber`, popover content `Collapse`,
  scroll areas `SetNumber` (an offset), text inputs `SetText`. `ScrollIntoView`
  has no consumer yet. `SetText` applies whatever the input's state, as there is
  no read only flag to gate it on; `READ_ONLY` should gate it once one exists.
  Payloads are read with `Ui::action()`.
- Widgets with no focus interaction (split dividers, popover triggers) are not
  marked `focusable`, since nothing would answer `Focus`. 0007 revisits this.
- Live regions stay out of the first version.

## Remaining

- Describe resize grips, scrollbar parts and list rows.
- Snapshot the example apps' trees.
- `focusable` and `Focus` for widgets without a focus interaction (0007).
- `Popover` keeps a second lifetime for its label; it is only an ergonomics cost.
- Clips follow the layout's clip chain only. Content scrolled out of a scroll
  area is not offset-aware beyond that, and a host that needs per node hidden
  flags or scroll offsets (0009) derives them from `visible()`.
