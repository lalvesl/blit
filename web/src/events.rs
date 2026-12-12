//! turns dom events into blit input

use std::{cell::RefCell, rc::Rc};

use blit::{
    LogicalPoint,
    input::{Input, Key, KeyInput, Modifiers, MouseButton, TouchPhase},
};
use wasm_bindgen::{JsCast, prelude::*};
use web_sys::{AddEventListenerOptions, Event, EventTarget, MouseEvent};

use crate::{
    forms,
    host::{Host, Shared, frame, request},
    keys, mirror,
};

type Deferred = Box<dyn FnOnce(&mut Host)>;

thread_local! {
    /// handlers of events that arrived while the host was busy
    static DEFERRED: RefCell<Vec<Deferred>> = const { RefCell::new(Vec::new()) };
}

/// runs the handlers of the events that arrived during a frame, and asks for a frame to follow them
///
/// call it with `host` not borrowed
pub fn run_deferred(host: &Shared) {
    let queued = DEFERRED.with(|queue| std::mem::take(&mut *queue.borrow_mut()));
    if queued.is_empty() {
        return;
    }
    {
        let mut host = host.borrow_mut();
        for handler in queued {
            handler(&mut host);
        }
    }
    request(host);
}

/// runs `handler` for each `name` event on `target`, then asks for a frame
pub(crate) fn listen<E: JsCast + 'static>(
    target: &EventTarget,
    name: &str,
    host: &Shared,
    mut handler: impl FnMut(&mut Host, E) + 'static,
) {
    add(target, name, host, false, move |host, event| {
        handler(host, event);
        true
    });
}

/// like [`listen`] for a handler that says whether the event needs a frame, a move of the pointer that no widget can
/// tell does not
fn listen_if<E: JsCast + 'static>(
    target: &EventTarget,
    name: &str,
    host: &Shared,
    handler: impl FnMut(&mut Host, E) -> bool + 'static,
) {
    add(target, name, host, false, handler);
}

/// like [`listen`] but builds the frame inside the event, which a browser needs to open the
/// on-screen keyboard: only a handler running for the user's gesture may focus a text area
fn listen_now<E: JsCast + 'static>(
    target: &EventTarget,
    name: &str,
    host: &Shared,
    mut handler: impl FnMut(&mut Host, E) + 'static,
) {
    add(target, name, host, true, move |host, event| {
        handler(host, event);
        true
    });
}

fn add<E: JsCast + 'static>(
    target: &EventTarget,
    name: &str,
    host: &Shared,
    now: bool,
    handler: impl FnMut(&mut Host, E) -> bool + 'static,
) {
    let shared = host.clone();
    let handler = Rc::new(RefCell::new(handler));
    let closure = Closure::<dyn FnMut(Event)>::new(move |event: Event| {
        let Ok(event) = event.dyn_into::<E>() else { return };
        // an event dispatched while a frame runs, such as a blur from releasing the text area, waits for the frame to
        // end, so the state it reports is not lost
        let Ok(mut host) = shared.try_borrow_mut() else {
            let handler = handler.clone();
            DEFERRED.with(|queue| {
                queue.borrow_mut().push(Box::new(move |host: &mut Host| {
                    (handler.borrow_mut())(host, event);
                }));
            });
            return;
        };
        let wanted = (handler.borrow_mut())(&mut host, event);
        drop(host);
        if now {
            frame(&shared);
        } else if wanted {
            request(&shared);
        }
    });
    let _ = target.add_event_listener_with_callback(name, closure.as_ref().unchecked_ref());
    closure.forget();
}

fn button(button: i16) -> MouseButton {
    match button {
        0 => MouseButton::Primary,
        1 => MouseButton::Middle,
        2 => MouseButton::Secondary,
        3 => MouseButton::Back,
        4 => MouseButton::Forward,
        other => MouseButton::Other(other as u16),
    }
}

fn modifiers(host: &Host, event: &MouseEvent) -> Modifiers {
    keys::modifiers(
        event.shift_key(),
        event.ctrl_key(),
        event.alt_key(),
        event.meta_key(),
        host.apple,
    )
}

