# RFC 0017 — Web forms: real form controls under the canvas

|                |                                                              |
| -------------- | ------------------------------------------------------------ |
| **Status**     | PLANNED                                                      |
| **Area**       | `blit` (form metadata), `blit-gui-widget`, `blit-web`        |
| **Branch**     | `feat/shadcn-support`                                        |
| **Depends on** | 0006 (semantics), 0008 (text editing), 0010 (web a11y)       |
| **Created**    | 2026-12-10                                                   |

## Summary

A text input can say which form it belongs to and what it holds (`name`, `autocomplete` token, `type`, required,
length limits, enter key hint). The web host keeps a real `<input>` or `<textarea>` inside a real `<form>` for every
such field of the frame, laid over the drawn field and transparent, so that autofill, password managers, the
platform keyboard layout and input methods see an ordinary web form. The app submits a group with
`Ui::submit_form`, which makes the host submit the DOM form so a password manager can offer to save. Hosts without
such controls ignore all of it.

## Motivation

[`web/src/ime.rs`](../web/src/ime.rs) keeps one hidden 1x1 `<textarea>` (and an `<input type=password>`) that
takes focus for the focused blit text input. That is enough for typing and composition, but not for forms:

- autofill and password managers anchor to a control with a `name`, an `autocomplete` token and a `type`, inside a
  `<form>`, and often ignore invisible or 1x1 ones;
- they fill several controls at once, such as the username while the password is focused, so every field of the
  form must exist at the same time, not only the focused one;
- a manager offers to save when a form is submitted, which needs a form to submit.

## Design

### Core (`blit`)

```rust
FormMeta::new("login", "email")
    .autocomplete("username")
    .field_type(FieldType::Email)
    .required(true)
    .max_length(Some(254))
    .enter_key_hint(Some(EnterKeyHint::Next))
    .label("Email")
    .invalid(false)
    .input_mode(InputMode::Email);

ui.form_field(meta, value, selection, multiline); // registers this node for this build
ui.submit_form("login");                          // the app submitted the group
ui.confirm_form("login");                         // the submit was accepted, the credentials may be stored
tree.form_fields();  // FormFieldView { field, bounds, clip, inert }, valid after layout
tree.form_submits(); // group names submitted in the latest build
tree.form_confirms(); // group names confirmed in the latest build
```

`blit_gui_widget::TextInput::form(meta)` registers the input after it drives. Registration is per build, so a field
that stops being built is gone. The value is given for passwords too, because a real password control has to hold
what a manager fills. Nothing is collected unless an input opts in.

### Web (`blit-web`)

- **Mapping.** One `<form id="blit-form-NAME" autocomplete="on" novalidate>` per group, in a container that follows
  the canvas like the accessibility mirror's. Per field one control (`<textarea>` for multiline) with `name`,
  `type`, `autocomplete`, `required`, `minlength`, `maxlength`, `enterkeyhint`, `inputmode` (only when not `Text`, an
  explicit `text` would replace the layout the `type` implies), `aria-label`, `aria-invalid`. A number is a text
  control with a numeric `inputmode`, because the value of a number control hides partial input such as `1.`.
- **Geometry.** Absolute inside the container at the field's bounds in css pixels, re-placed every frame that builds
  and whenever the canvas moves. Controls are transparent (`color`, `background`, caret, selection, placeholder),
  have `pointer-events: none` (the canvas gets the pointer, blit moves focus), `tabindex=-1` (blit owns Tab). A field
  clipped away entirely keeps its box and gets a `clip-path` instead of being hidden, since browsers fill only
  controls they count as visible. A field under an inert subtree gets `inert`.
- **Values.** `ValueSync` tracks per field the last value blit had and the last the control had. blit's edits are
  written to the control after the frame (not while composing). What a control holds that blit does not, autofill
  or a manager, reaches blit as `Action::SetText` before the next build, for focused and unfocused fields alike.
  Triggers: `input` and `change` events; the animation the stylesheet puts on `:-webkit-autofill` and `:autofill`
  (its `animationstart` is how Chrome announces a fill); and a poll of every control for about 180 frames after such
  an announcement, because Chrome withholds an autofilled password value until the page is touched and a manager may
  fill without an event. A value that reads back normalised (an email trimmed) is not an edit.
