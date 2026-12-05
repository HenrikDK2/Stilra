//! `ext-session-lock-v1` client: lock the session and cover each output.
//!
//! [`SessionLock::request`] asks the compositor to lock; the compositor
//! answers with [`LockHandler::lock_locked`] once the screen shows no client
//! content, or [`LockHandler::lock_finished`] when it refuses (another lock
//! client holds the session). [`SessionLock::surface`] gives an output its
//! lock surface; the first configure carries the size to draw at.
//! [`SessionLock::unlock`] ends the lock and must follow `lock_locked`.
//!
//! ```no_run
//! use stilra_wlclient::{LockHandler, Size};
//!
//! struct App {
//!     locked: bool,
//! }
//!
//! impl LockHandler for App {
//!     type Key = ();
//!
//!     fn lock_locked(&mut self) {
//!         self.locked = true;
//!     }
//!
//!     fn lock_finished(&mut self) {
//!         self.locked = false;
//!     }
//!
//!     fn lock_configure(&mut self, _: (), _: Size) {}
//! }
//!
//! stilra_wlclient::delegate_core!(App);
//! stilra_wlclient::delegate_registry!(App);
//! stilra_wlclient::delegate_session_lock!(App);
//! ```

use wayland_client::{
    Connection, Dispatch, QueueHandle,
    protocol::{wl_compositor::WlCompositor, wl_output::WlOutput, wl_surface::WlSurface},
};

pub use wayland_protocols::ext::session_lock::v1::client::{
    ext_session_lock_manager_v1::ExtSessionLockManagerV1,
    ext_session_lock_surface_v1::ExtSessionLockSurfaceV1, ext_session_lock_v1::ExtSessionLockV1,
};

use wayland_protocols::ext::session_lock::v1::client::{
    ext_session_lock_manager_v1, ext_session_lock_surface_v1, ext_session_lock_v1,
};

use crate::Size;

#[doc(hidden)]
pub struct LockSurfaceData<K>(K);

/// What the app does when the compositor answers the lock request.
pub trait LockHandler: Sized + 'static {
    /// Names the app's lock surfaces.
    type Key: Copy + Send + Sync + 'static;

    /// The screen shows no client content: the session is locked.
    fn lock_locked(&mut self);

    /// The compositor refused or ended the lock; drop the surfaces.
    fn lock_finished(&mut self);

    /// A lock surface must be drawn at `size` (logical pixels) and committed.
    fn lock_configure(&mut self, key: Self::Key, size: Size);
}

/// A requested lock; dropping it without [`unlock`](Self::unlock) leaves the session locked.
pub struct SessionLock {
    object: ExtSessionLockV1,
}

impl SessionLock {
    /// Asks the compositor to lock the session.
    pub fn request<D>(manager: &ExtSessionLockManagerV1, queue: &QueueHandle<D>) -> Self
    where
        D: Dispatch<ExtSessionLockV1, ()> + 'static,
    {
        Self {
            object: manager.lock(queue, ()),
        }
    }

    /// Gives `output` a lock surface; the compositor configures it next.
    pub fn surface<D>(
        &self,
        compositor: &WlCompositor,
        output: &WlOutput,
        queue: &QueueHandle<D>,
        key: D::Key,
    ) -> LockSurface
    where
        D: LockHandler
            + Dispatch<WlSurface, ()>
            + Dispatch<ExtSessionLockSurfaceV1, LockSurfaceData<D::Key>>,
    {
        let surface = compositor.create_surface(queue, ());
        let role = self
            .object
            .get_lock_surface(&surface, output, queue, LockSurfaceData(key));

        LockSurface { surface, role }
    }

    /// Ends the lock: the compositor shows the session again.
    ///
    /// Send it only after `lock_locked`, and flush the connection before exiting.
    pub fn unlock(self) {
        self.object.unlock_and_destroy();
    }
}

/// One output's lock surface.
pub struct LockSurface {
    surface: WlSurface,
    role: ExtSessionLockSurfaceV1,
}

impl LockSurface {
    pub fn surface(&self) -> &WlSurface {
        &self.surface
    }
}

impl Drop for LockSurface {
    fn drop(&mut self) {
        self.role.destroy();
        self.surface.destroy();
    }
}

impl<D> Dispatch<ExtSessionLockManagerV1, (), D> for SessionLock
where
    D: Dispatch<ExtSessionLockManagerV1, ()>,
{
    fn event(
        _: &mut D,
        _: &ExtSessionLockManagerV1,
        _: ext_session_lock_manager_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<D>,
    ) {
    }
}

impl<D> Dispatch<ExtSessionLockV1, (), D> for SessionLock
where
    D: Dispatch<ExtSessionLockV1, ()> + LockHandler,
{
    fn event(
        state: &mut D,
        _: &ExtSessionLockV1,
        event: ext_session_lock_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<D>,
    ) {
        match event {
            ext_session_lock_v1::Event::Locked => state.lock_locked(),
            ext_session_lock_v1::Event::Finished => state.lock_finished(),
            _ => {}
        }
    }
}

impl<D> Dispatch<ExtSessionLockSurfaceV1, LockSurfaceData<D::Key>, D> for SessionLock
where
    D: Dispatch<ExtSessionLockSurfaceV1, LockSurfaceData<D::Key>> + LockHandler,
{
    fn event(
        state: &mut D,
        role: &ExtSessionLockSurfaceV1,
        event: ext_session_lock_surface_v1::Event,
        data: &LockSurfaceData<D::Key>,
        _: &Connection,
        _: &QueueHandle<D>,
    ) {
        if let ext_session_lock_surface_v1::Event::Configure {
            serial,
            width,
            height,
        } = event
        {
            role.ack_configure(serial);
            state.lock_configure(data.0, Size::new(width, height));
        }
    }
}
