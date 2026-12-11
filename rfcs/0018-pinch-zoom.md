# RFC 0018 — Pinch and wheel zoom for widgets

|                |                                                              |
| -------------- | ------------------------------------------------------------ |
| **Status**     | PLANNED                                                      |
| **Area**       | `blit` (`Interact::ZOOM`, `Tree::zoom_at`), `blit-widget` (`interact::pinch`), `blit-web`, `blit-desktop` |
| **Branch**     | `feat/shadcn-support`                                        |
| **Depends on** | 0004 (web platform)                                          |
| **Created**    | 2026-12-11                                                   |

## Summary

`interact::pinch()` reports a scale factor, a focus point and a pan for one update, from two fingers on the widget or
from a wheel turned with ctrl or super held. A widget that does not register it sees nothing new.

## Design

- **Two fingers.** A second touch landing on the widget takes both fingers (`Contact::capture`), so an enclosing
  scroll or drag does not get them and the page does not scroll under a pinch. The first finger is left alone until
  the second lands. A finger another widget already captured stays with it, so a gesture needs both fingers down
  before either moves past the slop. Per update the response carries `scale` (distance now over distance before),
  `focus` (the midpoint) and `pan` (the midpoint's movement). The finger that remains when one lifts stays captured
  and does nothing, so a single finger never pans.
- **Ctrl or super and wheel.** `ScrollEvent` now carries the `Modifiers` of the input. A wheel with ctrl or super is
  taken by the pinch interaction (`capture_scroll`, so no ancestor scroll sees it) and reported as
  `exp(-delta * wheel_speed)`, focus at the pointer. A wheel without them is not taken: the response says
  `plain_wheel`, so the widget can hint at the shortcut.
- **Desktop.** `blit-desktop` already sends the wheel with its modifiers. A `PinchGesture` (macOS touchpad) becomes a
  ctrl wheel with the phase of the gesture.
- **Web.** A browser reports a trackpad pinch as a wheel with `ctrlKey`, and zooms the page unless the listener
  cancels the event synchronously. `Interact::ZOOM` marks the kind, and `Tree::zoom_at(position)` answers from the last
  frame's hit test, so clipping, inert subtrees and widgets painted over the zoomable one count. `blit-web` cancels a
  ctrl wheel when `zoom_at` is true and leaves it to the browser everywhere else, so page zoom still works outside
  zoomable widgets. Touch needs nothing new: the canvas has `touch-action: none`, so the browser never takes a
  pinch over it, and the pointer events of both fingers reach blit.

## Not done

- Safari's `gesturechange` events (a trackpad pinch there is not a ctrl wheel).
- Stealing a finger another widget already captured.
