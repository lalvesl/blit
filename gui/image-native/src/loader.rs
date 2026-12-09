use std::{
    hash::{DefaultHasher, Hash, Hasher},
    panic::{AssertUnwindSafe, catch_unwind},
    rc::Rc,
    sync::{
        Arc, Mutex,
        mpsc::{Receiver, Sender, channel},
    },
    thread,
};

use blit::Size;
use blit_gui::loader::{ImageLoader, ImageSink, ImageSource, ImageTicket, LoadError, LoadState, SizeHint};

use crate::{Decoded, decode, decode::is_svg};

/// svg rasters are rounded up to a multiple of this many physical pixels per side
///
/// continuous zooming would otherwise rasterise at every step and fill the cache
const SIZE_BUCKET: u32 = 16;

const MAX_WORKERS: usize = 4;

type Waker = Arc<dyn Fn() + Send + Sync>;
type Finished = (u64, Result<Decoded, LoadError>);

/// a source that can cross to a worker thread
enum Owned {
    Bytes(Vec<u8>),
    Path(String),
}

struct Job {
    id: u64,
    source: Owned,
    hint: SizeHint,
}

enum Source {
    Bytes(Rc<[u8]>, u64),
    Url(String),
}

struct Entry {
    source: Source,
    size: Option<Size<u32>>,
    ticket: ImageTicket,
}

impl Entry {
    fn is(&self, source: &ImageSource, size: Option<Size<u32>>) -> bool {
        self.size == size
            && match (&self.source, source) {
                (Source::Bytes(own, _), ImageSource::Bytes(other)) => Rc::ptr_eq(own, other),
                (Source::Url(own), ImageSource::Url(other)) => own == other,
                _ => false,
            }
    }

    /// same as [`is`](Self::is) but compares content when the buffers are different allocations
    fn matches(&self, source: &ImageSource, hash: u64, size: Option<Size<u32>>) -> bool {
        self.size == size
            && match (&self.source, source) {
                (Source::Bytes(own, own_hash), ImageSource::Bytes(other)) => *own_hash == hash && **own == **other,
                (Source::Url(own), ImageSource::Url(other)) => own == other,
                _ => false,
            }
    }
}

/// decodes on a small pool of worker threads and caches results by source and, for svg, raster size
///
/// url sources are file paths. Repeated loads of the same source return the same ticket, and
/// the same goes for svg at sizes that round up to the same 16 pixel bucket, so passing the
/// layout size every frame is cheap. Call [`trim`](Self::trim) now and then, for instance once
/// per frame or after a zoom change, to drop rasters nothing uses anymore.
///
/// the waker runs on a worker thread whenever a result is ready; use it to wake an idle event
/// loop, which then calls [`poll`](ImageLoader::poll)
pub struct Loader {
    jobs: Sender<Job>,
    finished: Receiver<Finished>,
    next: u64,
    waiting: std::collections::HashMap<u64, ImageTicket>,
    cache: Vec<Entry>,
}

impl Default for Loader {
    /// creates a loader that never wakes anything; the host has to poll
    fn default() -> Self {
        Self::new(|| {})
    }
}

