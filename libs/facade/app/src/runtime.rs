//! Readiness and deadlines for clients that own several Wayland surfaces.
use std::{
    io::{Read, Write},
    ops::ControlFlow,
    os::{
        fd::{AsFd, BorrowedFd},
        unix::net::UnixStream,
    },
    sync::mpsc::{self, Sender},
    thread,
};

use std::path::PathBuf;
use std::{io, rc::Rc, time::Duration};
use stilra_sys::event::Timer;
use stilra_sys::inotify::DirectoryWatch;
use stilra_wlclient::{ClientWait, Error as WaylandError, Poll, Source, Wake};

type Result<T> = std::io::Result<T>;
type Callback<'a, M> = Box<dyn FnMut(&mut M, u32) -> Result<bool> + 'a>;

fn connection_closed(error: WaylandError) -> Result<()> {
    if error.compositor_disconnected() {
        stilra_log::info!("app", "compositor disconnected: {error}");
        Ok(())
    } else {
        Err(error.into())
    }
}

/// Reset or cancel a callback registered with [`Runtime::after`].
///
/// ```no_run
/// # use stilra_app::{Runtime, Timeout};
/// # use std::time::Duration;
/// # fn example(runtime: &mut Runtime<'_, bool>) -> std::io::Result<()> {
/// let hide = runtime.after(Duration::from_secs(2), |visible| {
///     *visible = false;
///     Ok(())
/// })?;
/// hide.reset(Duration::from_secs(3))?;
/// # Ok(()) }
/// ```
#[derive(Clone)]
pub struct Timeout(Rc<Timer>);

impl Timeout {
    pub fn reset(&self, delay: Duration) -> io::Result<()> {
        let nanos = u64::try_from(delay.as_nanos()).unwrap_or(u64::MAX);
        self.0.set(nanos.max(1))
    }

    pub fn cancel(&self) -> io::Result<()> {
        self.0.set(0)
    }
}

/// Dispatch Wayland and typed readiness callbacks before each model update.
///
/// ```no_run
/// # use stilra_app::{Runtime, wl::Source};
/// # struct State;
/// # stilra_app::wl::delegate_registry!(State);
/// # fn example(source: Source<State>) -> std::io::Result<()> {
/// Runtime::new(source)?.run(&mut State, |_| Ok(None))
/// # }
/// ```
pub struct Runtime<'a, M> {
    #[cfg(feature = "dbus")]
    pub(crate) system_bus: std::cell::RefCell<Option<crate::system_bus::SystemBus<'a, M>>>,
    #[cfg(feature = "dbus")]
    pub(crate) session_bus: std::cell::RefCell<Option<crate::system_bus::SystemBus<'a, M>>>,
    pub(crate) wait: ClientWait<M>,
    pub(crate) poll: std::sync::Arc<Poll>,
    pub(crate) callbacks: Vec<Callback<'a, M>>,
}

impl<M> AsFd for Runtime<'_, M> {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.poll.as_fd()
    }
}

