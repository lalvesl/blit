# RFC 0013 — System preferences

|                |                                          |
| -------------- | ---------------------------------------- |
| **Status**     | PLANNED                                  |
| **Area**       | `blit` (animation), hosts |
| **Branch**     | `feat/system-preferences` (base `rfc/roadmap`) |
| **Depends on** | 0001 |
| **Created**    | 2026-12-08                               |

## Summary

Expose the user's system preferences — reduced motion, colour scheme,
contrast, text scale — to apps and honour reduced motion in blit's own
animations.

## Motivation

blit animates layout with springs and tweens (`blit/src/animation.rs`). Users
with vestibular disorders turn on "reduce motion"; today blit cannot see that
setting. Apps also need dark/light and high-contrast signals to theme
themselves.

## Design

```rust
pub struct Preferences {
    pub reduced_motion: bool,
    pub color_scheme: ColorScheme,   // Light, Dark, NoPreference
    pub contrast: Contrast,          // Normal, More, Forced
    pub text_scale: f32,             // initial value for 0011
}
impl<C: Context> Ui<'_, C> { pub fn preferences(&self) -> &Preferences; }
```

- **Sources.** Web: `matchMedia` for `prefers-reduced-motion`,
  `prefers-color-scheme`, `prefers-contrast`, `forced-colors`, with change
  listeners. Native: winit theme events, plus per-OS queries for reduced
  motion and text scale.
- **Reduced motion in the core.** When set, springs and tweens complete
  immediately (or crossfade only), unless an animation opts out as essential.
  Changes arrive as input so they take effect on the next frame.

## Done when

- [ ] `Preferences` on all hosts, updated live.
- [ ] Reduced motion disables layout motion, with a test.
- [ ] Demo switches theme with the OS.
