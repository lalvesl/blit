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
- [ ] Cost of the overlay measured on a large list (diffing, not rebuilding).
