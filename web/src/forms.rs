//! real `<form>` elements under the canvas for text inputs that carry [`FormMeta`](blit::FormMeta)
//!
//! autofill and password managers work on real form controls: an `<input>` with a `name`, an `autocomplete` token and a
//! `type`, inside a `<form>`, with a believable size and place, filled all at once. the one hidden field of
//! [`crate::ime`] cannot be that, so every form field of the build gets a control of its own, laid over the
//! drawn field and transparent so the drawing shows through. controls take no pointer events, the canvas gets them
//! and blit moves focus. the focused field's control is the one [`crate::ime`] focuses, which keeps keyboard, input
//! method and paste as they are for any text input
//!
//! values go both ways with [`ValueSync`]: blit's text is written into the control, and what the browser puts into a
//! control by itself (autofill, a password manager, a drop) reaches blit as `Action::SetText`, whichever field is
//! focused. fields without form metadata keep the shared hidden field

use std::collections::{HashMap, HashSet};

use blit::{Action, FormField, Id, Tree, input::Input};
use wasm_bindgen::{JsCast, prelude::*};
use web_sys::{
    Document, Element, Event, HtmlCanvasElement, HtmlElement, HtmlFormElement, HtmlInputElement, HtmlTextAreaElement,
};

use crate::{
    context::WebContext,
    events::listen,
    formsync::{self, Placement, ValueSync},
    host::Shared,
};

/// names a control's key, which maps back to its field
const KEY: &str = "data-blit-field";
/// the animation the stylesheet runs on an autofilled control, its start is how Chrome announces a fill
const AUTOFILL: &str = "blit-autofill";

const CONTAINER: &str = "position:absolute;overflow:hidden;pointer-events:none;";

const STYLE: &str = "[data-blit-field]{position:absolute;margin:0;padding:0;border:0;outline:0;box-sizing:border-box;\
    background:transparent;color:transparent;caret-color:transparent;-webkit-text-fill-color:transparent;\
    pointer-events:none;resize:none;overflow:hidden;font-size:16px;line-height:1;box-shadow:none;}\
    [data-blit-field]::selection{background:transparent;}\
    [data-blit-field]::placeholder{color:transparent;}\
    [data-blit-forms] form{margin:0;padding:0;border:0;}\
    @keyframes blit-autofill{from{opacity:1}to{opacity:1}}\
    [data-blit-field]:-webkit-autofill{animation-name:blit-autofill;animation-duration:1ms;\
    -webkit-text-fill-color:transparent;transition:background-color 600000s 0s,color 600000s 0s;}\
    [data-blit-field]:autofill{animation-name:blit-autofill;animation-duration:1ms;\
    transition:background-color 600000s 0s,color 600000s 0s;}";

struct Control {
    element: HtmlElement,
    form: String,
    multiline: bool,
    key: u32,
    /// what the control was last given, a frame writes the difference only
    attributes: Option<Vec<(&'static str, Option<String>)>>,
    inert: bool,
    placement: Option<Placement>,
}

pub struct Forms {
    document: Document,
    container: HtmlElement,
    forms: HashMap<String, HtmlFormElement>,
    controls: HashMap<Id, Control>,
    keys: HashMap<u32, Id>,
    next_key: u32,
    pub sync: ValueSync,
    /// where the container is, to touch the dom only when the canvas moved
    placed: [i32; 4],
    /// the accessibility mirror is on, which stands for these fields to assistive technology
    hidden: bool,
    /// frames left to look for a fill the browser did not announce, such as a password manager's
    pub watch: u32,
    /// keeps a submit from navigating, the app is the one that handles it
    guard: Closure<dyn FnMut(Event)>,
    /// swallows the failure of storing a credential, one closure for all of them
    ignore: Closure<dyn FnMut(JsValue)>,
    seen: HashSet<Id>,
}

fn value_of(element: &HtmlElement) -> String {
    if let Some(input) = element.dyn_ref::<HtmlInputElement>() {
        input.value()
    } else if let Some(area) = element.dyn_ref::<HtmlTextAreaElement>() {
        area.value()
    } else {
        String::new()
    }
}

fn set_value(element: &HtmlElement, value: &str) {
    if let Some(input) = element.dyn_ref::<HtmlInputElement>() {
        input.set_value(value);
    } else if let Some(area) = element.dyn_ref::<HtmlTextAreaElement>() {
        area.set_value(value);
    }
}

/// a form's name as a dom id, which never has to be unique across pages
fn dom_id(name: &str) -> String {
    format!("blit-form-{name}")
}

impl Forms {
    pub fn new(canvas: &HtmlCanvasElement) -> Result<Self, JsValue> {
        let document = canvas.owner_document().ok_or("canvas has no document")?;
        let container = document.create_element("div")?.dyn_into::<HtmlElement>()?;
        container.set_attribute("style", CONTAINER)?;
        container.set_attribute("data-blit-forms", "")?;
        let style = document.create_element("style")?;
        style.set_text_content(Some(STYLE));
        container.append_child(&style)?;
        let parent = canvas.parent_node().ok_or("canvas has no parent")?;
        parent.insert_before(&container, canvas.next_sibling().as_ref())?;
        Ok(Self {
            document,
            container,
            forms: HashMap::new(),
            controls: HashMap::new(),
            keys: HashMap::new(),
            next_key: 0,
            sync: ValueSync::default(),
            placed: [i32::MIN; 4],
            hidden: false,
            watch: 0,
            guard: Closure::new(|event: Event| event.prevent_default()),
            ignore: Closure::new(|_: JsValue| {}),
            seen: HashSet::new(),
        })
    }

