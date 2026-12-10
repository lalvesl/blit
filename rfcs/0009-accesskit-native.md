# RFC 0009 — AccessKit on native platforms

|                |                                          |
| -------------- | ---------------------------------------- |
| **Status**     | PLANNED                                  |
| **Area**       | `desktop` |
| **Branch**     | `feat/accesskit` (base `feat/semantics`) |
| **Depends on** | 0006 |
| **Created**    | 2026-12-08                               |

## Summary

Translate the semantic tree (0006) into AccessKit in the native host, so
screen readers work on Windows (UI Automation), macOS (NSAccessibility) and
Linux (AT-SPI), and on mobile where AccessKit adapters are available.

## Motivation

With semantics in the core, native screen-reader support is mostly a mapping
layer. AccessKit is the de facto choice in the Rust GUI ecosystem and has a
winit adapter, which `desktop` already builds on.

## Design

- `desktop` gains an `accesskit` feature (on by default) using
  `accesskit_winit`.
- The tree is only built while an assistive technology is attached (AccessKit
  signals activation), keeping the zero-cost path from 0006.
- Mapping: `Role` → `accesskit::Role`, `SemanticState` → node properties,
  `Actions` → supported actions; incoming `ActionRequest`s become
  `Input::Action`.
- Node ids: blit's stable node ids map directly to `accesskit::NodeId`.

## Open questions

- Android and iOS adapter status at implementation time; if missing, ship
  desktop first and track mobile in 0012.

## Done when

- [ ] Demo navigable with Orca (Linux), VoiceOver (macOS), Narrator/NVDA (Windows).
  Not verified: it needs a screen reader and a desktop session, none of which
  exist on the machine this was built on.
- [x] Tests on the mapping layer (role and state translation, action round-trip,
  incremental updates including reparenting, reordering and removal).

## Implementation notes

- `desktop` depends on `accesskit` 0.24 and `accesskit_winit` 0.33, the release
  line that targets winit 0.30. `accesskit_winit` is taken without its default
  features so it does not switch winit's x11 backend on; only the Linux
  `accesskit_unix` adapter, `async-io` and `rwh_06` are enabled.
- `desktop/src/access.rs` holds the mapping (`update`, `input`, `node_id`) as
  plain functions over `SemanticTree`, tested without a window, and `Access`,
  which owns the adapter. Blit ids become node ids through `Id::to_bits`, added
  to the core for this, and `Id::from_bits` maps requests back; stale or foreign
  numbers yield no input.
- The adapter must exist before the window is first shown, so with the feature
  on the window is created hidden, the adapter is made, and the window is
  shown again before the application's `init` runs.
- Events use the event loop proxy variant. Activation (`InitialTreeRequested`)
  turns `Tree::set_semantics` on and forces the next update to carry the whole
  tree, which the adapter requires; deactivation turns it off again. The full
  flag stays set until the adapter actually takes an update.
- After every layout inside a redraw (a redraw can build several times, once per
  input) the changed nodes are sent. A node carries its whole children list, so
  a reordered, reparented or removed child reaches accesskit through its
  parent, matching how 0006 reports it. Frames with no change and the same
  focus send nothing. A scale change, including the ctrl plus and minus zoom,
  resends the tree because bounds are physical pixels.
- Bounds are the node's visible part in physical pixels relative to the window,
  and a node clipped away entirely is marked hidden. Focus is the focused node,
  or the root when none is.
- The feature is on by default, and on Linux it adds a D-Bus stack (`zbus`, `atspi`
  through `accesskit_unix`) to every build. Opt out with `default-features = false`
  on the `blit-desktop` dependency.
- `Separator` and `Splitter` both map to accesskit's `Splitter`, which has no
  separate separator role. `SetValue` requests become `SetText` or `SetNumber`
  by payload; accesskit actions blit has no counterpart for are dropped.

## Remaining

- Try it with Orca, VoiceOver and Narrator or NVDA (the unticked box above).
- Android and iOS adapters (open question, tracked in 0012).
- Text selection and caret actions, which need a text model in the tree.
