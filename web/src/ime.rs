//! the hidden text field that carries text, input methods and the on-screen keyboard
//!
//! a canvas is not editable, so a browser opens no keyboard for it and sends no composition events.
//! a focused blit text input reports itself through [`Tree::text_input`](blit::Tree::text_input)
//! and a hidden `<textarea>`, or an `<input type=password>` for a password, takes focus at the caret

use blit::input::{InputMode, TextInputRequest};
use wasm_bindgen::JsCast;
use web_sys::{HtmlCanvasElement, HtmlElement, HtmlInputElement, HtmlTextAreaElement};

const STYLE: &str = "position:fixed;left:0;top:0;width:1px;height:1px;margin:0;padding:0;border:0;opacity:0;\
    pointer-events:none;resize:none;overflow:hidden;z-index:-1;font-size:16px;caret-color:transparent;";

pub struct Ime {
    text: HtmlTextAreaElement,
    secret: HtmlInputElement,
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

    fn current(&self) -> HtmlElement {
        if self.password {
            self.secret.clone().into()
        } else {
            self.text.clone().into()
        }
    }

    fn value(&self) -> String {
        if self.password {
            self.secret.value()
        } else {
            self.text.value()
        }
    }

    fn selection(&self) -> (Option<u32>, Option<u32>) {
        let range = if self.password {
            (self.secret.selection_start(), self.secret.selection_end())
        } else {
            (self.text.selection_start(), self.text.selection_end())
        };
        (range.0.ok().flatten(), range.1.ok().flatten())
    }

    /// follows the build's text input request, `physical` converts logical pixels to css pixels
    pub fn apply(&mut self, request: Option<&TextInputRequest<f32>>, canvas: &HtmlCanvasElement, physical: f64) {
        let Some(request) = request else {
            if self.active {
                self.active = false;
                self.composing = false;
                self.clear();
                let _ = self.current().blur();
                let _ = canvas.focus();
            }
            return;
        };
        if self.active && self.password != request.password {
            // the other kind of field takes over, so the first releases focus without refocusing the canvas
            self.clear();
            let _ = self.current().blur();
            self.active = false;
        }
        self.password = request.password;
        let element = self.current();
        if self.mode != Some(request.mode) {
            self.mode = Some(request.mode);
            let _ = self.text.set_attribute("inputmode", mode_name(request.mode));
            let _ = self.secret.set_attribute("inputmode", mode_name(request.mode));
        }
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
        if !self.active {
            self.active = true;
            let _ = element.focus();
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
        if changed || self.value() != request.value {
            if self.password {
                self.secret.set_value(&request.value);
            } else {
                self.text.set_value(&request.value);
            }
        }
        let start = utf16(&request.value, request.selection.0);
        let end = utf16(&request.value, request.selection.1);
        if self.selection() != (Some(start), Some(end)) {
            let _ = if self.password {
                self.secret.set_selection_range(start, end)
            } else {
                self.text.set_selection_range(start, end)
            };
        }
    }
}