    pub fn container(&self) -> HtmlElement {
        self.container.clone()
    }

    /// the field behind a control an event came from
    fn target(&self, event: &Event) -> Option<Id> {
        let element = event.target()?.dyn_into::<Element>().ok()?;
        let element = element.closest(&format!("[{KEY}]")).ok()??;
        self.keys.get(&element.get_attribute(KEY)?.parse().ok()?).copied()
    }

    pub fn element(&self, id: Id) -> Option<HtmlElement> {
        self.controls.get(&id).map(|control| control.element.clone())
    }

    /// keeps the container over the canvas' content box
    pub fn place(&mut self, canvas: &HtmlCanvasElement) {
        let placed = [
            canvas.offset_left() + canvas.client_left(),
            canvas.offset_top() + canvas.client_top(),
            canvas.client_width(),
            canvas.client_height(),
        ];
        if placed == self.placed {
            return;
        }
        self.placed = placed;
        let style = self.container.style();
        for (name, value) in ["left", "top", "width", "height"].into_iter().zip(placed) {
            let _ = style.set_property(name, &format!("{value}px"));
        }
    }

    /// lets an accessibility mirror stand for the controls, which assistive technology then skips
    pub fn set_hidden(&mut self, hidden: bool) {
        if self.hidden == hidden {
            return;
        }
        self.hidden = hidden;
        for control in self.controls.values() {
            Self::mark_hidden(&control.element, hidden);
        }
    }

    fn mark_hidden(element: &HtmlElement, hidden: bool) {
        let _ = if hidden {
            element.set_attribute("aria-hidden", "true")
        } else {
            element.remove_attribute("aria-hidden")
        };
    }

    fn form(&mut self, name: &str) -> Option<HtmlFormElement> {
        if let Some(form) = self.forms.get(name) {
            return Some(form.clone());
        }
        let form = self
            .document
            .create_element("form")
            .ok()?
            .dyn_into::<HtmlFormElement>()
            .ok()?;
        let _ = form.set_attribute("id", &dom_id(name));
        let _ = form.set_attribute("name", name);
        let _ = form.set_attribute("autocomplete", "on");
        let _ = form.set_attribute("novalidate", "");
        let _ = form.set_attribute("method", "post");
        let _ = form.add_event_listener_with_callback("submit", self.guard.as_ref().unchecked_ref());
        self.container.append_child(&form).ok()?;
        self.forms.insert(name.to_owned(), form.clone());
        Some(form)
    }

    fn make(&mut self, field: &FormField) -> Option<Control> {
        let tag = if field.multiline { "textarea" } else { "input" };
        let element = self.document.create_element(tag).ok()?.dyn_into::<HtmlElement>().ok()?;
        let key = self.next_key;
        self.next_key += 1;
        let _ = element.set_attribute(KEY, &key.to_string());
        let _ = element.set_attribute("tabindex", "-1");
        // the platform's own correction and suggestion belong to the text blit edits, not to a field it draws
        let _ = element.set_attribute("autocorrect", "off");
        let _ = element.set_attribute("autocapitalize", "off");
        let _ = element.set_attribute("spellcheck", "false");
        Self::mark_hidden(&element, self.hidden);
        self.keys.insert(key, field.id);
        Some(Control {
            element,
            form: String::new(),
            multiline: field.multiline,
            key,
            attributes: None,
            inert: false,
            placement: None,
        })
    }

