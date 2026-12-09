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

- [x] Fallback configuration in `blit-text-parley`, with the `.notdef` test (Latin, symbols, icon font; no CJK).
- [ ] `●`, arrows and an icon font render in the wasm demo.

## Implementation notes

Native text-parley, done:

- `Backend::fallback(families)`: one ordered chain appended to the families of
  every font id. `Backend::last_resort(family)`: tried after everything else.
  The effective list for a font id is `font` families, then `fallback`, then
  the last resort, deduplicated. These are plain parley family lists, so the
  chain works with the `system` feature off and `fonts` holding only embedded
  fonts (the wasm case).
- `Backend::script_fallback(script, families)`: fontique per-script fallback
  (`Collection::set_fallbacks`) for text of one script. Families are resolved
  by name when called, so they must be registered first. Common characters such
  as `●` and `→` take the script of the surrounding text (or none, for symbol-only text), so symbols belong in `fallback`; a `Latn` entry
  is for real per-script fonts. A `Zyyy` entry did not match.
- Changing the fallback, last resort or script fallback clears the cached shaped sources, so the setup can be changed at any time.
- A bundled symbols font was not added. Apps register the font they want; the
  flake provides DejaVu Sans (minimal, 740 KB: arrows, geometric shapes,
  check marks) as `BLIT_TEST_FALLBACK_FONT`, Font Awesome 7 Free Solid as
  `BLIT_TEST_ICON_FONT` (private-use icon codepoints) and Noto Color Emoji as
  `BLIT_TEST_EMOJI_FONT`.
- The `.notdef` test counts glyph id 0 in a shaped layout. It covers Latin plus
  symbols and arrows (mononoki lacks `●` and `✓`), an icon font codepoint, and
  script fallback. No CJK font is in the test set: Noto CJK is tens of MB and
  the Latin-plus-symbols case already exercises the same fallback path.

Colour emoji: swash returns colour bitmaps and outlines as `Content::Color`,
which `rasterize` already maps to `GlyphFormat::Rgba8` (a test rasterizes `😀`
from Noto Color Emoji and checks for `Rgba8` pixels with alpha). Both renderers
branch on `GlyphFormat::Rgba8` (`gui/cpu/src/raster/text.rs`,
`gui/gpu/src/text.rs`) and composite the glyph as a premultiplied colour image
instead of a coverage mask. Not verified: pixel output of that composite in
either renderer, and a wasm run.

## Remaining

- Canvas text (RFC 0004, `web`): the browser falls back through the CSS
  `font-family` list, so fonts registered through `FontFace` need to be listed
  there. That belongs to the web crate and is not implemented here.
- Embedded fonts and symbols in the wasm demo (second "Done when" box) depend
  on the web crate.
- CJK coverage test.
