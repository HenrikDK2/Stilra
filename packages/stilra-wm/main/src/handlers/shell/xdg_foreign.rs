//! Lives in `wm_shell_proto::xdg_foreign`.

#[cfg(feature = "unit-tests")]
use wayland_protocols::xdg::foreign::zv2::server::zxdg_imported_v2 as imported;
pub(crate) use wm_shell_proto::xdg_foreign::*;

#[cfg(feature = "unit-tests")]
mod test_client;
#[cfg(feature = "unit-tests")]
mod tests;