pub fn attach(host: &Shared) {
    let (canvas, window, document, fields) = {
        let host = host.borrow();
        let window = host.window.clone();
        let document = window.document().expect("a window has a document");
        (host.canvas.clone(), window, document, host.ime.elements())
    };
    resize(host);
    scale(host);
    listen::<Event>(&window, "resize", host, |_, _| {});
    // the keyboard covering the page shows only in the visual viewport, which moves and shrinks without a resize
    if let Some(viewport) = window.visual_viewport() {
        for name in ["resize", "scroll"] {
            listen::<Event>(&viewport, name, host, |_, _| {});
        }
    }
    listen::<Event>(&window, "blur", host, |host, _| host.cancel_inputs());
    listen::<Event>(&document, "visibilitychange", host, |host, _| host.cancel_inputs());
    pointer(host, &canvas);
    wheel(host, &canvas);
    keyboard(host, &window);
    mirror::attach(host);
    for field in &fields {
        text(host, field, "blur");
    }
    // the controls of form fields take text, composition and soft keyboard edits like the hidden fields do
    let controls = host.borrow().forms.container();
    text(host, &controls, "focusout");
    forms::attach(host);
    listen::<web_sys::ClipboardEvent>(&document, "paste", host, |host, event| {
        if let Some(data) = event.clipboard_data()
            && let Ok(text) = data.get_data("text")
        {
            host.incoming_paste = Some(text);
            // a paste from a menu or a soft keyboard arrives without its shortcut
            if !std::mem::take(&mut host.paste_key) {
                let modifiers = Modifiers::CONTROL;
                for pressed in [true, false] {
                    host.push_input(Input::Key(KeyInput {
                        key: Key::Character('v'),
                        modifiers,
                        pressed,
                        repeat: false,
                    }));
                }
            }
            event.prevent_default();
        }
    });
}

/// a frame follows any change of the canvas size, and the frame reads the new size
fn resize(host: &Shared) {
    let shared = host.clone();
    let observed = Closure::<dyn FnMut(js_sys::Array)>::new(move |entries: js_sys::Array| {
        let Ok(mut host) = shared.try_borrow_mut() else { return };
        let size = entries.iter().find_map(|entry| {
            let sizes = js_sys::Reflect::get(&entry, &"devicePixelContentBoxSize".into()).ok()?;
            let size = js_sys::Array::from(&sizes).get(0);
            let width = js_sys::Reflect::get(&size, &"inlineSize".into()).ok()?.as_f64()?;
            let height = js_sys::Reflect::get(&size, &"blockSize".into()).ok()?.as_f64()?;
            Some((width as u32, height as u32))
        });
        if size.is_some() {
            host.device_size = size;
        }
        drop(host);
        request(&shared);
    });
    let Ok(observer) = web_sys::ResizeObserver::new(observed.as_ref().unchecked_ref()) else {
        return;
    };
    observed.forget();
    let canvas = host.borrow().canvas.clone();
    // device pixels are exact where the browser reports them, elsewhere the css size is scaled
    let exact = js_sys::Reflect::get(&js_sys::global(), &"ResizeObserverEntry".into())
        .ok()
        .and_then(|entry| js_sys::Reflect::get(&entry, &"prototype".into()).ok())
        .and_then(|prototype| js_sys::Reflect::has(&prototype, &"devicePixelContentBoxSize".into()).ok())
        .unwrap_or(false);
    if exact {
        let options = web_sys::ResizeObserverOptions::new();
        options.set_box(web_sys::ResizeObserverBoxOptions::DevicePixelContentBox);
        observer.observe_with_options(&canvas, &options);
    } else {
        observer.observe(&canvas);
    }
}

/// a change of the device pixel ratio without a resize, from browser zoom or another monitor,
/// shows only as the resolution media query ceasing to match
fn scale(host: &Shared) {
    let window = host.borrow().window.clone();
    let query = format!("(resolution: {}dppx)", window.device_pixel_ratio());
    let Ok(Some(list)) = window.match_media(&query) else {
        return;
    };
    let shared = host.clone();
    let changed = Closure::once_into_js(move || {
        scale(&shared);
        // the observer reports device pixels only when the canvas size changes, so the old size is stale
        shared.borrow_mut().device_size = None;
        request(&shared);
    });
    let options = AddEventListenerOptions::new();
    options.set_once(true);
    let _ = list.add_event_listener_with_callback_and_add_event_listener_options(
        "change",
        changed.unchecked_ref(),
        &options,
    );
}

