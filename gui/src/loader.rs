//! asynchronous image loading
//!
//! an image needs its size to exist, and a decode only knows it once it has run, so
//! `load` hands out an [`ImageTicket`] instead of a handle. The loader creates the real
//! handle through an [`ImageSink`] when the pixels arrive and resolves the ticket with it.

use alloc::{rc::Rc, string::String};
use core::cell::RefCell;

use blit::Size;

use crate::image::{ImageData, ImageHandle};

/// where the encoded image comes from
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImageSource {
    /// encoded PNG, JPEG or SVG bytes
    Bytes(Rc<[u8]>),
    /// a location the loader can resolve; native loaders read files, the web loader fetches urls
    Url(String),
}

/// size a loader should aim for
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct SizeHint {
    /// box in physical pixels that vector images are rasterised to fit; bitmaps ignore it
    pub physical: Option<Size<u32>>,
}

/// why an image could not be loaded
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadError {
    /// the loader has no decoder for this format
    Unsupported,
    /// the bytes are not a valid image
    Invalid,
    /// the source could not be read
    Unavailable,
    /// the decoded image would exceed the loader's size limit
    TooLarge,
}

/// progress of a load
#[derive(Clone, Debug, PartialEq)]
pub enum LoadState {
    Pending,
    Ready(ImageHandle),
    Failed(LoadError),
}

/// shared result of a load, valid immediately
///
/// clones observe the same state. The loader resolves it from [`ImageLoader::poll`].
#[derive(Clone, Debug)]
pub struct ImageTicket(Rc<RefCell<LoadState>>);

impl ImageTicket {
    /// creates an unresolved ticket, for loader implementations
    pub fn pending() -> Self {
        Self(Rc::new(RefCell::new(LoadState::Pending)))
    }

    /// creates a ticket that is already resolved
    pub fn resolved(state: LoadState) -> Self {
        Self(Rc::new(RefCell::new(state)))
    }

    /// sets the final state, for loader implementations
    pub fn resolve(&self, state: LoadState) {
        *self.0.borrow_mut() = state;
    }

    pub fn state(&self) -> LoadState {
        self.0.borrow().clone()
    }

    /// the image once it has loaded
    pub fn handle(&self) -> Option<ImageHandle> {
        match &*self.0.borrow() {
            LoadState::Ready(handle) => Some(handle.clone()),
            _ => None,
        }
    }

    /// returns true when other tickets or handles still observe this load
    pub fn is_shared(&self) -> bool {
        Rc::strong_count(&self.0) > 1
    }

    /// returns true when two tickets observe the same load
    pub fn same(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

/// receives finished images from a loader
///
/// implemented by every renderer and by the desktop graphics backend
pub trait ImageSink {
    fn create_image(&mut self, data: ImageData) -> ImageHandle;
}

/// turns encoded bytes into images without blocking the frame
pub trait ImageLoader {
    /// starts a load; the ticket is valid immediately and stays pending until [`poll`](Self::poll) delivers it
    fn load(&mut self, source: ImageSource, hint: SizeHint) -> ImageTicket;

    /// delivers finished loads to the sink and returns how many tickets it resolved
    ///
    /// call once per frame, and request another frame when it returns more than zero
    fn poll(&mut self, sink: &mut dyn ImageSink) -> usize;
}
