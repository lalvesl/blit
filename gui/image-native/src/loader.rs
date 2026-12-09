use std::{
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
    sync::mpsc::{Receiver, Sender, channel},
    thread,
};

use blit::Size;
use blit_gui::loader::{ImageLoader, ImageSink, ImageSource, ImageTicket, LoadError, LoadState, SizeHint};

use crate::{Decoded, decode, decode::is_svg};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum SourceKey {
    Bytes { hash: u64, len: usize },
    Url(String),
}

/// a source that can cross to a worker thread
enum Owned {
    Bytes(Vec<u8>),
    Path(String),
}

/// identifies a finished raster; the size only matters for vector sources
type Key = (SourceKey, Option<Size<u32>>);

/// decodes on worker threads and caches results by source and, for svg, raster size
///
/// url sources are file paths. Repeated loads of the same source (and the same size for svg)
/// return the same ticket, so hand the same size back every frame and change it when the
/// scale factor or the layout size changes.
pub struct Loader {
    sender: Sender<(u64, Result<Decoded, LoadError>)>,
    receiver: Receiver<(u64, Result<Decoded, LoadError>)>,
    next: u64,
    waiting: HashMap<u64, ImageTicket>,
    cache: HashMap<Key, ImageTicket>,
}

impl Default for Loader {
    fn default() -> Self {
        let (sender, receiver) = channel();
        Self {
            sender,
            receiver,
            next: 0,
            waiting: HashMap::new(),
            cache: HashMap::new(),
        }
    }
}

impl Loader {
    pub fn new() -> Self {
        Self::default()
    }

    /// number of distinct rasters kept by the cache
    pub fn cached(&self) -> usize {
        self.cache.len()
    }

    /// drops cache entries that nothing but the cache refers to anymore
    ///
    pub fn trim(&mut self) {
        self.cache
            .retain(|_, ticket| ticket.is_shared() || matches!(ticket.state(), LoadState::Pending));
    }

    fn key(source: &ImageSource, hint: SizeHint) -> Key {
        match source {
            ImageSource::Bytes(bytes) => {
                let mut hasher = DefaultHasher::new();
                bytes.hash(&mut hasher);
                let size = if is_svg(bytes) { hint.physical } else { None };
                (
                    SourceKey::Bytes {
                        hash: hasher.finish(),
                        len: bytes.len(),
                    },
                    size,
                )
            }
            ImageSource::Url(url) => {
                let size = if url.ends_with(".svg") { hint.physical } else { None };
                (SourceKey::Url(url.clone()), size)
            }
        }
    }
}

impl ImageLoader for Loader {
    fn load(&mut self, source: ImageSource, hint: SizeHint) -> ImageTicket {
        let key = Self::key(&source, hint);
        if let Some(ticket) = self.cache.get(&key)
            && !matches!(ticket.state(), LoadState::Failed(_))
        {
            return ticket.clone();
        }
        let ticket = ImageTicket::pending();
        let id = self.next;
        self.next += 1;
        self.waiting.insert(id, ticket.clone());
        self.cache.insert(key, ticket.clone());
        let sender = self.sender.clone();
        let source = match source {
            ImageSource::Bytes(bytes) => Owned::Bytes(bytes.to_vec()),
            ImageSource::Url(path) => Owned::Path(path),
        };
        thread::spawn(move || {
            let result = match source {
                Owned::Bytes(bytes) => decode(&bytes, hint),
                Owned::Path(path) => std::fs::read(path)
                    .map_err(|_| LoadError::Unavailable)
                    .and_then(|bytes| decode(&bytes, hint)),
            };
            let _ = sender.send((id, result));
        });
        ticket
    }

    fn poll(&mut self, sink: &mut dyn ImageSink) -> usize {
        let mut resolved = 0;
        while let Ok((id, result)) = self.receiver.try_recv() {
            let Some(ticket) = self.waiting.remove(&id) else {
                continue;
            };
            ticket.resolve(match result {
                Ok(decoded) => LoadState::Ready(sink.create_image(decoded.into_image_data())),
                Err(error) => LoadState::Failed(error),
            });
            resolved += 1;
        }
        resolved
    }
}
