//! form metadata of a text input, for hosts that give the browser real form controls
//!
//! a text input that carries a [`FormMeta`] registers itself with [`Ui::form_field`](crate::Ui::form_field).
//! the host reads the registered fields from [`Tree::form_fields`](crate::Tree::form_fields) after layout and may
//! mirror them as native controls, so that autofill, password managers and the platform keyboard see a real form.
//! hosts without such controls ignore all of it

use alloc::string::String;

use crate::{Id, Rect, input::InputMode};

/// the kind of value a field holds, which a browser maps to the `type` attribute
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FieldType {
    #[default]
    Text,
    Email,
    Password,
    Telephone,
    Url,
    Number,
    Search,
}

impl FieldType {
    /// the html `type` attribute
    pub const fn name(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Email => "email",
            Self::Password => "password",
            Self::Telephone => "tel",
            Self::Url => "url",
            Self::Number => "number",
            Self::Search => "search",
        }
    }
}

/// the label of the enter key on a soft keyboard, the html `enterkeyhint`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnterKeyHint {
    Enter,
    Done,
    Go,
    Next,
    Previous,
    Search,
    Send,
}

impl EnterKeyHint {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Enter => "enter",
            Self::Done => "done",
            Self::Go => "go",
            Self::Next => "next",
            Self::Previous => "previous",
            Self::Search => "search",
            Self::Send => "send",
        }
    }
}

/// what a host needs to make a text input a member of a form
///
/// `form` groups fields: a host makes one form per group. `autocomplete` is an html autofill token such as
/// `username`, `email`, `current-password`, `new-password`, `one-time-code`, `name`, `tel` or `street-address`,
/// or `off`
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FormMeta {
    pub form: String,
    pub name: String,
    pub autocomplete: String,
    pub field_type: FieldType,
    pub required: bool,
    pub min_length: Option<u32>,
    pub max_length: Option<u32>,
    pub enter_key_hint: Option<EnterKeyHint>,
    /// the accessible name of the control, which is `aria-label`
    pub label: String,
    /// the value fails validation, which is `aria-invalid`
    pub invalid: bool,
    /// the keyboard a touch host shows, the `type` already implies one so `Text` leaves it to the `type`
    pub input_mode: InputMode,
}

impl FormMeta {
    pub fn new(form: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            form: form.into(),
            name: name.into(),
            ..Self::default()
        }
    }

    pub fn autocomplete(mut self, token: impl Into<String>) -> Self {
        self.autocomplete = token.into();
        self
    }

    pub fn field_type(mut self, field_type: FieldType) -> Self {
        self.field_type = field_type;
        self
    }

    pub fn required(mut self, required: bool) -> Self {
        self.required = required;
        self
    }

    pub fn min_length(mut self, length: Option<u32>) -> Self {
        self.min_length = length;
        self
    }

    pub fn max_length(mut self, length: Option<u32>) -> Self {
        self.max_length = length;
        self
    }

    pub fn enter_key_hint(mut self, hint: Option<EnterKeyHint>) -> Self {
        self.enter_key_hint = hint;
        self
    }

    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }

    pub fn invalid(mut self, invalid: bool) -> Self {
        self.invalid = invalid;
        self
    }

    pub fn input_mode(mut self, mode: InputMode) -> Self {
        self.input_mode = mode;
        self
    }
}

/// a text input registered as a form field in one build
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormField {
    pub id: Id,
    pub meta: FormMeta,
    /// the edited text, which is also given for a password so a native control can hold what a password manager fills
    pub value: String,
    /// the selected byte range of `value`
    pub selection: (usize, usize),
    /// the field is multiline
    pub multiline: bool,
}

/// a registered field with its place in the latest layout
#[derive(Clone, Copy, Debug)]
pub struct FormFieldView<'a, T> {
    pub field: &'a FormField,
    pub bounds: Rect<T>,
    /// the area the layout clips the field to, the screen when nothing clips it
    pub clip: Rect<T>,
    /// the field sits under an inert subtree, such as a page behind a modal
    pub inert: bool,
}

impl<T: crate::Scalar> FormFieldView<'_, T> {
    /// the part of the field that shows, none when it is clipped away entirely
    pub fn visible(&self) -> Option<Rect<T>> {
        self.bounds.intersection(self.clip)
    }
}
