//! the hidden text field that carries text, input methods and the on-screen keyboard
//!
//! a canvas is not editable, so a browser opens no keyboard for it and sends no composition events.
//! a focused blit text input reports itself through [`Tree::text_input`](blit::Tree::text_input)
//! and a hidden `<textarea>`, or an `<input type=password>` for a password, takes focus at the caret

use blit::{
    FormField,
    input::{InputMode, TextInputRequest},
};
use wasm_bindgen::JsCast;
use web_sys::{FocusOptions, HtmlCanvasElement, HtmlElement, HtmlInputElement, HtmlTextAreaElement};

const STYLE: &str = "position:fixed;left:0;top:0;width:1px;height:1px;margin:0;padding:0;border:0;opacity:0;\
    pointer-events:none;resize:none;overflow:hidden;z-index:-1;font-size:16px;caret-color:transparent;";

pub struct Ime {
    text: HtmlTextAreaElement,
    secret: HtmlInputElement,
    /// the control of a form field that holds the focus instead of the hidden fields
    form: Option<HtmlElement>,
    /// the field holds focus because a text input does
    pub active: bool,
    /// an input method is composing, so the field's text is not ours to replace
    pub composing: bool,
    /// the id of the request the field mirrors, a new one replaces its text and selection
    id: Option<blit::Id>,
    password: bool,
    mode: Option<InputMode>,
}

/// the `inputmode` hint, which picks the on-screen keyboard layout
fn mode_name(mode: InputMode) -> &'static str {
    match mode {
        InputMode::Text => "text",
        InputMode::Decimal => "decimal",
        InputMode::Numeric => "numeric",
        InputMode::Telephone => "tel",
        InputMode::Email => "email",
        InputMode::Url => "url",
        InputMode::Search => "search",
    }
}

fn prepare(element: &HtmlElement, parent: &web_sys::Node) -> Result<(), wasm_bindgen::JsValue> {
    element.set_attribute("style", STYLE)?;
    element.set_attribute("aria-hidden", "true")?;
    element.set_attribute("tabindex", "-1")?;
    element.set_attribute("autocomplete", "off")?;
    element.set_attribute("autocorrect", "off")?;
    element.set_attribute("autocapitalize", "off")?;
    element.set_attribute("spellcheck", "false")?;
    parent.append_child(element)?;
    Ok(())
}

/// the utf-16 offset of a byte offset, which is what a dom selection counts
fn utf16(text: &str, byte: usize) -> u32 {
    let byte = text.floor_char_boundary(byte);
    text[..byte].encode_utf16().count() as u32
}

impl Ime {
    pub fn new(canvas: &HtmlCanvasElement) -> Result<Self, wasm_bindgen::JsValue> {
        let document = canvas.owner_document().ok_or("canvas has no document")?;
        let text = document.create_element("textarea")?.dyn_into::<HtmlTextAreaElement>()?;
        let secret = document.create_element("input")?.dyn_into::<HtmlInputElement>()?;
        secret.set_type("password");
        let parent = match canvas.parent_node() {
            Some(parent) => parent,
            None => document.body().ok_or("document has no body")?.into(),
        };
        prepare(&text, &parent)?;
        prepare(&secret, &parent)?;
        // a secret field must stay out of the autofill and password manager heuristics of a page that is not a form
        secret.set_attribute("autocomplete", "off")?;
        Ok(Self {
            text,
            secret,
            form: None,
            active: false,
            composing: false,
            id: None,
            password: false,
            mode: None,
        })
    }

    /// both fields, which listen for the same events
    pub fn elements(&self) -> [HtmlElement; 2] {
        [self.text.clone().into(), self.secret.clone().into()]
    }

    pub fn clear(&self) {
        self.text.set_value("");
        self.secret.set_value("");
    }

    /// the field whose input method is composing
    pub fn composing_field(&self) -> Option<blit::Id> {
        if self.composing { self.id } else { None }
    }

    /// the field a form control of the input method holds, which blit's text may be behind
    pub fn owned_field(&self) -> Option<blit::Id> {
        if self.active && self.form.is_some() {
            self.id
        } else {
            None
        }
    }

    /// whether `target` is the element that holds the focus for the input method now
    pub fn holds(&self, target: &web_sys::EventTarget) -> bool {
        let current: &web_sys::EventTarget = &self.current();
        current == target
    }

    fn current(&self) -> HtmlElement {
        if let Some(form) = &self.form {
            form.clone()
        } else if self.password {
            self.secret.clone().into()
        } else {
            self.text.clone().into()
        }
    }

    fn value(&self) -> String {
        if let Some(form) = &self.form {
            form_value(form)
        } else if self.password {
            self.secret.value()
        } else {
            self.text.value()
        }
    }

