//! the rules of the form layer that need no browser: which attributes a field gets, where its
//! element sits, and which side of a value change wins
//!
//! see [`crate::forms`] for the dom that applies them

use std::collections::{HashMap, HashSet};

use blit::{FieldType, FormMeta, Id, Rect, input::InputMode};

/// the `type` attribute, a number is a text control because the value of a number control hides input such as `1.`
/// and `-` while it is typed, which would erase it from blit's state
pub fn type_attribute(field_type: FieldType) -> &'static str {
    match field_type {
        FieldType::Number => "text",
        other => other.name(),
    }
}

fn mode_name(mode: InputMode) -> Option<&'static str> {
    match mode {
        // the keyboard of the `type` stands, an explicit `text` would replace the email or tel layout
        InputMode::Text => None,
        InputMode::Decimal => Some("decimal"),
        InputMode::Numeric => Some("numeric"),
        InputMode::Telephone => Some("tel"),
        InputMode::Email => Some("email"),
        InputMode::Url => Some("url"),
        InputMode::Search => Some("search"),
    }
}

/// the attributes of a form control, `None` removes one
///
/// `multiline` picks a `<textarea>`, which has no `type`
pub fn attributes(meta: &FormMeta, multiline: bool) -> Vec<(&'static str, Option<String>)> {
    let some = |text: &str| (!text.is_empty()).then(|| text.to_owned());
    let flag = |on: bool| on.then(String::new);
    let mut attributes = vec![
        ("name", some(&meta.name)),
        ("autocomplete", some(&meta.autocomplete)),
        ("required", flag(meta.required)),
        ("minlength", meta.min_length.map(|length| length.to_string())),
        ("maxlength", meta.max_length.map(|length| length.to_string())),
        ("enterkeyhint", meta.enter_key_hint.map(|hint| hint.name().to_owned())),
        ("aria-label", some(&meta.label)),
        ("aria-invalid", meta.invalid.then(|| "true".to_owned())),
        ("inputmode", mode_name(meta.input_mode).map(str::to_owned)),
    ];
    if !multiline {
        attributes.push(("type", Some(type_attribute(meta.field_type).to_owned())));
    }
    attributes
}

