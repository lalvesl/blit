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
- [ ] Tests on the mapping layer (role and state translation, action round-trip).
