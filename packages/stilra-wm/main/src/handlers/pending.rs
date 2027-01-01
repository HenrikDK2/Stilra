//! Which surface a client request leaves with pending state, for the callback-only
//! commit fast path (`commit/fast.rs`).
//!
//! Every request reaches [`note`] before its handler runs: the `requests!` wrapper calls
//! it, and every hand-written server `Dispatch` impl calls it first. A request on an
//! object bound to a surface marks that surface's pending state dirty, so its next
//! `wl_surface.commit` takes the full apply path. Only `wl_surface.frame` and
//! `wl_surface.commit` leave it clean.
//!
//! Marking is deliberately coarse: every request of a surface-bound object counts,
//! immediate ones included, because a false mark costs one ordinary commit while a
//! missed one would drop client state. Requests on unbound objects that change a
//! surface's pending state through an argument (`wp_presentation.feedback`,
//! `org_kde_kwin_blur_manager.create`/`unset`) mark it in their handler with
//! [`mark`]. The test below keeps both rules complete for new extensions.

use crate::commit::dmabuf;
use crate::handlers::shell::{positioner::Positioner, toplevel::toplevel_surface};
use crate::state::State;
use crate::state::access::AccessState as _;
use crate::user_data::Data;
use stilra_scale::Region;
use stilra_sys_display::drm::syncobj::{SyncDevice, Timeline};
use wayland_protocols::ext::workspace::v1::server::ext_workspace_manager_v1 as ext_manager;
use wayland_protocols::wp::drm_lease::v1::server::wp_drm_lease_device_v1::WpDrmLeaseDeviceV1;
use wayland_protocols::xdg::shell::server::xdg_toplevel::XdgToplevel;
use wayland_server::Resource;
use wayland_server::protocol::wl_surface::{self, WlSurface};
use wayland_server::protocol::{
    wl_data_source::WlDataSource, wl_output::WlOutput, wl_pointer::WlPointer,
};
use wm_buffer::{SolidPixel, dmabuf::Account};

/// Which surface an object's requests leave with pending state, told by its user data.
///
/// [`note`] requires it of every request's user data, so a new data type does not compile
/// until it is classified: here when the type binds a surface, else with `unbound!`.
pub(crate) trait BoundSurface {
    fn bound_surface(&self) -> Option<WlSurface>;
}

impl<T: BoundSurface> BoundSurface for Data<T> {
    #[inline]
    fn bound_surface(&self) -> Option<WlSurface> {
        self.0.bound_surface()
    }
}

impl BoundSurface for WlSurface {
    #[inline]
    fn bound_surface(&self) -> Option<WlSurface> {
        Some(self.clone())
    }
}

impl BoundSurface for (WlSurface, Positioner) {
    #[inline]
    fn bound_surface(&self) -> Option<WlSurface> {
        Some(self.0.clone())
    }
}

/// Objects made for a toplevel, such as its decoration and its dialog.
impl BoundSurface for XdgToplevel {
    #[inline]
    fn bound_surface(&self) -> Option<WlSurface> {
        toplevel_surface(self)
    }
}

unbound!(
    (),
    u32,
    String,
    (ext_manager::ExtWorkspaceManagerV1, usize),
    (dmabuf::Shared, Account),
    std::sync::Mutex<Vec<String>>,
    std::sync::Mutex<Region>,
    Option<std::sync::Arc<Timeline>>,
    Option<WlPointer>,
    SolidPixel,
    SyncDevice,
    WlDataSource,
    WlOutput,
    WpDrmLeaseDeviceV1,
);

/// Marks the surface `object`'s request `opcode` leaves with pending state. `data` is the
/// object's user data.
pub(crate) fn note<I: Resource + 'static, D: BoundSurface>(
    state: &mut State,
    object: &I,
    data: &D,
    opcode: u16,
) {
    if let Some(surface) = target(object, data, opcode) {
        mark(state, &surface);
    }
}

/// Marks `surface`'s pending state dirty: its next commit takes the full apply path.
pub(crate) fn mark(state: &mut State, surface: &WlSurface) {
    if let Some(surface) = state.surface_mut(surface) {
        surface.staged.dirty = true;
    }
}

fn target<I: Resource + 'static, D: BoundSurface>(
    object: &I,
    data: &D,
    opcode: u16,
) -> Option<WlSurface> {
    if let Some(surface) = (object as &dyn std::any::Any).downcast_ref::<WlSurface>() {
        return buffers(opcode).then(|| surface.clone());
    }

    data.bound_surface()
}

/// Whether wl_surface request `opcode` changes state a later commit applies.
fn buffers(opcode: u16) -> bool {
    !matches!(
        opcode,
        wl_surface::REQ_FRAME_OPCODE | wl_surface::REQ_COMMIT_OPCODE
    )
}

#[cfg(feature = "unit-tests")]
mod tests;