/// the attributes of `next` that differ from what `applied` already put on the control, the first application leaves
/// out the ones that are unset
pub fn changed_attributes(
    applied: Option<&[(&'static str, Option<String>)]>,
    next: &[(&'static str, Option<String>)],
) -> Vec<(&'static str, Option<String>)> {
    next.iter()
        .filter(|(name, value)| match applied {
            Some(applied) => applied
                .iter()
                .find(|(old, _)| old == name)
                .is_none_or(|(_, old)| old != value),
            None => value.is_some(),
        })
        .cloned()
        .collect()
}

/// where a control sits in the container that follows the canvas, in css pixels
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
    /// `clip-path: inset(top right bottom left)` in css pixels, the part the layout clips away
    pub inset: Option<[f64; 4]>,
}

/// `factor` is css pixels per logical pixel
///
/// a field clipped away entirely is clipped by its inset rather than hidden, a browser fills only fields it counts
/// as visible so the form keeps working while a field is scrolled out
pub fn place(bounds: Rect<f32>, clip: Rect<f32>, factor: f64) -> Placement {
    let to_css = |value: f32| f64::from(value) * factor;
    let (width, height) = (to_css(bounds.width).max(1.0), to_css(bounds.height).max(1.0));
    let inset = match bounds.intersection(clip) {
        Some(shown) if shown == bounds => None,
        Some(shown) => Some([
            to_css(shown.y - bounds.y),
            to_css(bounds.x + bounds.width - shown.x - shown.width),
            to_css(bounds.y + bounds.height - shown.y - shown.height),
            to_css(shown.x - bounds.x),
        ]),
        None => Some([height / 2.0, width / 2.0, height / 2.0, width / 2.0]),
    };
    Placement {
        left: to_css(bounds.x),
        top: to_css(bounds.y),
        width,
        height,
        inset,
    }
}

#[derive(Debug, Default)]
struct Seen {
    /// the value blit last had, or was told to have
    blit: String,
    /// the value the control last had, or was written
    dom: String,
}

/// decides which side of a value change wins, so autofill reaches blit and blit's edits reach the control
/// without either overwriting the other
#[derive(Debug, Default)]
pub struct ValueSync {
    seen: HashMap<Id, Seen>,
    /// fields the browser announced a fill for, which may change even while an input method owns them
    announced: HashSet<Id>,
    /// fields with an edit blit handles itself (a `beforeinput`, a composition) that the next build has not applied,
    /// the control may hold its text meanwhile
    edited: HashSet<Id>,
    /// the part of `edited` that involves a composition, whose text the control may keep although blit dropped it
    composed: HashSet<Id>,
}

impl ValueSync {
    /// a control exists for `id` holding `dom`, which is what blit has too
    pub fn created(&mut self, id: Id, dom: &str) {
        self.seen.insert(
            id,
            Seen {
                blit: dom.to_owned(),
                dom: dom.to_owned(),
            },
        );
    }

    pub fn forget(&mut self, id: Id) {
        self.seen.remove(&id);
        self.announced.remove(&id);
        self.edited.remove(&id);
        self.composed.remove(&id);
    }

    /// a composition started or ended in the control, an edit that may leave text in it that blit does not keep
    pub fn composed(&mut self, id: Id) {
        self.edited.insert(id);
        self.composed.insert(id);
    }

    /// an edit of the control that blit handles itself arrived, typing, a paste or a composition, so a value the
    /// control holds until the next build is not an external one
    pub fn edited(&mut self, id: Id) {
        self.edited.insert(id);
    }

    /// the text blit takes for an `input` or `change` event of the control, which an extension that fills the focused
    /// field sends without the browser announcing it. `owned` is whether the input method holds the control
    ///
    /// an event that no edit of blit's own came before is a fill, whichever field has the focus
    pub fn dom_event(&mut self, id: Id, dom: &str, owned: bool) -> Option<String> {
        let held = owned && self.edited.contains(&id);
        self.dom_changed(id, dom, held)
    }

    /// whether the control must be written `blit`, the value of the field in this build, `dom` is what the control
    /// holds
    ///
    /// a composition owns the control's text until it ends, a change blit made meanwhile is kept for after. the build
    /// that ends a composition's edit also reconciles: text the input method left in the control that blit dropped (a
    /// cancelled composition) is written over, so a later `change` cannot bring it back. an edit of another kind
    /// leaves the control to the poll, which takes a fill that arrived while the field was marked
    pub fn blit_changed(&mut self, id: Id, blit: &str, composing: bool, dom: &str) -> bool {
        let Some(seen) = self.seen.get_mut(&id) else {
            return false;
        };
        if composing {
            return false;
        }
        // the build applied what blit handled
        self.edited.remove(&id);
        let reconcile = self.composed.remove(&id) && dom != blit;
        if seen.blit == blit && !reconcile {
            return false;
        }
        seen.blit = blit.to_owned();
        true
    }

    /// the control was written, `read` is what it holds now, which a control may normalise
    pub fn wrote(&mut self, id: Id, read: &str) {
        if let Some(seen) = self.seen.get_mut(&id) {
            seen.dom = read.to_owned();
        }
    }

    /// the browser announced a fill of the control, so its next change comes from the browser even where the input
    /// method owns the field
    pub fn announced(&mut self, id: Id) {
        self.announced.insert(id);
    }

    /// no fill is expected any more
    pub fn settled(&mut self) {
        self.announced.clear();
    }

    /// the text blit takes when the control holds `dom` now, `None` when nothing came from the browser
    ///
    /// an autofill, a password manager or a drop changes a control without blit's help. a `held` control is left
    /// alone: one in the middle of a composition, whose text reaches blit when it ends, and the one the input method
    /// owns, which holds text blit has not built yet, such as a composition that just committed. a fill announced for
    /// the control still gets through
    pub fn dom_changed(&mut self, id: Id, dom: &str, held: bool) -> Option<String> {
        let announced = self.announced.contains(&id);
        let seen = self.seen.get_mut(&id)?;
        if (held && !announced) || seen.dom == dom {
            return None;
        }
        self.announced.remove(&id);
        seen.dom = dom.to_owned();
        if seen.blit == dom {
            return None;
        }
        // blit gets it with this build and has no need of writing it back
        seen.blit = dom.to_owned();
        Some(dom.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use blit::EnterKeyHint;

    use super::*;

    fn id(index: u64) -> Id {
        Id::from_bits((1 << 32) | index).unwrap()
    }

    fn value<'a>(attributes: &'a [(&'static str, Option<String>)], name: &str) -> Option<&'a str> {
        attributes
            .iter()
            .find(|(attribute, _)| *attribute == name)
            .and_then(|(_, value)| value.as_deref())
    }

    #[test]
    fn a_field_maps_to_attributes() {
        let meta = FormMeta::new("login", "email")
            .autocomplete("username")
            .field_type(FieldType::Email)
            .required(true)
            .max_length(Some(64))
            .enter_key_hint(Some(EnterKeyHint::Next))
            .label("Email")
            .invalid(true);
        let attributes = attributes(&meta, false);
        assert_eq!(value(&attributes, "name"), Some("email"));
        assert_eq!(value(&attributes, "autocomplete"), Some("username"));
        assert_eq!(value(&attributes, "type"), Some("email"));
        assert_eq!(value(&attributes, "required"), Some(""));
        assert_eq!(value(&attributes, "maxlength"), Some("64"));
        assert_eq!(value(&attributes, "enterkeyhint"), Some("next"));
        assert_eq!(value(&attributes, "aria-label"), Some("Email"));
        assert_eq!(value(&attributes, "aria-invalid"), Some("true"));
        // the type picks the keyboard, an explicit text mode would replace it
        assert_eq!(value(&attributes, "inputmode"), None);
    }

    #[test]
    fn unset_attributes_are_removed() {
        let attributes = attributes(&FormMeta::new("f", "n").input_mode(InputMode::Numeric), true);
        assert_eq!(value(&attributes, "inputmode"), Some("numeric"));
        assert!(
            attributes
                .iter()
                .any(|(name, value)| *name == "required" && value.is_none())
        );
        assert!(
            attributes
                .iter()
                .any(|(name, value)| *name == "aria-invalid" && value.is_none())
        );
        // a textarea has no type
        assert!(!attributes.iter().any(|(name, _)| *name == "type"));
    }

    #[test]
    fn only_changed_attributes_are_applied() {
        let meta = FormMeta::new("f", "n").required(true).invalid(true);
        let first = attributes(&meta, false);
        // the first application skips what is unset
        let initial = changed_attributes(None, &first);
        assert!(initial.iter().all(|(_, value)| value.is_some()));
        assert!(initial.iter().any(|(name, _)| *name == "required"));
        // nothing changed, nothing to write
        assert!(changed_attributes(Some(&first), &first).is_empty());
        // a flag turned off is removed, the rest stands
        let next = attributes(&meta.clone().invalid(false), false);
        assert_eq!(changed_attributes(Some(&first), &next), [("aria-invalid", None)]);
    }

    #[test]
    fn a_number_is_a_text_control() {
        assert_eq!(type_attribute(FieldType::Number), "text");
        assert_eq!(type_attribute(FieldType::Password), "password");
        assert_eq!(type_attribute(FieldType::Telephone), "tel");
    }

    #[test]
    fn placement_scales_to_css_pixels() {
        let bounds = Rect::new(10.0, 20.0, 100.0, 30.0);
        let placed = place(bounds, Rect::new(0.0, 0.0, 800.0, 600.0), 1.5);
        assert_eq!(
            (placed.left, placed.top, placed.width, placed.height),
            (15.0, 30.0, 150.0, 45.0)
        );
        assert_eq!(placed.inset, None);
    }

    #[test]
    fn a_clipped_field_keeps_its_box_and_loses_the_clipped_part() {
        let bounds = Rect::new(0.0, 0.0, 100.0, 40.0);
        let clip = Rect::new(0.0, 10.0, 60.0, 100.0);
        let placed = place(bounds, clip, 1.0);
        assert_eq!(
            (placed.left, placed.top, placed.width, placed.height),
            (0.0, 0.0, 100.0, 40.0)
        );
        assert_eq!(placed.inset, Some([10.0, 40.0, 0.0, 0.0]));
        let away = place(bounds, Rect::new(500.0, 500.0, 10.0, 10.0), 1.0);
        assert!(away.inset.is_some());
    }

    #[test]
    fn blit_edits_are_written_once() {
        let mut sync = ValueSync::default();
        sync.created(id(1), "");
        assert!(!sync.blit_changed(id(1), "", false, ""));
        assert!(sync.blit_changed(id(1), "a", false, "a"));
        sync.wrote(id(1), "a");
        assert!(!sync.blit_changed(id(1), "a", false, "a"));
        // an unknown field is not ours to write
        assert!(!sync.blit_changed(id(2), "a", false, "a"));
    }

    #[test]
    fn a_composition_keeps_the_control() {
        let mut sync = ValueSync::default();
        sync.created(id(1), "");
        assert!(!sync.blit_changed(id(1), "x", true, "x"));
        assert!(sync.blit_changed(id(1), "x", false, "x"));
        sync.wrote(id(1), "x");
        assert_eq!(sync.dom_changed(id(1), "xy", true), None);
        assert_eq!(sync.dom_changed(id(1), "xy", false), Some("xy".into()));
    }

    #[test]
    fn autofill_reaches_blit_once() {
        let mut sync = ValueSync::default();
        sync.created(id(1), "");
        assert_eq!(
            sync.dom_changed(id(1), "ada@example.com", false),
            Some("ada@example.com".into())
        );
        assert_eq!(sync.dom_changed(id(1), "ada@example.com", false), None);
        // blit now holds it, so it is not written back
        assert!(!sync.blit_changed(id(1), "ada@example.com", false, "ada@example.com"));
    }

    #[test]
    fn a_value_blit_rejected_is_written_back() {
        let mut sync = ValueSync::default();
        sync.created(id(1), "");
        assert_eq!(sync.dom_changed(id(1), "toolong", false), Some("toolong".into()));
        // blit kept "tool" because of the maximum length
        assert!(sync.blit_changed(id(1), "tool", false, "tool"));
        sync.wrote(id(1), "tool");
        assert_eq!(sync.dom_changed(id(1), "tool", false), None);
    }

    #[test]
    fn a_normalised_value_is_not_an_edit() {
        let mut sync = ValueSync::default();
        sync.created(id(1), "");
        // the control trims what it is given, which is what it reads back
        assert!(sync.blit_changed(id(1), "a ", false, "a "));
        sync.wrote(id(1), "a");
        assert_eq!(sync.dom_changed(id(1), "a", false), None);
        assert!(!sync.blit_changed(id(1), "a ", false, "a "));
    }

    #[test]
    fn a_dom_value_equal_to_blits_is_not_an_edit() {
        let mut sync = ValueSync::default();
        sync.created(id(1), "");
        assert!(sync.blit_changed(id(1), "a", false, "a"));
        // the control reads back before the write was recorded
        assert_eq!(sync.dom_changed(id(1), "a", false), None);
    }

    #[test]
    fn a_composition_commit_in_the_watch_window_is_not_an_edit() {
        let mut sync = ValueSync::default();
        sync.created(id(1), "ab");
        // the input method committed "abXY" into the control, blit takes it with the next build and the frame looked
        // at the control first
        assert_eq!(sync.dom_changed(id(1), "abXY", true), None);
        // the build applied the commit, blit's text goes back to the control and the sides agree
        assert!(sync.blit_changed(id(1), "abXY", false, "abXY"));
        sync.wrote(id(1), "abXY");
        assert_eq!(sync.dom_changed(id(1), "abXY", true), None);
        assert_eq!(sync.dom_changed(id(1), "abXY", false), None);
    }

    #[test]
    fn an_announced_fill_reaches_blit_on_the_owned_field() {
        let mut sync = ValueSync::default();
        sync.created(id(1), "");
        sync.announced(id(1));
        assert_eq!(sync.dom_changed(id(1), "ada", true), Some("ada".into()));
        // one announcement is one fill
        assert_eq!(sync.dom_changed(id(1), "adam", true), None);
        // an announcement for another field changes nothing here
        sync.created(id(2), "");
        sync.announced(id(1));
        assert_eq!(sync.dom_changed(id(2), "x", true), None);
        sync.forget(id(1));
        sync.created(id(1), "");
        assert_eq!(sync.dom_changed(id(1), "x", true), None);
    }

    #[test]
    fn typing_handled_by_blit_is_not_written_twice() {
        let mut sync = ValueSync::default();
        sync.created(id(1), "ab");
        // beforeinput was cancelled, the control keeps its text and no input event follows
        sync.edited(id(1));
        assert_eq!(sync.dom_event(id(1), "ab", true), None);
        assert!(sync.blit_changed(id(1), "abc", false, "abc"));
        sync.wrote(id(1), "abc");
        assert_eq!(sync.dom_event(id(1), "abc", true), None);
        assert_eq!(sync.dom_changed(id(1), "abc", true), None);
    }

    #[test]
    fn a_composition_commit_is_not_an_external_fill() {
        let mut sync = ValueSync::default();
        sync.created(id(1), "ab");
        sync.edited(id(1));
        assert_eq!(sync.dom_event(id(1), "abXY", true), None);
        // the build applies it and the edit is over
        assert!(sync.blit_changed(id(1), "abXY", false, "abXY"));
        sync.wrote(id(1), "abXY");
        assert_eq!(sync.dom_event(id(1), "abXY", true), None);
    }

    #[test]
    fn an_unannounced_fill_of_the_owned_field_reaches_blit() {
        let mut sync = ValueSync::default();
        sync.created(id(1), "");
        // a password manager extension sets the value and sends input, no announcement and no edit of blit's
        assert_eq!(sync.dom_event(id(1), "hunter2", true), Some("hunter2".into()));
        assert_eq!(sync.dom_event(id(1), "hunter2", true), None);
        // once the build applied an edit, a later extension fill still counts
        sync.edited(id(1));
        assert!(sync.blit_changed(id(1), "hunter2x", false, "hunter2x"));
        sync.wrote(id(1), "hunter2x");
        assert_eq!(sync.dom_event(id(1), "other", true), Some("other".into()));
    }

    #[test]
    fn a_fill_while_marked_is_taken_after_the_mark_clears() {
        let mut sync = ValueSync::default();
        sync.created(id(1), "ab");
        sync.edited(id(1));
        // an extension fills while blit's own edit is pending, the poll leaves it
        assert_eq!(sync.dom_event(id(1), "hunter2", true), None);
        // the build applies the edit, which left the text as it was, and clears the mark without touching the control
        assert!(!sync.blit_changed(id(1), "ab", false, "hunter2"));
        assert_eq!(sync.dom_event(id(1), "hunter2", true), Some("hunter2".into()));
        assert_eq!(sync.dom_event(id(1), "hunter2", true), None);
    }

    #[test]
    fn a_composition_commit_in_the_watch_window_gives_no_text() {
        let mut sync = ValueSync::default();
        sync.created(id(1), "ab");
        sync.composed(id(1));
        assert_eq!(sync.dom_event(id(1), "abXY", true), None);
        // the build applies the commit and writes it back, the poll after it agrees
        assert!(sync.blit_changed(id(1), "abXY", false, "abXY"));
        sync.wrote(id(1), "abXY");
        assert_eq!(sync.dom_event(id(1), "abXY", true), None);
    }

    #[test]
    fn a_cancelled_composition_does_not_leave_its_text() {
        let mut sync = ValueSync::default();
        sync.created(id(1), "ab");
        sync.composed(id(1));
        // a composition that could not be cancelled left "X", blit kept "ab"
        assert_eq!(sync.dom_event(id(1), "abX", true), None);
        assert!(sync.blit_changed(id(1), "ab", false, "abX"));
        sync.wrote(id(1), "ab");
        assert_eq!(sync.dom_event(id(1), "ab", true), None);
        // a change on blur carries the control's value, which is blit's
        assert_eq!(sync.dom_event(id(1), "ab", false), None);
        assert!(!sync.blit_changed(id(1), "ab", false, "ab"));
    }

    #[test]
    fn forgotten_fields_are_not_tracked() {
        let mut sync = ValueSync::default();
        sync.created(id(1), "");
        sync.forget(id(1));
        assert_eq!(sync.dom_changed(id(1), "x", false), None);
    }
}
