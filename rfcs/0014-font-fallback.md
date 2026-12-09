# RFC 0014 — Font fallback

|                |                                          |
| -------------- | ---------------------------------------- |
| **Status**     | PLANNED                                  |
| **Area**       | `gui/text-parley`, `web` |
| **Branch**     | `feat/font-fallback` (base `rfc/roadmap`) |
| **Depends on** | 0001 |
| **Created**    | 2026-12-08                               |

## Summary

Render characters missing from the app's fonts with a fallback font instead
of tofu boxes, on every text backend.

## Motivation

In the wasm port of `blit-demo`, `●` and similar symbols render as tofu:
only the embedded font is registered, and nothing falls back. On native,
`blit-text-parley` can see system fonts, but an app that embeds its fonts and
disables system fonts hits the same issue. Icon fonts (e.g. Material Icons)
also need to sit in the fallback chain rather than being selected by hand.

## Design

- `blit-text-parley`: an explicit, ordered fallback list per font id
  (the builder method `font(id, families)` in `gui/text-parley/src/lib.rs`
  already accepts several families; make per-script fallback and a "last
  resort" font explicit), plus an option to embed a
  small symbols font.
- Canvas text (0004): the browser falls back automatically; fonts registered
  through `FontFace` join the chain via the CSS `font-family` list.
- A test renders a string with Latin, CJK, symbols and emoji and checks no
  `.notdef` glyph is produced when fallbacks are configured.

## Open questions

- Colour emoji: `Rgba8` glyph images already exist (`GlyphFormat::Rgba8`);
  confirm both renderers composite them.

## Done when

- [ ] Fallback configuration in `blit-text-parley`, with the `.notdef` test.
- [ ] `●`, arrows and an icon font render in the wasm demo.