- **Focus.** The focused field's control takes focus (`preventScroll`) in place of the shared hidden fields, and
  `Ime` drives its selection and composition state as before; `beforeinput` is still cancelled and typing,
  composition, soft keyboard edits, Enter and paste go through blit's text state. Fields without metadata keep the
  hidden fields.
- **Submit.** After the frame's controls are up to date, a submitted group runs `form.requestSubmit()`; a `submit`
  listener cancels the navigation (the app handles the data). Nothing is stored yet: a submit the server then rejects,
  such as for a wrong password, must not be offered for saving. The app calls `Ui::confirm_form` once the submit was
  accepted, and only then, where `PasswordCredential` exists (Chromium), the form is handed to
  `navigator.credentials.store(new PasswordCredential(form))`, which makes Chrome offer to save even though the page
  never navigates. An app without a server confirms in the same build as the submit; a real app confirms after the
  server accepts, while the form's fields are still built (a group whose last field disappears has its `<form>`
  removed, which Chrome reads as the end of a sign in, and a confirmation after that finds nothing). Firefox and
  Safari have no credential API and rely on the submit and the removal.
- **Value races.** The control the input method owns holds text blit has not built yet (a composition that just
  committed, such as Android Gboard composing in the middle of a text right after focusing). While the 30 or 180
  frame watch runs, `ValueSync` therefore ignores that control unless the browser announced a fill for it, and the
  build that applies the commit writes blit's text back to the control. An extension that fills the focused field
  sets the value and sends `input` without that announcement, so an `input` or `change` event on the owned control is
  an external fill unless an edit of blit's own came before it: `beforeinput`, `compositionstart` and `compositionend`
  mark the field as edited, and the next build that applies blit's text clears the mark. While the mark is set the poll skips the
  owned control; once a build cleared it the poll treats the control like any other, so a fill that arrived while it was
  set is still picked up within the watch. A build that ends a composition's edit also reconciles: text the input
  method left in the control that blit dropped (a cancelled composition that could not be cancelled in the control) is
  overwritten with blit's value, so a later `change` on blur cannot bring it back.
- **DOM churn.** A control remembers the attributes and the placement it was last given and a frame writes only the
  difference.
- **Events during a frame.** A focus or composition event the browser dispatches while a frame runs (the host is
  borrowed) is queued and handled when the frame ends, followed by a frame, instead of dropped. A release event only
  counts for the element that holds the focus for the input method, so the blur of the control it just let go of
  does not clear its state.
- **Accessibility.** With the mirror on, the mirror's `<input>` is the accessible element and takes the keyboard (as
  today, [`Mirror::input_has_focus`]); the form controls get `aria-hidden="true"` so a field is not announced twice, and
  still take fills. With the mirror off the form controls carry `aria-label` and are the only real elements, but
  they are not tab stops, so a screen reader user is expected to turn the mirror on (0010).

## Platform notes

Desktop, Android and TUI hosts never read `Tree::form_fields`, so the metadata is a no-op there; `form_field`
costs one `String` allocation per metadata field and build.

## Alternatives considered

- *Reuse the mirror's inputs as form controls.* The mirror exists only when accessibility is on and has no form
  grouping; autofill must work for everybody.
- *One shared hidden field, retyped per focus.* Cannot fill several fields, no anchor for a manager.
- *Controls that take pointer events.* Would need forwarding every pointer event to the canvas and fight with blit's
  hit testing for little gain; the cost is that a manager's key icon, drawn by the browser inside the control, cannot
  be clicked directly.

## Open questions

- Chrome's autofill popup on a programmatic `focus()` after a canvas click: shown by Chrome in practice when the
  click is a user gesture, to be confirmed on real browsers and mobile.
- Android native soft keyboard and IME in `blit-desktop`, select/checkbox/radio as native controls, file inputs.

## Done when

- [x] form metadata and registration in `blit` and the text input widget
- [x] `blit-web` form layer with value sync, focus, submit
- [x] unit tests of attribute mapping, geometry and value sync rules
- [ ] verified with a real password manager and a mobile browser
