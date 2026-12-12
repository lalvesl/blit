//! waking the app from outside: a browser callback sends a value, another only asks for a frame
//!
//! a `fetch` that finishes or a web socket message does the same from its own closure or future, see the "waking the
//! app from outside" section of the `blit-web` documentation. build with `web/build.sh proxy`

#![cfg(target_arch = "wasm32")]

use std::{cell::RefCell, rc::Rc};

use blit::Ui;
use blit_gui::{
    color::Color,
    text::{Text, TextStyle},
};
use blit_gui_widget::layout::flex;
use blit_web::{WebConfig, WebContext};
use wasm_bindgen::{JsCast, prelude::*};

#[derive(Default)]
struct State {
    /// what the last message said
    message: String,
    /// how many times the page asked for a frame without a value
    nudges: u32,
}

#[wasm_bindgen(start)]
pub fn start() -> Result<(), JsValue> {
    let window = web_sys::window().ok_or("no window")?;
    let canvas = window
        .document()
        .and_then(|document| document.get_element_by_id("canvas"))
        .ok_or("no canvas")?
        .dyn_into()?;
    let state = Rc::new(RefCell::new(State::default()));
    let proxy = blit_web::run_with_input(
        canvas,
        WebConfig::default(),
        // the values the proxy carried, at the start of the frame that follows them
        {
            let state = state.clone();
            move |message: String| state.borrow_mut().message = message
        },
        {
            let state = state.clone();
            move |ui: Ui<'_, WebContext>| {
                let state = state.borrow();
                let mut root = ui.layout(flex::column().gap(8.0)).pad(20.0);
                root.child().insert(
                    Text::new(format_args!("message: {}", state.message))
                        .style(TextStyle::new().size(18.0).color(Color::WHITE)),
                );
                root.child().insert(
                    Text::new(format_args!("nudges: {}", state.nudges))
                        .style(TextStyle::new().size(18.0).color(Color::WHITE)),
                );
            }
        },
    )?;
    // one message after two seconds, the stand-in for a fetch that finished
    let send = proxy.clone();
    let message = Closure::once_into_js(move || {
        let _ = send.send("hello from a timeout".to_owned());
    });
    window.set_timeout_with_callback_and_timeout_and_arguments_0(message.unchecked_ref(), 2000)?;
    // a frame every second with no value, the state changed where the app can see it
    let nudge = Closure::<dyn FnMut()>::new(move || {
        state.borrow_mut().nudges += 1;
        proxy.request_frame();
    });
    window.set_interval_with_callback_and_timeout_and_arguments_0(nudge.as_ref().unchecked_ref(), 1000)?;
    nudge.forget();
    Ok(())
}
