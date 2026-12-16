//! Window lists that need the direct-capture consent.

use wayland_protocols::ext::foreign_toplevel_list::v1::server as foreign;
use wayland_protocols_wlr::foreign_toplevel::v1::server as wlr;
use wayland_server::Resource;

/// A toplevel list global resource.
pub(crate) type ExtList = foreign::ext_foreign_toplevel_list_v1::ExtForeignToplevelListV1;

/// A `zwlr_foreign_toplevel_manager_v1` resource.
pub(crate) type WlrList = wlr::zwlr_foreign_toplevel_manager_v1::ZwlrForeignToplevelManagerV1;

/// A window list of either protocol; both reveal titles and need the same consent.
#[derive(Clone, PartialEq, Eq)]
pub(crate) enum List {
    Ext(ExtList),
    Wlr(WlrList),
}

impl List {
    pub(super) fn is_alive(&self) -> bool {
        match self {
            Self::Ext(list) => list.is_alive(),
            Self::Wlr(list) => list.is_alive(),
        }
    }
}
