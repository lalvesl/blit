//! the dom mirror of the semantic tree, see [`crate::access`] for what it holds and when
//!
//! the elements sit in a container that follows the canvas, one per semantic node, transparent and
//! click-through for pointer users. assistive technology reads and drives them, and what it does
//! comes back as [`Input::Action`]

use std::collections::HashMap;

use blit::{
    Id, SemanticTree,
    input::{Input, Key, KeyInput, Modifiers},
};
use wasm_bindgen::{JsCast, prelude::*};
use web_sys::{Document, Element, Event, FocusOptions, HtmlCanvasElement, HtmlElement, Node};

use crate::{
    access::{self, Op, Tag},
    events::listen,
    host::Shared,
};

/// attribute that names an element's key in the plan
const KEY: &str = "data-blit";

const BASE: &str = "position:absolute;margin:0;padding:0;border:0;opacity:0;box-sizing:border-box;\
    pointer-events:none;background:transparent;font:inherit;";

const CONTAINER: &str = "position:absolute;overflow:hidden;pointer-events:none;";

const SWITCH: &str = "position:absolute;width:1px;height:1px;overflow:hidden;clip:rect(0 0 0 0);white-space:nowrap;";

pub struct Mirror {
    plan: access::Mirror,
    container: HtmlElement,
    document: Document,
    elements: HashMap<Id, HtmlElement>,
    ops: Vec<Op>,
    active: bool,
    /// where the container is, to touch the dom only when the canvas moved
    placed: [i32; 4],
    /// the canvas' own tab stop, restored when the mirror goes
    canvas_tabindex: Option<String>,
    switch: Option<HtmlElement>,
    /// an input method is composing, so the element's value is not ours to write
    composing: bool,
}

impl Mirror {
    pub fn new(canvas: &HtmlCanvasElement) -> Result<Self, JsValue> {
        let document = canvas.owner_document().ok_or("canvas has no document")?;
        let container = document.create_element("div")?.dyn_into::<HtmlElement>()?;
        container.set_attribute("style", CONTAINER)?;
        container.set_attribute("data-blit-mirror", "")?;
        let parent = canvas.parent_node().ok_or("canvas has no parent")?;
        parent.insert_before(&container, canvas.next_sibling().as_ref())?;
        Ok(Self {
            plan: access::Mirror::default(),
            container,
            document,
            elements: HashMap::new(),
            ops: Vec::new(),
            active: false,
            placed: [i32::MIN; 4],
            canvas_tabindex: None,
            switch: None,
            composing: false,
        })
    }

    /// whether blit's focus is on a node with a real input, which takes the keyboard and input method
    pub fn input_has_focus(&self) -> bool {
        self.plan.focus_is_input()
    }

    pub fn active(&self) -> bool {
        self.active
    }

    /// shows or empties the mirror, collection of the tree is the caller's to switch
    pub fn set_active(&mut self, active: bool, canvas: &HtmlCanvasElement) {
        if active == self.active {
            return;
        }
        self.active = active;
        if active {
            if let Some(button) = &self.switch {
                let _ = button.set_attribute("hidden", "");
            }
            self.canvas_tabindex = canvas.get_attribute("tabindex");
            // the mirror's elements are the tab stops now, the canvas is still focusable by click
            let _ = canvas.set_attribute("tabindex", "-1");
        } else {
            self.plan.clear();
            self.elements.clear();
            self.container.set_text_content(None);
            self.composing = false;
            if let Some(button) = &self.switch {
                let _ = button.remove_attribute("hidden");
            }
            match self.canvas_tabindex.take() {
                Some(index) => {
                    let _ = canvas.set_attribute("tabindex", &index);
                }
                None => {
                    let _ = canvas.remove_attribute("tabindex");
                }
            }
        }
    }

    /// puts a visually hidden button before the canvas that turns the mirror on when pressed
    ///
    /// browsers say nothing about an attached screen reader, so the button is how one asks for it
    pub fn offer(&mut self, canvas: &HtmlCanvasElement, host: &Shared) -> Result<(), JsValue> {
        if self.switch.is_some() {
            return Ok(());
        }
        let button = self.document.create_element("button")?.dyn_into::<HtmlElement>()?;
        button.set_attribute("style", SWITCH)?;
        button.set_attribute("aria-label", "Enable accessibility")?;
        button.set_text_content(Some("Enable accessibility"));
        let parent = canvas.parent_node().ok_or("canvas has no parent")?;
        parent.insert_before(&button, Some(canvas))?;
        listen::<Event>(&button, "click", host, |host, _| host.set_accessibility(true));
        if self.active {
            button.set_attribute("hidden", "")?;
        }
        self.switch = Some(button);
        Ok(())
    }