impl<'a, M: 'static> Runtime<'a, M> {
    /// Connect to Wayland and prepare one poll loop for the model.
    pub fn connect() -> Result<(Self, crate::wl::Globals)>
    where
        M: wayland_client::Dispatch<
                wayland_client::protocol::wl_registry::WlRegistry,
                wayland_client::globals::GlobalListContents,
            >,
    {
        Self::connect_profiled(|_| {})
    }

    /// Connect and sample model-owned memory on profile collector requests.
    pub fn connect_profiled(sample: impl FnMut(&M) + 'a) -> Result<(Self, crate::wl::Globals)>
    where
        M: wayland_client::Dispatch<
                wayland_client::protocol::wl_registry::WlRegistry,
                wayland_client::globals::GlobalListContents,
            >,
    {
        let profile = crate::profiling::endpoint();
        let (source, globals) =
            crate::profiling::stage("service:wayland-connect", [0; 3], Source::connect)?;
        crate::profiling::phase("startup:wayland");
        stilra_log::info!(
            "startup",
            backend = "wayland",
            renderer = "software",
            outputs = globals.list().contents().with_list(|list| list
                .iter()
                .filter(|global| global.interface == "wl_output")
                .count()),
            "Wayland connection ready"
        );
        Ok((Self::new_profiled(source, sample, profile)?, globals))
    }

    /// Create model-specific protocol objects on this runtime's queue.
    pub fn queue(&self) -> wayland_client::QueueHandle<M> {
        self.wait.queue()
    }

    /// Wait for initial protocol replies before entering the readiness loop.
    pub fn roundtrip(&mut self, model: &mut M) -> Result<usize> {
        Ok(self.wait.roundtrip(model)?)
    }

    pub fn new(source: Source<M>) -> Result<Self> {
        Self::new_profiled(source, |_| {}, crate::profiling::endpoint())
    }

    fn new_profiled(
        source: Source<M>,
        sample: impl FnMut(&M) + 'a,
        profile: Option<stilra_trace::profile::Endpoint>,
    ) -> Result<Self> {
        let poll = std::sync::Arc::new(Poll::new()?);
        // Tokens `stilra_wlclient::ClientWait` registers for the connection and its timer.
        stilra_sys::event::name_wakeup(u64::MAX, "wayland connection");
        stilra_sys::event::name_wakeup(u64::MAX - 1, "deadline timer");
        let mut runtime = Self {
            #[cfg(feature = "dbus")]
            system_bus: Default::default(),
            #[cfg(feature = "dbus")]
            session_bus: Default::default(),
            wait: ClientWait::with_poll(source, poll.clone())?,
            poll,
            callbacks: Vec::new(),
        };

        crate::profiling::attach(&mut runtime, profile, sample)?;

        Ok(runtime)
    }

    /// Keep a readable source registered for the lifetime of the loop.
    /// Return false from the callback to finish before the next update.
    pub fn on_readable<S: AsFd + 'a>(
        &mut self,
        mut source: S,
        mut ready: impl FnMut(&mut M, &mut S) -> Result<bool> + 'a,
    ) -> Result<()> {
        let token = self.source_token()?;
        // The source's Rust type names it in wakeup reports, e.g. the panel's clock timer.
        stilra_sys::event::name_wakeup(token, std::any::type_name::<S>());
        self.wait.poll().watch(source.as_fd(), token)?;
        self.callbacks
            .push(Box::new(move |model, _| ready(model, &mut source)));
        Ok(())
    }

    /// Deliver ordered worker replies through the runtime's existing poll loop.
    ///
    /// Register the receiver before submitting work. Keep the lane in the model
    /// and handle rejected jobs without marking them in flight.
    ///
    /// ```no_run
    /// use stilra_app::{Completions, Lane, Runtime};
    /// fn start(runtime: &mut Runtime<'_, u32>) -> std::io::Result<Lane<u32>> {
    ///     let replies = Completions::new(4)?;
    ///     let lane = replies.lane("double", 2, |value: u32| value * 2)?;
    ///     runtime.on_completions(replies, |state, reply| *state = reply)?;
    ///     lane.submit(3).map_err(std::io::Error::other)?;
    ///     Ok(lane)
    /// }
    /// ```
    pub fn on_completions<R: Send + 'static>(
        &mut self,
        completions: crate::Completions<R>,
        mut receive: impl FnMut(&mut M, R) + 'a,
    ) -> Result<()> {
        self.on_readable(completions, move |model, completions| {
            completions.drain(|reply| receive(model, reply))?;
            Ok(true)
        })
    }

    /// Watch a source that signals priority changes, such as proc mountinfo.
    pub fn on_priority<S: AsFd + 'a>(
        &mut self,
        mut source: S,
        mut ready: impl FnMut(&mut M, &mut S) -> Result<bool> + 'a,
    ) -> Result<()> {
        let token = self.source_token()?;
        stilra_sys::event::name_wakeup(token, std::any::type_name::<S>());
        self.wait
            .poll()
            .watch_service(source.as_fd(), token, false, false, true)?;
        self.callbacks
            .push(Box::new(move |model, _| ready(model, &mut source)));
        Ok(())
    }

    pub(crate) fn source_token(&self) -> io::Result<u64> {
        let index = u32::try_from(self.callbacks.len())
            .ok()
            .filter(|index| *index < u32::MAX - 2)
            .ok_or_else(|| io::Error::other("too many event sources"))?;
        Ok(u64::from(index) << u32::BITS)
    }

    /// Return the next absolute monotonic deadline in nanoseconds from update.
    pub fn run(
        self,
        model: &mut M,
        mut update: impl FnMut(&mut M) -> Result<Option<u64>>,
    ) -> Result<()> {
        self.run_with_idle(model, |model| Ok((update(model)?, false)), |_| Ok(()))
    }

    /// Run one idle item only when update requests it and no source is ready.
    pub fn run_with_idle(
        self,
        model: &mut M,
        mut update: impl FnMut(&mut M) -> Result<(Option<u64>, bool)>,
        idle: impl FnMut(&mut M) -> Result<()>,
    ) -> Result<()> {
        self.drive(
            model,
            |model| Ok(ControlFlow::Continue(update(model)?)),
            idle,
        )
    }

    /// Return `Break(())` from update to finish before the next wait, or
    /// `Continue(deadline)` to wait for readiness or an absolute monotonic deadline.
    pub fn run_until(
        self,
        model: &mut M,
        mut update: impl FnMut(&mut M) -> Result<ControlFlow<(), Option<u64>>>,
    ) -> Result<()> {
        self.drive(
            model,
            |model| Ok(update(model)?.map_continue(|deadline| (deadline, false))),
            |_| Ok(()),
        )
    }

    pub(crate) fn dispatch_external(&mut self, model: &mut M, token: u64) -> Result<bool> {
        #[cfg(feature = "dbus")]
        {
            let bus = match token {
                crate::system_bus::SYSTEM_TOKEN => self.system_bus.get_mut(),
                crate::system_bus::SESSION_TOKEN => self.session_bus.get_mut(),
                _ => return self.callbacks[(token >> u32::BITS) as usize](model, token as u32),
            };

            if let Some(bus) = bus {
                bus.ready(model)?;
            }

            Ok(true)
        }

        #[cfg(not(feature = "dbus"))]
        self.callbacks[(token >> u32::BITS) as usize](model, token as u32)
    }

    /// Drive this runtime from a parent poll without blocking. Call once at startup
    /// and again each time the runtime descriptor is readable. Returns false on exit.
    ///
    /// ```no_run
    /// # use stilra_app::{Runtime, wl::Poll};
    /// # use std::{ops::ControlFlow, os::fd::AsFd};
    /// # fn example(mut runtime: Runtime<'_, bool>) -> std::io::Result<()> {
    /// let parent = Poll::new()?;
    /// parent.watch(runtime.as_fd(), 0)?;
    /// let mut state = true;
    /// while runtime.dispatch_ready(&mut state, |_| Ok(ControlFlow::Continue(None)))? {
    ///     parent.wait()?;
    /// }
    /// # Ok(()) }
    /// ```
    pub fn dispatch_ready(
        &mut self,
        model: &mut M,
        mut update: impl FnMut(&mut M) -> Result<ControlFlow<(), Option<u64>>>,
    ) -> Result<bool> {
        loop {
            if let Err(error) = self.wait.dispatch_pending(model) {
                return connection_closed(error).map(|()| false);
            }

            let ControlFlow::Continue(deadline) = update(model)? else {
                return Ok(false);
            };

            match self.wait.next(deadline, true)? {
                Wake::Idle => return Ok(true),
                Wake::External(token) => {
                    if !self.dispatch_external(model, token)? {
                        return Ok(false);
                    }
                }
                Wake::Disconnected(error) => return connection_closed(error).map(|()| false),
                _ => {}
            }
        }
    }

    fn drive(
        mut self,
        model: &mut M,
        mut update: impl FnMut(&mut M) -> Result<ControlFlow<(), (Option<u64>, bool)>>,
        mut idle: impl FnMut(&mut M) -> Result<()>,
    ) -> Result<()> {
        loop {
            if let Err(error) = self.wait.dispatch_pending(model) {
                return connection_closed(error);
            }

            let ControlFlow::Continue((deadline, pending_idle)) = update(model)? else {
                return Ok(());
            };

            match self.wait.next(deadline, pending_idle)? {
                Wake::Idle => idle(model)?,
                Wake::External(token) => {
                    if !self.dispatch_external(model, token)? {
                        return Ok(());
                    }
                }
                Wake::Disconnected(error) => return connection_closed(error),
                _ => {}
            }
        }
    }

    /// Coalesce one batch of application directory changes into one callback.
    pub fn watch_directories(
        &mut self,
        paths: &[PathBuf],
        mut changed: impl FnMut(&mut M) -> Result<()> + 'a,
    ) -> Result<()> {
        self.on_readable(DirectoryWatch::new(paths)?, move |model, watch| {
            if watch.changed()? {
                changed(model)?;
            }

            Ok(true)
        })
    }

    /// Schedule a one-shot callback and return its reset handle.
    pub fn after(
        &mut self,
        delay: Duration,
        mut expired: impl FnMut(&mut M) -> Result<()> + 'a,
    ) -> Result<Timeout> {
        let timeout = Timeout(Rc::new(Timer::new()?));
        timeout.reset(delay)?;
        self.on_readable(timeout.0.clone(), move |model, timer| {
            timer.consume_shared()?;
            expired(model)?;
            Ok(true)
        })?;
        Ok(timeout)
    }
}

/// Run jobs serially off the event thread and deliver results in submission order.
pub fn worker<M: 'static, J: Send + 'static, R: Send + 'static>(
    runtime: &mut Runtime<'_, M>,
    name: &str,
    mut process: impl FnMut(J) -> R + Send + 'static,
    mut receive: impl FnMut(&mut M, R) -> Result<()> + 'static,
) -> Result<Sender<J>> {
    let (jobs, requests) = mpsc::channel();
    let (results, replies) = mpsc::channel();
    let (reader, mut writer) = UnixStream::pair()?;
    thread::Builder::new().name(name.into()).spawn(move || {
        for job in requests {
            if results.send(process(job)).is_err() || writer.write_all(&[1]).is_err() {
                break;
            }
        }
    })?;
    runtime.on_readable(reader, move |model, reader| {
        reader.read_exact(&mut [0])?;
        receive(model, replies.recv().map_err(io::Error::other)?)?;
        Ok(true)
    })?;
    Ok(jobs)
}