    fn selection(&self) -> (Option<u32>, Option<u32>) {
        let range = if let Some(form) = &self.form {
            form_selection(form)
        } else if self.password {
            (self.secret.selection_start(), self.secret.selection_end())
        } else {
            (self.text.selection_start(), self.text.selection_end())
        };
        (range.0.ok().flatten(), range.1.ok().flatten())
    }

    /// follows the build's text input request, `physical` converts logical pixels to css pixels
    ///
    /// a field with a control of its own in the form layer passes it as `form`, with the field's value and
    /// selection. that control takes the focus where it already is, and the form layer owns its text and place
    pub fn apply(
        &mut self,
        request: Option<&TextInputRequest<f32>>,
        canvas: &HtmlCanvasElement,
        physical: f64,
        form: Option<(&HtmlElement, &FormField)>,
    ) {
        let Some(request) = request else {
            if self.active {
                self.active = false;
                self.composing = false;
                self.clear();
                let _ = self.current().blur();
                let _ = canvas.focus();
            }
            // a control that left the form layer is no longer ours to hold
            self.form = None;
            return;
        };
        let target = form.map(|(element, _)| element.clone());
        let switching = self.form != target || (target.is_none() && self.password != request.password);
        if self.active && switching {
            // another control takes over, so the first releases focus without refocusing the canvas
            if self.form.is_none() {
                self.clear();
            }
            let _ = self.current().blur();
            self.active = false;
            self.composing = false;
        }
        self.form = target;
        self.password = request.password;
        let element = self.current();
        // a form field already sits over its drawn field, and its type picks the keyboard
        if self.form.is_none() && self.mode != Some(request.mode) {
            self.mode = Some(request.mode);
            let _ = self.text.set_attribute("inputmode", mode_name(request.mode));
            let _ = self.secret.set_attribute("inputmode", mode_name(request.mode));
        }
        if self.form.is_none() {
            let rect = canvas.get_bounding_client_rect();
            let style = element.style();
            let _ = style.set_property(
                "left",
                &format!("{}px", rect.left() + f64::from(request.caret.x) * physical),
            );
            let _ = style.set_property(
                "top",
                &format!("{}px", rect.top() + f64::from(request.caret.y) * physical),
            );
            let _ = style.set_property(
                "height",
                &format!("{}px", (f64::from(request.caret.height) * physical).max(1.0)),
            );
        }
        if !self.active {
            self.active = true;
            if self.form.is_some() {
                let options = FocusOptions::new();
                options.set_prevent_scroll(true);
                let _ = element.focus_with_options(&options);
            } else {
                let _ = element.focus();
            }
        }
        // a different input starts from its own text, a composing one keeps the text the browser holds
        let changed = self.id != Some(request.id);
        self.id = Some(request.id);
        if changed {
            self.composing = false;
        }
        if self.composing {
            return;
        }
        // the secret of a password is only known to a form field, which the form layer wrote into its control
        let (value, selection) = match form {
            Some((_, field)) => (field.value.as_str(), field.selection),
            None => (request.value.as_str(), request.selection),
        };
        if self.form.is_none() && (changed || self.value() != value) {
            if self.password {
                self.secret.set_value(value);
            } else {
                self.text.set_value(value);
            }
        }
        let start = utf16(value, selection.0);
        let end = utf16(value, selection.1);
        if self.selection() != (Some(start), Some(end)) {
            let _ = match &self.form {
                Some(form) => form_set_selection(form, start, end),
                None if self.password => self.secret.set_selection_range(start, end),
                None => self.text.set_selection_range(start, end),
            };
        }
    }
}

fn form_value(element: &HtmlElement) -> String {
    if let Some(input) = element.dyn_ref::<HtmlInputElement>() {
        input.value()
    } else if let Some(area) = element.dyn_ref::<HtmlTextAreaElement>() {
        area.value()
    } else {
        String::new()
    }
}

fn form_selection(
    element: &HtmlElement,
) -> (
    Result<Option<u32>, wasm_bindgen::JsValue>,
    Result<Option<u32>, wasm_bindgen::JsValue>,
) {
    if let Some(input) = element.dyn_ref::<HtmlInputElement>() {
        (input.selection_start(), input.selection_end())
    } else if let Some(area) = element.dyn_ref::<HtmlTextAreaElement>() {
        (area.selection_start(), area.selection_end())
    } else {
        (Ok(None), Ok(None))
    }
}

fn form_set_selection(element: &HtmlElement, start: u32, end: u32) -> Result<(), wasm_bindgen::JsValue> {
    if let Some(input) = element.dyn_ref::<HtmlInputElement>() {
        // a control of a type that has no selection, such as email in some browsers, throws
        input.set_selection_range(start, end)
    } else if let Some(area) = element.dyn_ref::<HtmlTextAreaElement>() {
        area.set_selection_range(start, end)
    } else {
        Ok(())
    }
}