fn pointer(host: &Shared, canvas: &web_sys::HtmlCanvasElement) {
    listen_if::<web_sys::PointerEvent>(canvas, "pointermove", host, |host, event| {
        let position = host.logical(event.offset_x(), event.offset_y());
        let modifiers = modifiers(host, &event);
        host.modifiers = modifiers;
        if event.pointer_type() == "touch" {
            host.push_input(Input::Touch {
                id: event.pointer_id() as u64,
                position,
                phase: TouchPhase::Move,
            });
            true
        } else {
            let ended = host.wheel.moved(event.time_stamp(), (position.x, position.y));
            host.end_wheel(ended, modifiers);
            host.pointer_moved(position, modifiers)
        }
    });
    listen_now::<web_sys::PointerEvent>(canvas, "pointerdown", host, |host, event| {
        let position = host.logical(event.offset_x(), event.offset_y());
        let modifiers = modifiers(host, &event);
        host.modifiers = modifiers;
        // keeps the drag going when the pointer leaves the canvas
        let _ = host.canvas.set_pointer_capture(event.pointer_id());
        let _ = host.canvas.focus();
        if event.pointer_type() == "touch" {
            host.push_input(Input::Touch {
                id: event.pointer_id() as u64,
                position,
                phase: TouchPhase::Down,
            });
        } else {
            host.push_input(Input::MouseDown {
                position,
                button: button(event.button()),
                modifiers,
            });
        }
    });
    listen_now::<web_sys::PointerEvent>(canvas, "pointerup", host, |host, event| {
        let position = host.logical(event.offset_x(), event.offset_y());
        let modifiers = modifiers(host, &event);
        host.modifiers = modifiers;
        let _ = host.canvas.release_pointer_capture(event.pointer_id());
        if event.pointer_type() == "touch" {
            host.push_input(Input::Touch {
                id: event.pointer_id() as u64,
                position,
                phase: TouchPhase::Up,
            });
        } else {
            host.push_input(Input::MouseUp {
                position,
                button: button(event.button()),
                modifiers,
                leave: false,
            });
        }
    });
    listen::<web_sys::PointerEvent>(canvas, "pointercancel", host, |host, event| {
        if event.pointer_type() == "touch" {
            let position = host.logical(event.offset_x(), event.offset_y());
            host.push_input(Input::Touch {
                id: event.pointer_id() as u64,
                position,
                phase: TouchPhase::Cancel,
            });
        } else {
            host.cancel_inputs();
        }
    });
    listen::<web_sys::PointerEvent>(canvas, "pointerleave", host, |host, event| {
        if event.pointer_type() != "touch" {
            let ended = host.wheel.end();
            host.end_wheel(ended, host.modifiers);
            host.inputs.push(Input::MouseLeave);
        }
    });
    listen::<Event>(canvas, "contextmenu", host, |_, event| event.prevent_default());
}

fn wheel(host: &Shared, canvas: &web_sys::HtmlCanvasElement) {
    listen::<web_sys::WheelEvent>(canvas, "wheel", host, |host, event| {
        let position = host.logical(event.offset_x(), event.offset_y());
        // a pinch or ctrl and wheel zooms the page, which shows up as a new device pixel ratio, unless a widget
        // over the pointer zooms itself
        let ctrl = event.ctrl_key();
        let time = event.time_stamp();
        // a ctrl sequence blit took stays blit's until it ends, wherever the pointer drifts
        let over_zoom = host.zoom_at(position) || host.wheel.holds_zoom(time, (position.x, position.y), ctrl);
        if crate::wheel::leaves_to_browser(ctrl, over_zoom) {
            return;
        }
        event.prevent_default();
        let css = (host.pixels_per_css / f64::from(host.scale)) as f32;
        // dom deltas already point the way the content moves, like the desktop loop's negated winit deltas
        let page = host.canvas.client_height() as f32 * css;
        let ((x, y), continuous) = crate::wheel::delta(
            event.delta_mode(),
            (event.delta_x() as f32, event.delta_y() as f32),
            css,
            page,
        );
        let delta = LogicalPoint::new(x, y);
        let modifiers = modifiers(host, &event);
        host.modifiers = modifiers;
        // the dom sends no gesture phases, so a pause or a moved pointer is where a sequence starts
        let step = host.wheel.wheel(time, (position.x, position.y), continuous, ctrl);
        host.end_wheel(step.end, modifiers);
        host.push_input(Input::Scroll {
            position,
            delta,
            modifiers,
            continuous,
            phase: step.phase,
        });
    });
}

