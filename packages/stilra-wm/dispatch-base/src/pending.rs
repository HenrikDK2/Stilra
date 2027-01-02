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

use crate::State;
use stilra_scale::Region;
use stilra_sys_display::drm::syncobj::{SyncDevice, Timeline};
use wayland_protocols::{
    ext::workspace::v1::server::ext_workspace_manager_v1 as ext_manager,
    wp::drm_lease::v1::server::wp_drm_lease_device_v1::WpDrmLeaseDeviceV1,
};
use wayland_server::{
    Resource,
    protocol::{
        wl_data_source::WlDataSource,
        wl_output::WlOutput,
        wl_pointer::WlPointer,
        wl_surface::{self, WlSurface},
    },
};
use wm_buffer::dmabuf::Account;
use wm_commit_model::feedback::Shared;
use wm_shell_model::positioner::Positioner;

/// Which surface an object's requests leave with pending state, told by its user data.
///
/// [`note`] requires it of every request's user data, so a new data type does not compile
/// until it is classified: by its own impl when the type binds a surface, else with `unbound!`.
/// `Tag` is the dispatching crate's own `Data<()>`, so the orphan rule lets that
/// crate classify foreign types such as a `Mutex` of its own record.
pub trait BoundSurface<Tag> {
    fn bound_surface(&self) -> Option<WlSurface>;
}

impl<Tag> BoundSurface<Tag> for WlSurface {
    #[inline]
    fn bound_surface(&self) -> Option<WlSurface> {
        Some(self.clone())
    }
}

impl<Tag> BoundSurface<Tag> for (WlSurface, Positioner) {
    #[inline]
    fn bound_surface(&self) -> Option<WlSurface> {
        Some(self.0.clone())
    }
}

/// Unbound types from other crates, the same for every dispatching crate.
macro_rules! never_bound {
    ($($data:ty),+ $(,)?) => {
        $(impl<Tag> BoundSurface<Tag> for $data {
            #[inline]
            fn bound_surface(&self) -> Option<WlSurface> {
                None
            }
        })+
    };
}

never_bound!(
    (),
    u32,
    String,
    (ext_manager::ExtWorkspaceManagerV1, usize),
    (Shared, Account),
    std::sync::Mutex<Vec<String>>,
    std::sync::Mutex<Region>,
    Option<std::sync::Arc<Timeline>>,
    Option<WlPointer>,
    SyncDevice,
    WlDataSource,
    WlOutput,
    WpDrmLeaseDeviceV1,
);

/// Marks the surface `object`'s request `opcode` leaves with pending state. `data` is the
/// object's user data.
pub fn note<Tag, I: Resource + 'static, D: BoundSurface<Tag>>(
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
pub fn mark(state: &mut State, surface: &WlSurface) {
    if let Some(surface) = state.surface_mut(surface) {
        surface.staged.dirty = true;
    }
}

/// The surface `object`'s request `opcode` leaves with pending state.
pub fn target<Tag, I: Resource + 'static, D: BoundSurface<Tag>>(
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
pub fn buffers(opcode: u16) -> bool {
    !matches!(
        opcode,
        wl_surface::REQ_FRAME_OPCODE | wl_surface::REQ_COMMIT_OPCODE
    )
}
