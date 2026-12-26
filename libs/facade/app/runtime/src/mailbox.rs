//! Deliver worker results on the application's existing readiness loop.
use crate::Runtime;
use std::{
    io,
    sync::{Arc, mpsc},
};

use stilra_sys::eventfd::EventFd;

/// A worker's sending end of [Runtime::mailbox].
///
/// ```ignore
/// let replies = runtime.mailbox(|app, reply| { app.receive(reply); Ok(()) })?;
/// std::thread::spawn(move || replies.send(calculate()));
/// ```
pub struct Mailbox<T> {
    sender: mpsc::Sender<T>,
    wake: Arc<EventFd>,
}

impl<T> Clone for Mailbox<T> {
    fn clone(&self) -> Self {
        Self {
            sender: self.sender.clone(),
            wake: self.wake.clone(),
        }
    }
}

impl<T> Mailbox<T> {
    pub fn send(&self, value: T) -> io::Result<()> {
        self.sender
            .send(value)
            .map_err(|_| io::ErrorKind::BrokenPipe)?;
        self.wake.signal(1)
    }
}

impl<'a, M: 'static> Runtime<'a, M> {
    /// Deliver a worker result to an infallible model update.
    pub fn model_mailbox<T: Send + 'a>(
        &mut self,
        mut update: impl FnMut(&mut M, T) + 'a,
    ) -> Result<Mailbox<T>, std::io::Error> {
        self.mailbox(move |model, value| {
            update(model, value);
            Ok(())
        })
    }

    /// Runs `update` on the loop whenever system fallback fonts finish loading for any
    /// `Text` in the process, so glyphs the configured font lacks stop drawing as its
    /// missing glyph. `update` marks the app's text-bearing surfaces dirty.
    #[cfg(feature = "ui")]
    pub fn on_fonts_ready(
        &mut self,
        mut update: impl FnMut(&mut M) + 'a,
    ) -> Result<(), std::io::Error> {
        let wake = Arc::new(EventFd::new(0, false)?);
        let signal = wake.clone();
        let guard =
            stilra_ui_core_paint::text::add_default_fonts_ready(move || drop(signal.signal(1)));
        self.on_readable(wake, move |model, counter| {
            let _keep = &guard;
            if counter.read()?.unwrap_or_default() > 0 {
                update(model);
            }
            Ok(true)
        })?;
        Ok(())
    }

    pub fn mailbox<T: Send + 'a>(
        &mut self,
        mut receive: impl FnMut(&mut M, T) -> Result<(), std::io::Error> + 'a,
    ) -> Result<Mailbox<T>, std::io::Error> {
        let (sender, receiver) = mpsc::channel();
        let wake = Arc::new(EventFd::new(0, false)?);
        self.on_readable(wake.clone(), move |model, counter| {
            for _ in 0..counter.read()?.unwrap_or_default() {
                receive(model, receiver.try_recv().map_err(io::Error::other)?)?;
            }

            Ok(true)
        })?;
        Ok(Mailbox { sender, wake })
    }
}
