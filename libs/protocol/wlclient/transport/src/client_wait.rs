use crate::{Deadline, Error, Poll, Source};
use std::sync::Arc;

const WAYLAND: u64 = u64::MAX;
const TIMER: u64 = u64::MAX - 1;

/// What the app should handle after a wait.
///
/// ```text
/// use stilra_wlclient::Wake;
///
/// assert!(matches!(Wake::Dispatch, Wake::Dispatch | Wake::Deadline));
/// ```
pub enum Wake {
    /// Dispatch pending Wayland events before the next update.
    Dispatch,
    /// The deadline expired and was consumed.
    Deadline,
    /// An app-owned descriptor is ready.
    External(u64),
    /// No descriptor was ready and the caller opted into idle work.
    Idle,
    /// Wayland read or flush failed. The app decides how to exit.
    Disconnected(Error),
}

/// Wait on Wayland, a monotonic deadline and app-owned descriptors.
///
/// Dispatch pending events, update the app, then wait. External work runs
/// after the prepared Wayland read has been canceled. Reserve the top two
/// poll tokens for Wayland and the timer.
///
/// ```no_run
/// use stilra_wlclient::{ClientWait, Poll, Source, Wake};
///
/// struct App;
/// stilra_wlclient::delegate_registry!(App);
///
/// # fn main() -> Result<(), stilra_wlclient::Error> {
/// let (source, _) = Source::<App>::connect()?;
/// let mut wait = ClientWait::new(source, Poll::new()?)?;
/// let mut app = App;
///
/// loop {
///     wait.dispatch_pending(&mut app)?;
///     // Commit app updates and compute the next deadline here.
///     match wait.next(None, false)? {
///         Wake::Disconnected(error) => return Err(error),
///         _ => {}
///     }
/// }
/// # }
/// ```
pub struct ClientWait<D> {
    source: Source<D>,
    poll: Arc<Poll>,
    deadline: Option<Deadline>,
}

impl<D: 'static> ClientWait<D> {
    pub fn new(source: Source<D>, poll: Poll) -> Result<Self, Error> {
        Self::with_poll(source, Arc::new(poll))
    }

    /// Share the poll with service handles that update interests after a command.
    pub fn with_poll(mut source: Source<D>, poll: Arc<Poll>) -> Result<Self, Error> {
        source.watch(&poll, WAYLAND)?;

        Ok(Self {
            source,
            poll,
            deadline: None,
        })
    }

    /// Register app descriptors here using tokens below `u64::MAX - 1`.
    pub fn poll(&self) -> &Poll {
        &self.poll
    }

    /// Create protocol objects on the queue dispatched by this wait loop.
    pub fn queue(&self) -> wayland_client::QueueHandle<D> {
        self.source.handle()
    }

    pub fn dispatch_pending(&mut self, app: &mut D) -> Result<usize, Error> {
        self.source.dispatch(app)
    }

    pub fn roundtrip(&mut self, app: &mut D) -> Result<usize, Error> {
        self.source.roundtrip(app)
    }

    /// Arm an absolute monotonic deadline in nanoseconds, or disarm with `None`.
    pub fn set_deadline(&mut self, monotonic_deadline_ns: Option<u64>) -> Result<(), Error> {
        if self.deadline.is_none() && monotonic_deadline_ns.is_some() {
            let deadline = Deadline::new()?;
            deadline.watch(&self.poll, TIMER)?;
            self.deadline = Some(deadline);
        }

        if let Some(deadline) = &mut self.deadline {
            deadline.set(monotonic_deadline_ns)?;
        }

        Ok(())
    }

    pub fn next(
        &mut self,
        monotonic_deadline_ns: Option<u64>,
        idle_work: bool,
    ) -> Result<Wake, Error> {
        self.set_deadline(monotonic_deadline_ns)?;
        self.wait(idle_work)
    }

    /// Wait using the existing deadline. Opt into idle work only when there
    /// is a bounded work item to run if both the event queue and poll are empty.
    pub fn wait(&mut self, idle_work: bool) -> Result<Wake, Error> {
        match self.source.prepare(&self.poll) {
            Ok(false) => return Ok(Wake::Dispatch),
            Err(error) => return Ok(Wake::Disconnected(error)),
            Ok(true) => {}
        }

        let event = if idle_work {
            self.poll.try_wait()
        } else {
            self.poll.wait().map(Some)
        };

        let token = match event {
            Ok(Some(token)) => token,
            other => {
                self.source.cancel_read();

                return other.map(|_| Wake::Idle).map_err(Error::from);
            }
        };

        match self.source.ready(token) {
            Err(error) => Ok(Wake::Disconnected(error)),
            Ok(true) => Ok(Wake::Dispatch),
            Ok(false) if token == TIMER => {
                self.deadline
                    .as_mut()
                    .expect("registered deadline")
                    .fire()?;

                Ok(Wake::Deadline)
            }
            Ok(false) => Ok(Wake::External(token)),
        }
    }
}
