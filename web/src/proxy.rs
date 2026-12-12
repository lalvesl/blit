//! waking the app from outside the frame loop: a `fetch` that finishes, a web socket message, an interval
//!
//! the desktop has `EventLoopProxy::send_event`, which hands the application a value and draws a frame. a page has
//! one thread, so the counterpart here is a handle that lives on it: [`WebProxy`] from [`run_with_input`], and
//! [`Waker`] from [`WebContext::waker`](crate::WebContext::waker) for an app that keeps its own state in an `Rc`.
//! neither is `Send`, they are for closures of the page and for `wasm_bindgen_futures::spawn_local`

use std::cell::{Cell, RefCell};

/// whether something outside asked for a frame, which the host reads when it wakes
///
/// a flag, not a call into the host, so it can be set while the host is busy with a frame
#[derive(Default)]
pub(crate) struct Nudge {
    requested: Cell<bool>,
}

impl Nudge {
    pub(crate) fn set(&self) {
        self.requested.set(true);
    }

    pub(crate) fn is_set(&self) -> bool {
        self.requested.get()
    }

    /// reads the request and clears it
    pub(crate) fn take(&self) -> bool {
        self.requested.replace(false)
    }
}

/// the values sent to the app that no frame has taken yet
pub(crate) struct Mailbox<T> {
    queue: RefCell<Vec<T>>,
}

impl<T> Default for Mailbox<T> {
    fn default() -> Self {
        Self {
            queue: RefCell::new(Vec::new()),
        }
    }
}

impl<T> Mailbox<T> {
    pub(crate) fn push(&self, value: T) {
        self.queue.borrow_mut().push(value);
    }

    /// hands every value to `receive` in the order sent, including those it sends while receiving, and returns
    /// whether there were any
    pub(crate) fn deliver(&self, mut receive: impl FnMut(T)) -> bool {
        let mut delivered = false;
        loop {
            // taken out first, so `receive` can send
            let batch = std::mem::take(&mut *self.queue.borrow_mut());
            if batch.is_empty() {
                return delivered;
            }
            delivered = true;
            for value in batch {
                receive(value);
            }
        }
    }
}

/// the value a [`WebProxy::send`] could not deliver because the page is gone
#[derive(Debug, PartialEq, Eq)]
pub struct Closed<T>(pub T);

#[cfg(target_arch = "wasm32")]
pub use self::web::{Waker, WebProxy};

#[cfg(target_arch = "wasm32")]
mod web {
    use std::{
        cell::RefCell,
        rc::{Rc, Weak},
    };

    use super::{Closed, Mailbox, Nudge};
    use crate::host::{Host, request};

    /// asks the host for a frame from anywhere on the page
    ///
    /// cheap to clone and to call: a frame is drawn once for any number of requests before it. it is safe from a
    /// closure the browser calls, a future on `wasm_bindgen_futures::spawn_local`, and from the app's own build
    #[derive(Clone)]
    pub struct Waker {
        host: Weak<RefCell<Host>>,
        wake: Rc<Nudge>,
    }

    impl Waker {
        pub(crate) fn new(host: &Rc<RefCell<Host>>) -> Self {
            Self {
                host: Rc::downgrade(host),
                wake: host.borrow().wake.clone(),
            }
        }

        /// draws a frame soon, and nothing else: the build runs with whatever state the app holds by then
        ///
        /// ```ignore
        /// let waker = ui.context().waker();
        /// wasm_bindgen_futures::spawn_local(async move {
        ///     let text = fetch_text("/data.json").await;
        ///     *shared.borrow_mut() = Some(text); // state the build reads
        ///     waker.request_frame();
        /// });
        /// ```
        pub fn request_frame(&self) {
            self.wake.set();
            if let Some(host) = self.host.upgrade() {
                // inside a frame the host is borrowed and reads the flag when it ends
                let free = host.try_borrow_mut().is_ok();
                if free {
                    request(&host);
                }
            }
        }
    }

    /// delivers values to the app and draws a frame for each, from anywhere on the page
    ///
    /// returned by [`run_with_input`](crate::run_with_input), the web counterpart of the desktop `EventLoopProxy`. the
    /// values reach the closure given to `run_with_input` at the start of the next frame, in the order they were
    /// sent. use it when a result has to reach the app as a value; an app that shares its state in an `Rc` can ask
    /// for a frame with [`Waker::request_frame`] alone
    pub struct WebProxy<T = ()> {
        waker: Waker,
        mailbox: Rc<Mailbox<T>>,
    }

    impl<T> Clone for WebProxy<T> {
        fn clone(&self) -> Self {
            Self {
                waker: self.waker.clone(),
                mailbox: self.mailbox.clone(),
            }
        }
    }

    impl<T> WebProxy<T> {
        pub(crate) fn new(waker: Waker, mailbox: Rc<Mailbox<T>>) -> Self {
            Self { waker, mailbox }
        }

        /// queues `input` for the app and draws a frame
        ///
        /// fails, handing the value back, only when the page's host is gone
        pub fn send(&self, input: T) -> Result<(), Closed<T>> {
            if self.waker.host.strong_count() == 0 {
                return Err(Closed(input));
            }
            self.mailbox.push(input);
            self.waker.request_frame();
            Ok(())
        }

        /// draws a frame, see [`Waker::request_frame`]
        pub fn request_frame(&self) {
            self.waker.request_frame();
        }

        pub fn waker(&self) -> Waker {
            self.waker.clone()
        }
    }
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use super::*;

    #[test]
    fn a_request_is_read_once() {
        let wake = Nudge::default();
        assert!(!wake.take());
        wake.set();
        wake.set();
        assert!(wake.is_set());
        assert!(wake.take());
        assert!(!wake.take());
    }

    #[test]
    fn values_arrive_in_order_including_those_sent_while_receiving() {
        let mailbox = Rc::new(Mailbox::default());
        assert!(!mailbox.deliver(|_: u32| unreachable!()));
        mailbox.push(1);
        mailbox.push(2);
        let mut seen = Vec::new();
        let again = mailbox.clone();
        assert!(mailbox.deliver(|value| {
            seen.push(value);
            if value == 1 {
                again.push(3);
            }
        }));
        assert_eq!(seen, [1, 2, 3]);
        assert!(!mailbox.deliver(|_| unreachable!()));
    }
}
