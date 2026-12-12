//! Binding advertised globals with version caps.

use std::ops::RangeInclusive;

use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle,
    globals::{BindError, GlobalList, GlobalListContents},
    protocol::{wl_compositor, wl_region, wl_registry, wl_surface},
};

use crate::Error;

/// Globals the compositor advertised at connect time.
///
/// `bind` caps the version at what the app was written for, so a newer
/// compositor never sends events the app does not know.
///
/// ```no_run
/// use stilra_wlclient::{Globals, Source};
/// use stilra_wlclient::wayland_client::protocol::{wl_compositor::WlCompositor, wl_seat::WlSeat};
///
/// struct App;
/// stilra_wlclient::delegate_core!(App);
/// stilra_wlclient::delegate_registry!(App);
/// stilra_wlclient::wayland_client::delegate_noop!(App: ignore WlSeat);
///
/// # fn main() -> Result<(), stilra_wlclient::Error> {
/// let (source, globals) = Source::<App>::connect()?;
/// let queue = source.handle();
///
/// // Any version from 1, at most 4.
/// let compositor: WlCompositor = globals.bind(&queue, 4)?;
///
/// // Version 3 or later required, at most 4.
/// let seat: WlSeat = globals.bind_range(&queue, 3..=4)?;
///
/// // Optional: None when absent.
/// let maybe_seat: Option<WlSeat> = globals.try_bind(&queue, 4);
/// # Ok(())
/// # }
/// ```
pub struct Globals(GlobalList);

impl Globals {
    /// Wrap a registry collected by an existing Wayland event queue.
    pub fn new(list: GlobalList) -> Self {
        Self(list)
    }

    /// Bind `I` at the advertised version, capped at `max_version`.
    pub fn bind<I, D>(&self, queue: &QueueHandle<D>, max_version: u32) -> Result<I, Error>
    where
        I: Proxy + 'static,
        D: Dispatch<I, ()> + 'static,
    {
        self.bind_range(queue, 1..=max_version)
    }

    /// Bind `I`, failing when the compositor's version is below the range.
    pub fn bind_range<I, D>(
        &self,
        queue: &QueueHandle<D>,
        versions: RangeInclusive<u32>,
    ) -> Result<I, Error>
    where
        I: Proxy + 'static,
        D: Dispatch<I, ()> + 'static,
    {
        let minimum = *versions.start();

        self.0
            .bind(queue, versions, ())
            .map_err(|error| bind_error(error, I::interface().name, minimum))
    }

    /// Bind `I` if advertised, capped at `max_version`.
    pub fn try_bind<I, D>(&self, queue: &QueueHandle<D>, max_version: u32) -> Option<I>
    where
        I: Proxy + 'static,
        D: Dispatch<I, ()> + 'static,
    {
        self.bind(queue, max_version).ok()
    }

    /// Identify the compositor that owns this socket, including connections
    /// passed via WAYLAND_SOCKET. Useful for scoping per-display runtime data.
    pub fn compositor_pid(&self) -> Option<u32> {
        let backend = self.0.registry().backend().upgrade()?;
        let peer = stilra_sys::peercred::peer_credentials(backend.poll_fd()).ok()?;

        (peer.pid != 0).then_some(peer.pid)
    }

    /// The underlying list, for binds that need user data.
    pub fn list(&self) -> &GlobalList {
        &self.0
    }
}

/// Name the interface in a bind failure; kept out of the generic `bind_range`
/// so each bound interface does not repeat it.
fn bind_error(error: BindError, interface: &'static str, minimum: u32) -> Error {
    match error {
        BindError::NotPresent => Error::MissingGlobal(interface),
        BindError::UnsupportedVersion => Error::OldGlobal { interface, minimum },
    }
}

/// Registry events after connect: ignored by apps that bind globals once.
impl<D> Dispatch<wl_registry::WlRegistry, GlobalListContents, D> for Globals
where
    D: Dispatch<wl_registry::WlRegistry, GlobalListContents>,
{
    fn event(
        _: &mut D,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<D>,
    ) {
    }
}

impl<D> Dispatch<wl_compositor::WlCompositor, (), D> for Globals
where
    D: Dispatch<wl_compositor::WlCompositor, ()>,
{
    fn event(
        _: &mut D,
        _: &wl_compositor::WlCompositor,
        _: wl_compositor::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<D>,
    ) {
    }
}

/// Surface enter/leave and preferred scale; apps track outputs through [`crate::Outputs`].
impl<D> Dispatch<wl_surface::WlSurface, (), D> for Globals
where
    D: Dispatch<wl_surface::WlSurface, ()>,
{
    fn event(
        _: &mut D,
        _: &wl_surface::WlSurface,
        _: wl_surface::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<D>,
    ) {
    }
}

impl<D> Dispatch<wl_region::WlRegion, (), D> for Globals
where
    D: Dispatch<wl_region::WlRegion, ()>,
{
    fn event(
        _: &mut D,
        _: &wl_region::WlRegion,
        _: wl_region::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<D>,
    ) {
    }
}
