use wasm_bindgen::{JsCast, JsValue};

/// writes through `navigator.clipboard`, which the browser allows during a short window after a gesture
pub fn write(text: &str) {
    // navigator.clipboard is behind web-sys' unstable cfg, so it is reached by name
    let _ = (|| -> Result<(), JsValue> {
        let navigator = JsValue::from(web_sys::window().ok_or(JsValue::NULL)?.navigator());
        let clipboard = js_sys::Reflect::get(&navigator, &"clipboard".into())?;
        let write = js_sys::Reflect::get(&clipboard, &"writeText".into())?.dyn_into::<js_sys::Function>()?;
        write.call1(&clipboard, &text.into())?;
        Ok(())
    })();
}
