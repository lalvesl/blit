//! the hidden text area that carries text, input methods and the on-screen keyboard
//!
//! a canvas is not editable, so a browser opens no keyboard for it and sends no composition events.
//! a focused blit text widget reports itself through [`WebContext::text_field`](crate::WebContext::text_field)
//! and the text area takes focus at the caret

use wasm_bindgen::JsCast;
use web_sys::{HtmlCanvasElement, HtmlTextAreaElement};

use crate::context::TextField;

const STYLE: &str = "position:fixed;left:0;top:0;width:1px;height:1px;margin:0;padding:0;border:0;opacity:0;\
    pointer-events:none;resize:none;overflow:hidden;z-index:-1;font-size:16px;caret-color:transparent;";

pub struct Ime {
    pub element: HtmlTextAreaElement,
    /// the text area holds focus because a text widget does
    pub active: bool,
    hints: Option<(&'static str, &'static str)>,
}

impl Ime {
    pub fn new(canvas: &HtmlCanvasElement) -> Result<Self, wasm_bindgen::JsValue> {
        let document = canvas.owner_document().ok_or("canvas has no document")?;
        let element = document.create_element("textarea")?.dyn_into::<HtmlTextAreaElement>()?;
        element.set_attribute("style", STYLE)?;
        element.set_attribute("aria-hidden", "true")?;
        element.set_attribute("tabindex", "-1")?;
        element.set_attribute("autocomplete", "off")?;
        element.set_attribute("autocorrect", "off")?;
        element.set_attribute("autocapitalize", "off")?;
        element.set_attribute("spellcheck", "false")?;
        match canvas.parent_node() {
            Some(parent) => parent.append_child(&element)?,
            None => document.body().ok_or("document has no body")?.append_child(&element)?,
        };
        Ok(Self {
            element,
            active: false,
            hints: None,
        })
    }

    /// follows the build's reported field, `physical` converts logical pixels to css pixels
    pub fn apply(&mut self, field: Option<TextField>, canvas: &HtmlCanvasElement, physical: f64) {
        let Some(field) = field else {
            if self.active {
                self.active = false;
                self.element.set_value("");
                let _ = self.element.blur();
                let _ = canvas.focus();
            }
            return;
        };
        let hints = (field.mode.name(), field.enter.name());
        if self.hints != Some(hints) {
            self.hints = Some(hints);
            let _ = self.element.set_attribute("inputmode", hints.0);
            let _ = self.element.set_attribute("enterkeyhint", hints.1);
        }
        let caret = field.caret.unwrap_or(field.area);
        let rect = canvas.get_bounding_client_rect();
        let style = self.element.style();
        let _ = style.set_property("left", &format!("{}px", rect.left() + f64::from(caret.x) * physical));
        let _ = style.set_property("top", &format!("{}px", rect.top() + f64::from(caret.y) * physical));
        let _ = style.set_property(
            "height",
            &format!("{}px", (f64::from(caret.height) * physical).max(1.0)),
        );
        if !self.active {
            self.active = true;
            let _ = self.element.focus();
        }
    }
}
