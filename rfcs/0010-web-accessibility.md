# RFC 0010 — Web accessibility

|                |                                          |
| -------------- | ---------------------------------------- |
| **Status**     | PLANNED                                  |
| **Area**       | `web` (`blit-web`) |
| **Branch**     | `feat/web-a11y` (base `feat/web-platform`) |
| **Depends on** | 0004, 0006 |
| **Created**    | 2026-12-08                               |

## Summary

Mirror the semantic tree (0006) as a hidden DOM tree positioned over the
canvas, so browser screen readers, browser find-in-page and password managers
can see the UI. Where a native element is strictly better (password fields,
login forms), the host can place a real `<input>` over the blit widget.

## Motivation

A `<canvas>` is opaque to assistive technology. Flutter Web solves the same
problem with a "semantics" DOM overlay; there is no AccessKit adapter for the
web to reuse.

## Design

- One DOM element per semantic node, with ARIA `role`, `aria-label`,
  `aria-checked`, `aria-expanded`, `aria-valuenow/min/max`, `tabindex`,
  absolutely positioned at the node's bounds, transparent and click-through
  for pointer users.
- Updated by applying the per-frame semantic diff, never rebuilt.
- DOM focus and blit focus stay in sync in both directions, so a screen
  reader's virtual cursor and Tab navigation agree.
- DOM events (`click`, `focus`, `input`, ARIA actions) become
  `Input::Action`.
- **Real inputs for credentials.** Text inputs with the `PASSWORD` state, or
  marked `autocomplete(...)`, are rendered as real `<input>` elements over the
  widget so password managers and autofill work. The blit widget still owns
  layout and draws the frame.
- Enabled lazily, as in 0009, unless the app forces it.

## Done when

- [ ] Demo navigable with NVDA + Firefox and VoiceOver + Safari.
- [ ] Password manager autofills a login example.
- [x] Cost of the overlay measured on a large list (diffing, not rebuilding), see notes.

## Implementation notes

Pure planning lives in `web/src/access.rs` (compiled and tested natively), the dom
side in `web/src/mirror.rs` (wasm only).

- `access::Mirror::update` turns one frame's `changed()` / `removed()` / `focused()`
  into `Op`s (`Create`, `Retag`, `Attr`, `Rect`, `Text`, `Value`, `Place`, `Remove`,
  `Focus`, `Blur`). It remembers what the dom holds, so unchanged nodes emit nothing.
  A changed parent re-places only the children that are not already followed by
  the right sibling (`insertBefore`, last child first). A random-edit test replays
  the ops against a model dom and compares with the tree.
- The semantic diff is against the previous *layout*, so the mirror is updated
  after every build in a frame, not once per frame.
- Rects are `visible()` bounds scaled by `scale / pixels_per_css` into a container
  placed over the canvas content box (`offsetLeft/Top + clientLeft/Top`, refreshed
  per frame). Elements are nested like the tree and absolutely positioned, so each
  rect is relative to its parent element's planned rect, and a parent that moves
  re-plans its children. A new scale re-plans every node. A fully clipped node is
  `inert` (with `tabindex=-1`), which also takes its subtree out of reach.
  A slider or scrollbar without a number is exposed as a group, `aria-level` of
  headings is always 2.
- Roles map to ARIA (`Window` has none). `Label`, `Heading` and `Tooltip` carry
  their label as text content, the rest as `aria-label`. `TextInput` is always a
  real `<input>` or `<textarea>` (`MULTILINE`), `<input type=password
  autocomplete=current-password>` with `PASSWORD`, so password managers and native
  editing see it. Elements are `opacity: 0` and `pointer-events: none`.
- Events are delegated from the container (five listeners): `click` becomes
  `Action::Click`, `input` becomes `SetText`, `focusin` becomes `Action::Focus`,
  and keys on non-text elements become `Click` (enter, space) or
  `Increment`/`Decrement` (arrows) and `SetNumber(min|max)` (home, end) on nodes that
  hold a number. Only advertised actions are sent. The window key listener ignores
  events from the mirror (so there is no double handling), except escape.
- Focus moves the dom only when blit's focus *changes*, never because the two
  differ, and `focusin` records the dom's focus as blit's, so neither side echoes.
- Enabling: `WebConfig::accessibility` (`Off`, `OnDemand`, `On`) and
  `WebContext::set_accessibility`. `OnDemand` adds a visually hidden
  "Enable accessibility" button before the canvas (as Flutter does). Browsers give
  no reliable "screen reader attached" signal, so there is no auto-detection.
  While on, the canvas' own tab stop is `-1`.
- `PASSWORD` is only detected, no widget sets it yet (0008).

Measured natively, release, 1000 list items (`cargo test -p blit-web --release --
--ignored --nocapture planning`): planning an unchanged frame 13 ns (0 ops), one
label change 1 op, about 240 us per frame including blit's own build and layout
(256 us per steady frame with no mirror work to speak of), enabling
on the whole tree 6010 ops in 1.75 ms. Inserting a row near the top is 2 `Place`
ops plus a `Rect` for every row below it, which really moved.

Verified in headless Chromium (`--dump-dom` of `web/examples/hello.rs`): the container
and one element per node with the expected roles, names, text and rects. Clicks,
focus, key and input paths were not driven in a browser.

## Remaining

- Screen reader runs (NVDA + Firefox, VoiceOver + Safari) and a password manager
  filling a login example were not possible here, so the first two boxes stay open.
  An opacity 0 input may be skipped by some managers.
- `autocomplete(...)` has no semantic state yet, so only `PASSWORD` produces a
  credential input, with no `<form>` and no `username` token.
- With the mirror on, `text_field` is ignored while blit's focus is on a node that has a
  mirror input, so the hidden text area bridge never fights it for focus. A text widget
  without semantics still uses the bridge.
- Keys in a mirror input stay with the browser (editing shortcuts); enter on a single line
  input is a `Click` when advertised and otherwise a raw enter key, escape is forwarded.
  Composition: the value is not written while composing and `SetText` is sent when it ends.
- Children of a text node have no place in the dom (an input is a void element) and are
  not mirrored.- The mirror's input holds the value, blit's caret and selection are not synced to it.
- ARIA relationships (`aria-controls`, `labelledby`), live regions, heading levels,
  scroll actions and expand/collapse key handling are not mapped.
- A clipped node is inert, so rows scrolled out of a scroll area are unreachable
  until the layout reveals them.
- The container follows the canvas through layout offsets, not through CSS
  transforms.
