use std::{cell::RefCell, rc::Rc};

use blit::Ui;
use wasm_bindgen::{JsCast, JsValue, prelude::*};
use web_sys::{CanvasRenderingContext2d, FontFace, FontFaceDescriptors, HtmlCanvasElement};

use crate::{
    Accessibility, FontSource, TextBackend, WebConfig, WebContext, events,
    forms::Forms,
    host::{Host, Shared, request},
    ime::Ime,
    mirror::Mirror,
    preferences,
    proxy::{Mailbox, Waker, WebProxy},
    text::{CanvasText, Epoch},
};

/// draws `app` into `canvas` until the page closes
///
/// the browser drives the loop, so this returns once the canvas is wired up. `app` builds the ui,
/// it runs once per frame like the closure of `blit_desktop`'s `Application::build`
pub fn run(
    canvas: HtmlCanvasElement,
    config: WebConfig,
    app: impl FnMut(Ui<'_, WebContext>) + 'static,
) -> Result<(), JsValue> {
    run_with_input(canvas, config, |()| {}, app).map(drop)
}

/// like [`run`], and returns the handle that sends values to the app and wakes it from outside the frame loop
///
/// `input` receives the values sent with [`WebProxy::send`], in order, at the start of the frame that follows them
/// and before the build. it runs inside the frame loop, so it only updates the state the app reads, which it
/// shares with `app` (an `Rc<RefCell<_>>`) as the page has one thread. see the crate documentation for an example
pub fn run_with_input<T: 'static>(
    canvas: HtmlCanvasElement,
    config: WebConfig,
    mut input: impl FnMut(T) + 'static,
    app: impl FnMut(Ui<'_, WebContext>) + 'static,
) -> Result<WebProxy<T>, JsValue> {
    let window = web_sys::window().ok_or("no window")?;
    let style = canvas.style();
    // the browser must not pan or zoom the page under a touch that blit is handling
    style.set_property("touch-action", "none")?;
    style.set_property("user-select", "none")?;
    style.set_property("-webkit-tap-highlight-color", "transparent")?;
    if !canvas.has_attribute("tabindex") {
        canvas.set_attribute("tabindex", "0")?;
    }
    let options = js_sys::Object::new();
    js_sys::Reflect::set(&options, &"alpha".into(), &false.into())?;
    let surface = canvas
        .get_context_with_context_options("2d", &options)?
        .ok_or("no 2d context")?
        .dyn_into::<CanvasRenderingContext2d>()?;
    let epoch = Epoch::default();
    let text: Box<dyn blit_gui::text::TextSystem> = match config.text {
        TextBackend::Canvas => Box::new(CanvasText::new(
            config.fonts.iter().map(|font| font.family.clone()).collect(),
            epoch.clone(),
        )),
        TextBackend::Custom(text) => text,
    };
    #[cfg(feature = "frame-stats")]
    let text: Box<dyn blit_gui::text::TextSystem> = Box::new(blit_gui::text::Profiled(text));
    #[cfg(feature = "frame-stats")]
    crate::profile::init();
    let ime = Ime::new(&canvas)?;
    let forms = Forms::new(&canvas)?;
    let mirror = Mirror::new(&canvas)?;
    let host: Shared = Rc::new(RefCell::new(Host::new(
        {
            let mut context = WebContext::new(text, config.renderer);
            context.scales = config.scales;
            context
        },
        Box::new(app),
        canvas,
        window,
        surface,
        ime,
        forms,
        mirror,
        config.background,
    )));
    host.borrow_mut().shared = Rc::downgrade(&host);
    let waker = Waker::new(&host);
    let mailbox = Rc::new(Mailbox::<T>::default());
    {
        let mut guard = host.borrow_mut();
        guard.context.waker = Some(waker.clone());
        let mailbox = mailbox.clone();
        guard.deliver = Some(Box::new(move || mailbox.deliver(&mut input)));
    }
    let weak = Rc::downgrade(&host);
    host.borrow().context.images.set_waker(move || {
        if let Some(host) = weak.upgrade() {
            if let Ok(mut guard) = host.try_borrow_mut() {
                guard.request_frame();
            }
            request(&host);
        }
    });
    for (index, font) in config.fonts.into_iter().enumerate() {
        register(font, index, &host, &epoch)?;
    }
    events::attach(&host);
    preferences::attach(&host);
    match config.accessibility {
        Accessibility::Off => {}
        Accessibility::OnDemand => {
            let mut guard = host.borrow_mut();
            let guard = &mut *guard;
            guard.mirror.offer(&guard.canvas, &host)?;
        }
        Accessibility::On => host.borrow_mut().set_accessibility(true),
    }
    request(&host);
    Ok(WebProxy::new(waker, mailbox))
}

/// loads a font and, once it is ready, measures and draws the text again
fn register(font: FontSource, index: usize, host: &Shared, epoch: &Epoch) -> Result<(), JsValue> {
    let descriptors = FontFaceDescriptors::new();
    descriptors.set_weight(&font.weight);
    descriptors.set_style(if font.italic { "italic" } else { "normal" });
    let face = match &font.url {
        Some(url) => {
            let source = format!("url(\"{}\")", url.replace(['"', '\\', '\n'], ""));
            FontFace::new_with_str_and_descriptors(&font.family, &source, &descriptors)?
        }
        None => FontFace::new_with_u8_array_and_descriptors(&font.family, &font.data, &descriptors)?,
    };
    if font.hide_until_loaded {
        epoch.hide(index);
    }
    let document = host.borrow().window.document().ok_or("no document")?;
    document.fonts().add(&face)?;
    let reveal = {
        let (shared, epoch) = (host.clone(), epoch.clone());
        move || {
            epoch.reveal(index);
            epoch.advance();
            shared.borrow_mut().request_frame();
            request(&shared);
        }
    };
    let reveal = Rc::new(reveal);
    let loaded = {
        let reveal = reveal.clone();
        Closure::once(move |_: JsValue| reveal())
    };
    // a font that fails to load is revealed all the same, drawn with whatever the browser has for it,
    // and the rejection is handled so it is not reported as unhandled
    let failed = {
        let (family, url) = (font.family.clone(), font.url.clone().unwrap_or_default());
        Closure::once(move |_: JsValue| {
            web_sys::console::warn_1(&format!("blit-web: the font `{family}` did not load from `{url}`").into());
            reveal()
        })
    };
    let _ = face.load()?.then2(&loaded, &failed);
    loaded.forget();
    failed.forget();
    Ok(())
}
