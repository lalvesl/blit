//! the browser's image decoder behind [`ImageLoader`]
//!
//! `createImageBitmap` decodes off the main thread, the bitmap is drawn to an `OffscreenCanvas` to read its pixels
//! with `getImageData`, and [`poll`](ImageLoader::poll) turns them into images on the frame loop. a finished decode
//! calls the waker, which asks for a frame
//!
//! limits: formats are whatever the browser decodes, which does not include svg without a size, the size hint is
//! ignored, nothing is cached, and `getImageData` may add noise under some anti fingerprinting settings

use std::{cell::RefCell, rc::Rc};

use blit_gui::{
    image::{ImageData, ImageFormat, ImagePixels},
    loader::{ImageLoader, ImageSink, ImageSource, ImageTicket, LoadError, LoadState, SizeHint},
};
use js_sys::{Array, Promise, Uint8Array};
use wasm_bindgen::{JsCast, JsValue, prelude::*};
use web_sys::{Blob, ImageBitmap, OffscreenCanvas, OffscreenCanvasRenderingContext2d, Response, Window};

/// the largest image decoded, in pixels, like the native loader
const MAX_PIXELS: u64 = 1 << 26;

type Waker = Rc<dyn Fn()>;
type Finish = Rc<dyn Fn(Result<ImageData, LoadError>)>;

#[derive(Default)]
struct Shared {
    done: Vec<(ImageTicket, Result<ImageData, LoadError>)>,
    waker: Option<Waker>,
}

#[derive(Default)]
pub struct WebImageLoader {
    shared: Rc<RefCell<Shared>>,
}

impl WebImageLoader {
    /// `wake` runs when a decode finishes, so the frame loop can poll
    pub(crate) fn set_waker(&self, wake: impl Fn() + 'static) {
        self.shared.borrow_mut().waker = Some(Rc::new(wake));
    }
}

/// runs `then` with the settled value of a promise, `failed` when it rejects
fn settle(promise: &Promise, then: impl FnOnce(JsValue) + 'static, failed: impl FnOnce() + 'static) {
    let ok = Closure::once(then);
    let err = Closure::once(move |_: JsValue| failed());
    let _ = promise.then2(&ok, &err);
    // the browser calls one of them, once, and the other is a small leak
    ok.forget();
    err.forget();
}

/// decodes an encoded image, `finish` receives its pixels
fn decode(window: &Window, blob: &Blob, finish: Finish) {
    match window.create_image_bitmap_with_blob(blob) {
        Ok(promise) => {
            let promise: Promise = promise.unchecked_into();
            let failed = finish.clone();
            settle(
                &promise,
                move |bitmap| {
                    finish(match bitmap.dyn_into::<ImageBitmap>() {
                        Ok(bitmap) => {
                            let result = read(&bitmap);
                            bitmap.close();
                            result
                        }
                        Err(_) => Err(LoadError::Invalid),
                    })
                },
                move || failed(Err(LoadError::Invalid)),
            );
        }
        Err(_) => finish(Err(LoadError::Invalid)),
    }
}

/// fetches a url and decodes the response
fn fetch(window: &Window, url: &str, finish: Finish) {
    let promise: Promise = window.fetch_with_str(url).unchecked_into();
    let (window, failed) = (window.clone(), finish.clone());
    settle(
        &promise,
        move |response| {
            let blob = response
                .dyn_into::<Response>()
                .ok()
                .filter(Response::ok)
                .and_then(|response| response.blob().ok());
            let Some(blob) = blob else {
                return finish(Err(LoadError::Unavailable));
            };
            let blob: Promise = blob.unchecked_into();
            let failed = finish.clone();
            let next = window.clone();
            settle(
                &blob,
                move |blob| match blob.dyn_into::<Blob>() {
                    Ok(blob) => decode(&next, &blob, finish),
                    Err(_) => finish(Err(LoadError::Unavailable)),
                },
                move || failed(Err(LoadError::Unavailable)),
            );
        },
        move || failed(Err(LoadError::Unavailable)),
    );
}

/// reads the pixels of a decoded bitmap
fn read(bitmap: &ImageBitmap) -> Result<ImageData, LoadError> {
    let (width, height) = (bitmap.width(), bitmap.height());
    if width == 0 || height == 0 {
        return Err(LoadError::Invalid);
    }
    if u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err(LoadError::TooLarge);
    }
    let canvas = OffscreenCanvas::new(width, height).map_err(|_| LoadError::Unsupported)?;
    let context = canvas
        .get_context("2d")
        .ok()
        .flatten()
        .and_then(|context| context.dyn_into::<OffscreenCanvasRenderingContext2d>().ok())
        .ok_or(LoadError::Unsupported)?;
    context
        .draw_image_with_image_bitmap(bitmap, 0.0, 0.0)
        .map_err(|_| LoadError::Invalid)?;
    // straight alpha, which is what `ImageFormat::Rgba8` is
    let pixels = context
        .get_image_data(0.0, 0.0, f64::from(width), f64::from(height))
        .map_err(|_| LoadError::Unavailable)?;
    Ok(ImageData::new(
        ImagePixels::Owned(pixels.data().0.into()),
        ImageFormat::Rgba8,
        width,
        height,
    ))
}

impl ImageLoader for WebImageLoader {
    fn load(&mut self, source: ImageSource, _hint: SizeHint) -> ImageTicket {
        let ticket = ImageTicket::pending();
        let Some(window) = web_sys::window() else {
            ticket.resolve(LoadState::Failed(LoadError::Unsupported));
            return ticket;
        };
        let (shared, done) = (self.shared.clone(), ticket.clone());
        let finish: Finish = Rc::new(move |result| {
            let waker = {
                let mut shared = shared.borrow_mut();
                shared.done.push((done.clone(), result));
                shared.waker.clone()
            };
            if let Some(waker) = waker {
                waker();
            }
        });
        match source {
            ImageSource::Bytes(bytes) => {
                let parts = Array::of1(&Uint8Array::from(&bytes[..]));
                match Blob::new_with_u8_array_sequence(&parts) {
                    Ok(blob) => decode(&window, &blob, finish),
                    Err(_) => ticket.resolve(LoadState::Failed(LoadError::Invalid)),
                }
            }
            ImageSource::Url(url) => fetch(&window, &url, finish),
        }
        ticket
    }

    fn poll(&mut self, sink: &mut dyn ImageSink) -> usize {
        let done = std::mem::take(&mut self.shared.borrow_mut().done);
        let count = done.len();
        for (ticket, result) in done {
            ticket.resolve(match result {
                Ok(data) => LoadState::Ready(sink.create_image(data)),
                Err(error) => LoadState::Failed(error),
            });
        }
        count
    }
}