impl Loader {
    pub fn new(waker: impl Fn() + Send + Sync + 'static) -> Self {
        let waker: Waker = Arc::new(waker);
        let (jobs, queue) = channel::<Job>();
        let (results, finished) = channel();
        let queue = Arc::new(Mutex::new(queue));
        let workers = thread::available_parallelism().map_or(1, usize::from).min(MAX_WORKERS);
        for _ in 0..workers {
            let (queue, results, waker) = (queue.clone(), results.clone(), waker.clone());
            thread::spawn(move || {
                // the lock is released before decoding, only the wait for a job holds it
                while let Ok(job) = queue.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).recv() {
                    let result = run(job.source, job.hint);
                    if results.send((job.id, result)).is_err() {
                        return;
                    }
                    waker();
                }
            });
        }
        Self {
            jobs,
            finished,
            next: 0,
            waiting: Default::default(),
            cache: Vec::new(),
        }
    }

    /// number of distinct rasters kept by the cache
    pub fn cached(&self) -> usize {
        self.cache.len()
    }

    /// drops cache entries that nothing but the cache refers to anymore
    pub fn trim(&mut self) {
        self.cache
            .retain(|entry| entry.ticket.is_shared() || matches!(entry.ticket.state(), LoadState::Pending));
    }

    fn size_key(source: &ImageSource, hint: SizeHint) -> Option<Size<u32>> {
        let vector = match source {
            ImageSource::Bytes(bytes) => is_svg(bytes),
            ImageSource::Url(url) => {
                let path = url.split(['?', '#']).next().unwrap_or_default();
                path.to_ascii_lowercase().ends_with(".svg")
            }
        };
        let bucket = |side: u32| side.div_ceil(SIZE_BUCKET).saturating_mul(SIZE_BUCKET);
        hint.physical
            .filter(|_| vector)
            .map(|size| Size::new(bucket(size.width), bucket(size.height)))
    }

    fn find(&self, source: &ImageSource, size: Option<Size<u32>>) -> Option<usize> {
        if let Some(found) = self.cache.iter().position(|entry| entry.is(source, size)) {
            return Some(found);
        }
        let hash = match source {
            ImageSource::Bytes(bytes) => {
                let mut hasher = DefaultHasher::new();
                bytes.hash(&mut hasher);
                hasher.finish()
            }
            ImageSource::Url(_) => 0,
        };
        self.cache.iter().position(|entry| entry.matches(source, hash, size))
    }
}

fn run(source: Owned, hint: SizeHint) -> Result<Decoded, LoadError> {
    guarded(|| match source {
        Owned::Bytes(bytes) => decode(&bytes, hint),
        Owned::Path(path) => decode(&std::fs::read(path).map_err(|_| LoadError::Unavailable)?, hint),
    })
}

/// turns a panic inside a decoder into a failed load, so tickets never stay pending
pub(crate) fn guarded(work: impl FnOnce() -> Result<Decoded, LoadError>) -> Result<Decoded, LoadError> {
    catch_unwind(AssertUnwindSafe(work)).unwrap_or(Err(LoadError::Invalid))
}

impl ImageLoader for Loader {
    fn load(&mut self, source: ImageSource, hint: SizeHint) -> ImageTicket {
        let size = Self::size_key(&source, hint);
        if let Some(found) = self.find(&source, size) {
            let ticket = &self.cache[found].ticket;
            if !matches!(ticket.state(), LoadState::Failed(_)) {
                return ticket.clone();
            }
            self.cache.remove(found);
        }
        let ticket = ImageTicket::pending();
        let id = self.next;
        self.next += 1;
        self.waiting.insert(id, ticket.clone());
        let hint = SizeHint {
            physical: size.or(hint.physical),
        };
        let (owned, source) = match source {
            ImageSource::Bytes(bytes) => {
                let mut hasher = DefaultHasher::new();
                bytes.hash(&mut hasher);
                (Owned::Bytes(bytes.to_vec()), Source::Bytes(bytes, hasher.finish()))
            }
            ImageSource::Url(url) => (Owned::Path(url.clone()), Source::Url(url)),
        };
        self.cache.push(Entry {
            source,
            size,
            ticket: ticket.clone(),
        });
        let job = Job {
            id,
            source: owned,
            hint,
        };
        if self.jobs.send(job).is_err() {
            ticket.resolve(LoadState::Failed(LoadError::Unavailable));
            self.waiting.remove(&id);
        }
        ticket
    }

    fn poll(&mut self, sink: &mut dyn ImageSink) -> usize {
        let mut resolved = 0;
        while let Ok((id, result)) = self.finished.try_recv() {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panicking_decoder_becomes_a_failure() {
        assert_eq!(guarded(|| panic!("hostile input")), Err(LoadError::Invalid));
    }
}