    /// brings the controls to the latest layout, `factor` is css pixels per logical pixel and `composing` the field
    /// whose input method is in the middle of a composition
    pub fn update(&mut self, tree: &Tree<WebContext>, factor: f64, composing: Option<Id>) {
        let mut seen = std::mem::take(&mut self.seen);
        seen.clear();
        let views: Vec<_> = tree.form_fields().collect();
        for view in views {
            let field = view.field;
            seen.insert(field.id);
            let stale = self
                .controls
                .get(&field.id)
                .is_some_and(|control| control.multiline != field.multiline);
            if stale && let Some(old) = self.controls.remove(&field.id) {
                old.element.remove();
                self.keys.remove(&old.key);
                self.sync.forget(field.id);
            }
            let created = !self.controls.contains_key(&field.id);
            if created && let Some(control) = self.make(field) {
                self.controls.insert(field.id, control);
            }
            let Some(form) = self.form(&field.meta.form) else {
                continue;
            };
            let Some(control) = self.controls.get_mut(&field.id) else {
                continue;
            };
            let element = control.element.clone();
            if control.form != field.meta.form {
                control.form.clone_from(&field.meta.form);
                let _ = form.append_child(&element);
            }
            let attributes = formsync::attributes(&field.meta, field.multiline);
            for (name, value) in formsync::changed_attributes(control.attributes.as_deref(), &attributes) {
                let _ = match value {
                    Some(value) => element.set_attribute(name, &value),
                    None => element.remove_attribute(name),
                };
            }
            control.attributes = Some(attributes);
            if control.inert != view.inert {
                control.inert = view.inert;
                let _ = if view.inert {
                    element.set_attribute("inert", "")
                } else {
                    element.remove_attribute("inert")
                };
            }
            let placement = formsync::place(view.bounds, view.clip, factor);
            if control.placement != Some(placement) {
                let style = element.style();
                for (name, value) in [
                    ("left", placement.left),
                    ("top", placement.top),
                    ("width", placement.width),
                    ("height", placement.height),
                ] {
                    let _ = style.set_property(name, &format!("{value}px"));
                }
                let _ = match placement.inset {
                    Some([top, right, bottom, left]) => {
                        style.set_property("clip-path", &format!("inset({top}px {right}px {bottom}px {left}px)"))
                    }
                    None => style.remove_property("clip-path").map(|_| ()),
                };
                control.placement = Some(placement);
            }
            if created {
                set_value(&element, &field.value);
                self.sync.created(field.id, &value_of(&element));
                // the control holds what the browser read back, which is not always the text blit has
                self.sync.blit_changed(field.id, &field.value, false, &field.value);
                self.sync.wrote(field.id, &value_of(&element));
            } else if self
                .sync
                .blit_changed(field.id, &field.value, composing == Some(field.id), &value_of(&element))
            {
                if value_of(&element) != field.value {
                    set_value(&element, &field.value);
                }
                self.sync.wrote(field.id, &value_of(&element));
            }
        }
        let gone: Vec<Id> = self.controls.keys().filter(|id| !seen.contains(id)).copied().collect();
        for id in gone {
            if let Some(control) = self.controls.remove(&id) {
                control.element.remove();
                self.keys.remove(&control.key);
            }
            self.sync.forget(id);
        }
        // a form that lost its last field goes, which is how a password manager learns that a sign in is over
        let used: HashSet<&str> = self.controls.values().map(|control| control.form.as_str()).collect();
        self.forms.retain(|name, form| {
            let keep = used.contains(name.as_str());
            if !keep {
                form.remove();
            }
            keep
        });
        self.seen = seen;
    }

    /// what the controls hold that blit does not
    ///
    /// browsers fill controls without an event we can rely on, so frames keep looking while `watch` runs. `owned` is the
    /// field the input method holds, whose text blit has not caught up with, a fill announced for it still counts, and so does one that arrives once the field's edit is applied
    pub fn changes(&mut self, owned: Option<Id>) -> Vec<(Id, String)> {
        let mut changes = Vec::new();
        for (&id, control) in &self.controls {
            if let Some(text) = self.sync.dom_event(id, &value_of(&control.element), owned == Some(id)) {
                changes.push((id, text));
            }
        }
        changes
    }

