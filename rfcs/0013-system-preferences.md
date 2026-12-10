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

- [ ] `Preferences` on all hosts, updated live. Core and desktop (color scheme only) done, web is not.
- [x] Reduced motion disables layout motion, with a test.
- [ ] Demo switches theme with the OS. The demo shows the detected scheme and honours reduced motion, but its palette is a set of dark constants and does not switch.

## Implementation notes

- `Preferences`, `ColorScheme` and `Contrast` are plain data in `blit/src/preferences.rs`. `Input::Preferences(Preferences)` replaces the stored value at the start of that build, so the build that receives it already sees it. A preference change is its own `Input`, so it consumes one whole build and any other input waits for the next. `Ui::preferences()` and `Tree::preferences()` read it.
- Reduced motion lives in `Animator::advance`: when `Animator::reduced` is set and the options are not essential, the motion counts as instant, exactly like a zero duration. This covers `Ui::animate` (springs and tweens) and layout `Motion`. Turning the preference on mid animation snaps to the target on the next build.
- Opt out with `AnimationOptions::essential(true)` and `Motion::essential(true)`. Delays are skipped under reduced motion along with the motion, since the value settles immediately.
- `animate_loop` is not affected: a loop has no target to settle on, so apps decide through `Ui::preferences()` whether to run one.
- Desktop: `WindowEvent::ThemeChanged` and `Window::theme()` feed `ColorScheme`. `Application::preferences(system)` is called at startup and on every theme change and returns the preferences actually used, which is how an app overrides reduced motion, contrast or text scale. The desktop demo does so with `BLIT_REDUCED_MOTION`. An app whose overrides change at runtime, such as an in-app reduce motion toggle, calls `DesktopContext::refresh_preferences` and the host calls `Application::preferences` again, applying the result to the following build.

## Web host

The web host (RFC 0004) should build a `Preferences` from `window.matchMedia` and send `Input::Preferences` at startup and from each listener's `change` event, requesting a frame so it applies:

| field            | query                                                                  |
| ---------------- | ---------------------------------------------------------------------- |
| `reduced_motion` | `(prefers-reduced-motion: reduce)` matches                             |
| `color_scheme`   | `(prefers-color-scheme: dark)` then `light`, else `NoPreference`       |
| `contrast`       | `(forced-colors: active)` gives `Forced`, else `(prefers-contrast: more)` gives `More`, else `Normal` |
| `text_scale`     | `1.0`, as browsers zoom the page instead                               |

Keep the `MediaQueryList` objects alive for as long as the host runs and add a `change` listener to each. Re-evaluate all four queries on any change and send one combined `Input::Preferences`.

## Remaining

- Web host feeding `Preferences` as described above, after RFC 0004 lands.
- Native reduced motion, contrast and text scale. Linux needs the XDG desktop portal `org.freedesktop.appearance` settings (`color-scheme`, `contrast`, `reduced-motion`) over D-Bus, which needs a D-Bus client crate that is not in the tree. macOS needs `NSWorkspace.accessibilityDisplayShouldReduceMotion` and `...ShouldIncreaseContrast`, Windows needs `SPI_GETCLIENTAREAANIMATION` and the high contrast flag. Until then apps set them through `Application::preferences`. After feat/accesskit merges, zbus (through accesskit_unix) is in the tree and can read `org.freedesktop.appearance` `color-scheme` and `contrast` plus GNOME `enable-animations` without a new dependency, which is the Linux follow-up.
- Live updates for those native values, which need the same per-OS change notifications.
- A light palette in the desktop demo so it follows the scheme.