    /// keeps the container over the canvas' content box
    pub fn place(&mut self, canvas: &HtmlCanvasElement) {
        if !self.active {
            return;
        }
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

    /// whether the event came from one of the mirror's elements
    pub fn owns(&self, target: Option<web_sys::EventTarget>) -> bool {
        target
            .and_then(|target| target.dyn_into::<Node>().ok())
            .is_some_and(|node| self.container.contains(Some(&node)))
    }

    /// brings the dom to this frame, `factor` is css pixels per logical pixel
    pub fn update(&mut self, tree: &SemanticTree<'_, f32>, factor: f64) {
        self.plan.update(tree, factor, &mut self.ops);
        self.apply();
    }

    fn apply(&mut self) {
        let ops = std::mem::take(&mut self.ops);
        for op in &ops {
            self.run(op);
        }
        self.ops = ops;
        self.ops.clear();
    }

    fn run(&mut self, op: &Op) {
        match *op {
            Op::Create { id, key, tag } => {
                if let Some(element) = self.make(tag, key) {
                    self.elements.insert(id, element);
                }
            }
            Op::Retag { id, tag } => {
                let Some(old) = self.elements.get(&id) else { return };
                let Some(key) = old.get_attribute(KEY).and_then(|key| key.parse().ok()) else {
                    return;
                };
                let Some(new) = self.make(tag, key) else { return };
                // an input is a void element, the children of the one that goes go with it
                if tag == Tag::Div {
                    while let Some(child) = old.first_child() {
                        let _ = new.append_child(&child);
                    }
                }
                self.composing = false;
                let _ = old.replace_with_with_node_1(&new);
                self.elements.insert(id, new);
            }
            Op::Attr { id, name, ref value } => {
                if let Some(element) = self.elements.get(&id) {
                    let _ = match value {
                        Some(value) => element.set_attribute(name, value),
                        None => element.remove_attribute(name),
                    };
                }
            }
            Op::Rect { id, rect } => {
                if let Some(element) = self.elements.get(&id) {
                    let style = element.style();
                    for (name, value) in ["left", "top", "width", "height"].into_iter().zip(rect) {
                        let _ = style.set_property(name, &format!("{value}px"));
                    }
                }
            }
            Op::Text { id, ref text } => {
                if let Some(element) = self.elements.get(&id) {
                    match element
                        .first_child()
                        .filter(|child| child.node_type() == Node::TEXT_NODE)
                    {
                        Some(child) => child.set_node_value(Some(text)),
                        None => {
                            let _ = element
                                .insert_before(&self.document.create_text_node(text), element.first_child().as_ref());
                        }
                    }
                }
            }
            Op::Value { id, ref value } => {
                if let Some(element) = self.elements.get(&id) {
                    let current = js_sys::Reflect::get(element, &"value".into())
                        .ok()
                        .and_then(|v| v.as_string());
                    let composing = self.composing
                        && self.document.active_element().as_ref() == Some(element.unchecked_ref::<Element>());
                    // setting the same value would move the caret of someone typing, and an input
                    // method in the middle of a composition loses it
                    if !composing && current.as_deref() != Some(value) {
                        let _ = js_sys::Reflect::set(element, &"value".into(), &value.into());
                    }
                }
            }
            Op::Place { id, parent, before } => {
                let Some(element) = self.elements.get(&id) else { return };
                let parent = match parent {
                    Some(parent) => self.elements.get(&parent).map(|parent| parent.unchecked_ref::<Node>()),
                    None => Some(self.container.unchecked_ref::<Node>()),
                };
                let before = before.and_then(|before| self.elements.get(&before));
                if let Some(parent) = parent
                    && parent
                        .insert_before(element, before.map(|before| before.unchecked_ref::<Node>()))
                        .is_err()
                {
                    let _ = parent.append_child(element);
                }
            }
            Op::Remove { id } => {
                if let Some(element) = self.elements.remove(&id) {
                    self.composing = false;
                    element.remove();
                }
            }
            Op::Focus { id } => {
                if let Some(element) = self.elements.get(&id)
                    && self.document.active_element().as_ref() != Some(element.unchecked_ref::<Element>())
                {
                    let options = FocusOptions::new();
                    options.set_prevent_scroll(true);
                    let _ = element.focus_with_options(&options);
                }
            }
            Op::Blur { id } => {
                if let Some(element) = self.elements.get(&id)
                    && self.document.active_element().as_ref() == Some(element.unchecked_ref::<Element>())
                {
                    let _ = element.blur();
                }
            }
        }
    }

    fn make(&self, tag: Tag, key: u32) -> Option<HtmlElement> {
        let name = match tag {
            Tag::Div => "div",
            Tag::Input { .. } => "input",
            Tag::Textarea => "textarea",
        };
        let element = self
            .document
            .create_element(name)
            .ok()?
            .dyn_into::<HtmlElement>()
            .ok()?;
        let _ = element.set_attribute("style", BASE);
        let _ = element.set_attribute(KEY, &key.to_string());
        if let Tag::Input { password } = tag {
            let _ = element.set_attribute("type", if password { "password" } else { "text" });
        }
        Some(element)
    }

    /// the node of the element an event came from
    fn target(&self, event: &Event) -> Option<Id> {
        let element = event.target()?.dyn_into::<Element>().ok()?;
        let element = element.closest(&format!("[{KEY}]")).ok()??;
        self.plan.node(element.get_attribute(KEY)?.parse().ok()?)
    }
}

/// listens on the container for what assistive technology and keyboard users do to the elements
pub fn attach(host: &Shared) {
    let container = host.borrow().mirror.container.clone();
    listen::<Event>(&container, "click", host, |host, event| {
        if let Some(id) = host.mirror.target(&event)
            && let Some(action) = host.mirror.plan.click(id)
        {
            host.push_input(Input::Action { node: id, action });
        }
    });
    listen::<Event>(&container, "focusin", host, |host, event| {
        if let Some(id) = host.mirror.target(&event)
            && let Some(action) = host.mirror.plan.focused(id)
        {
            host.push_input(Input::Action { node: id, action });
        }
    });
    listen::<Event>(&container, "focusout", host, |host, event| {
        host.mirror.composing = false;
        if let Some(id) = host.mirror.target(&event) {
            host.mirror.plan.blurred(id);
        }
    });
    listen::<Event>(&container, "input", host, |host, event| {
        // the text arrives once the composition ends
        if event
            .dyn_ref::<web_sys::InputEvent>()
            .is_some_and(|input| input.is_composing())
        {
            return;
        }
        let Some(id) = host.mirror.target(&event) else { return };
        let Some(value) = event
            .target()
            .and_then(|target| js_sys::Reflect::get(&target, &"value".into()).ok())
            .and_then(|value| value.as_string())
        else {
            return;
        };
        if let Some(action) = host.mirror.plan.input(id, value) {
            host.push_input(Input::Action { node: id, action });
        }
    });
    listen::<Event>(&container, "compositionstart", host, |host, _| {
        host.mirror.composing = true
    });
    listen::<Event>(&container, "compositionend", host, |host, event| {
        host.mirror.composing = false;
        if let Some(id) = host.mirror.target(&event)
            && let Some(value) = event
                .target()
                .and_then(|target| js_sys::Reflect::get(&target, &"value".into()).ok())
                .and_then(|value| value.as_string())
            && let Some(action) = host.mirror.plan.input(id, value)
        {
            host.push_input(Input::Action { node: id, action });
        }
    });
    listen::<web_sys::KeyboardEvent>(&container, "keydown", host, |host, event| {
        if event.ctrl_key() || event.alt_key() || event.meta_key() {
            return;
        }
        if let Some(id) = host.mirror.target(&event)
            && let Some(action) = host.mirror.plan.key(id, &event.key())
        {
            event.prevent_default();
            host.push_input(Input::Action { node: id, action });
        } else {
            // dialogs and menus close on escape and a line of text is committed with enter, which
            // the window listener skips for the mirror. other keys stay with the browser
            let key = match event.key().as_str() {
                "Escape" => Key::Escape,
                "Enter"
                    if !event.is_composing()
                        && host
                            .mirror
                            .target(&event)
                            .is_some_and(|id| host.mirror.plan.single_line(id)) =>
                {
                    Key::Enter
                }
                _ => return,
            };
            for pressed in [true, false] {
                host.push_input(Input::Key(KeyInput {
                    key,
                    modifiers: Modifiers::NONE,
                    pressed,
                    repeat: false,
                }));
            }
        }
    });
}