    /// counts a frame of the watch, which ends when none is left
    pub fn tick(&mut self) -> bool {
        if self.watch == 0 {
            return false;
        }
        self.watch -= 1;
        if self.watch == 0 {
            self.sync.settled();
        }
        true
    }

    /// submits the form the way a click on its submit button would, which is what password managers look for
    ///
    /// the page never navigates, a guard cancels the default. nothing is stored yet, the app may still reject the
    /// sign in, see [`Forms::confirm`]
    pub fn submit(&self, name: &str) {
        let Some(form) = self.forms.get(name) else { return };
        let _ = form.request_submit();
    }

    /// the app accepted the submit of the form. a browser with the credential management api is handed the sign in
    /// explicitly, since a form that stays on screen after a submit does not look like a finished sign in to its
    /// heuristics
    pub fn confirm(&self, name: &str) {
        let Some(form) = self.forms.get(name) else { return };
        store_credential(form, &self.ignore);
    }
}

/// `navigator.credentials.store(new PasswordCredential(form))` where the browser has it (Chromium), a promise whose
/// failure is ignored: the form may have no usable username and password pair, or the user may have declined saving
fn store_credential(form: &HtmlFormElement, ignore: &Closure<dyn FnMut(JsValue)>) {
    let global = js_sys::global();
    let Ok(constructor) = js_sys::Reflect::get(&global, &"PasswordCredential".into()) else {
        return;
    };
    let Some(constructor) = constructor.dyn_ref::<js_sys::Function>() else {
        return;
    };
    let has_password = form.query_selector("input[type=password]").ok().flatten().is_some();
    if !has_password {
        return;
    }
    let args = js_sys::Array::of1(form);
    let Ok(credential) = js_sys::Reflect::construct(constructor, &args) else {
        return;
    };
    let Ok(navigator) = js_sys::Reflect::get(&global, &"navigator".into()) else {
        return;
    };
    let Ok(credentials) = js_sys::Reflect::get(&navigator, &"credentials".into()) else {
        return;
    };
    let Ok(store) = js_sys::Reflect::get(&credentials, &"store".into()) else {
        return;
    };
    let Some(store) = store.dyn_ref::<js_sys::Function>() else {
        return;
    };
    if let Ok(promise) = store.call1(&credentials, &credential)
        && let Ok(promise) = promise.dyn_into::<js_sys::Promise>()
    {
        let _ = promise.catch(ignore);
    }
}

/// listens on the container for what the browser does to the controls
pub fn attach(host: &Shared) {
    let container = host.borrow().forms.container();
    // a fill announces itself as the start of the animation the stylesheet puts on autofilled controls
    listen::<Event>(&container, "animationstart", host, |host, event| {
        let announced = js_sys::Reflect::get(&event, &"animationName".into())
            .ok()
            .and_then(|name| name.as_string())
            .is_some_and(|name| name == AUTOFILL);
        if announced {
            if let Some(id) = host.forms.target(&event) {
                host.forms.sync.announced(id);
            }
            // Chrome withholds the value of an autofilled password until the page is touched, so look again for a while
            host.forms.watch = 180;
            host.take_form_changes();
        }
    });
    for name in ["input", "change"] {
        listen::<Event>(&container, name, host, |host, event| {
            let composing = event
                .dyn_ref::<web_sys::InputEvent>()
                .is_some_and(|input| input.is_composing());
            if composing {
                return;
            }
            let Some(id) = host.forms.target(&event) else { return };
            host.forms.watch = host.forms.watch.max(30);
            let owned = host.ime.owned_field() == Some(id);
            let Some(element) = host.forms.element(id) else { return };
            if let Some(text) = host.forms.sync.dom_event(id, &value_of(&element), owned) {
                host.push_input(Input::Action {
                    node: id,
                    action: Action::SetText(text),
                });
            }
        });
    }
    listen::<Event>(&container, "focusin", host, |host, event| {
        // a browser that fills on focus does it after this event
        if host.forms.target(&event).is_some() {
            host.forms.watch = host.forms.watch.max(30);
        }
    });
}