fn keyboard(host: &Shared, window: &web_sys::Window) {
    for (name, pressed) in [("keydown", true), ("keyup", false)] {
        listen::<web_sys::KeyboardEvent>(window, name, host, move |host, event| {
            // the input method owns these, its result arrives as a composition
            if event.is_composing() {
                return;
            }
            // the mirror's elements handle their own keys and tab order, text edits included
            if host.mirror.owns(event.target()) {
                return;
            }
            // AltGr is control and alt on some platforms but only types a character
            let altgr = event.get_modifier_state("AltGraph");
            let modifiers = keys::modifiers(
                event.shift_key(),
                event.ctrl_key() && !altgr,
                event.alt_key() && !altgr,
                event.meta_key(),
                host.apple,
            );
            host.modifiers = modifiers;
            let name = event.key();
            let key = keys::key(&name);
            host.key_handled = pressed && key.is_some();
            let Some(key) = key else { return };
            let shortcut = modifiers.control() || modifiers.super_key();
            // with a text area focused, text arrives as an input event the key must not cancel
            let typing = host.ime.active && matches!(key, Key::Character(_)) && !shortcut;
            if pressed && shortcut && key == Key::Character('v') {
                host.paste_key = true;
            }
            if !shortcut && !typing && !matches!(key, Key::Function(_)) {
                // keeps space, the arrows and the like from scrolling the page
                event.prevent_default();
            }
            host.push_input(Input::Key(KeyInput {
                key,
                modifiers,
                pressed,
                repeat: event.repeat(),
            }));
            // option types characters on apple platforms, elsewhere alt chords are not text
            let text_chord = host.apple || !modifiers.alt();
            if pressed && !shortcut && text_chord && !host.ime.active && matches!(key, Key::Character(_)) {
                host.push_text(&name);
            }
        });
    }
}

/// text, composition and soft keyboard edits arrive at the hidden text area, or at a form field's control, `release` is
/// the event that says it lost the focus
fn text(host: &Shared, textarea: &web_sys::HtmlElement, release: &str) {
    listen::<web_sys::InputEvent>(textarea, "beforeinput", host, |host, event| {
        // an edit of blit's own, the control may hold its text until the next build
        if let Some(id) = host.ime.owned_field() {
            host.forms.sync.edited(id);
        }
        if event.is_composing() {
            return;
        }
        // all edits go through blit's own text state
        event.prevent_default();
        let edit = |host: &mut Host, key: Key, modifiers: Modifiers| {
            // a physical key was already sent, a soft keyboard reports the edit only here
            if !host.key_handled {
                for pressed in [true, false] {
                    host.push_input(Input::Key(KeyInput {
                        key,
                        modifiers,
                        pressed,
                        repeat: false,
                    }));
                }
            }
        };
        match event.input_type().as_str() {
            "insertText" | "insertReplacementText" => {
                if let Some(data) = event.data() {
                    host.push_text(&data);
                }
            }
            "insertLineBreak" | "insertParagraph" => edit(host, Key::Enter, Modifiers::NONE),
            "deleteContentBackward" => edit(host, Key::Backspace, Modifiers::NONE),
            "deleteContentForward" => edit(host, Key::Delete, Modifiers::NONE),
            "deleteWordBackward" => edit(host, Key::Backspace, Modifiers::CONTROL),
            "deleteWordForward" => edit(host, Key::Delete, Modifiers::CONTROL),
            // insertFromComposition and insertCompositionText are ignored on purpose: the text
            // is committed once by compositionend, taking it here as well would double it
            _ => {}
        }
        host.key_handled = false;
    });
    listen::<web_sys::CompositionEvent>(textarea, "compositionstart", host, |host, _| {
        host.ime.composing = true;
        if let Some(id) = host.ime.owned_field() {
            host.forms.sync.composed(id);
        }
    });
    listen::<web_sys::CompositionEvent>(textarea, "compositionupdate", host, |host, event| {
        host.push_input(Input::Composition {
            text: event.data().unwrap_or_default(),
            cursor: None,
        });
    });
    listen::<web_sys::CompositionEvent>(textarea, "compositionend", host, |host, event| {
        host.ime.composing = false;
        if let Some(id) = host.ime.owned_field() {
            host.forms.sync.composed(id);
        }
        host.push_input(Input::Composition {
            text: String::new(),
            cursor: None,
        });
        if let Some(data) = event.data() {
            host.push_text(&data);
        }
    });
    listen::<Event>(textarea, release, host, |host, event| {
        // the release of a control the input method already let go of, such as the one it blurred itself, says nothing
        if event.target().is_some_and(|target| host.ime.holds(&target)) {
            host.ime.active = false;
        }
    });
}
