#[cfg(feature = "unit-tests")]
use crate::state::State;
#[cfg(feature = "unit-tests")]
use wayland_protocols::xdg::shell::server::xdg_popup;
#[cfg(feature = "unit-tests")]
use wayland_server::Resource;
#[cfg(feature = "unit-tests")]
use wayland_server::protocol::*;
#[cfg(feature = "unit-tests")]
use wm_core::layout::Rect;
#[cfg(feature = "unit-tests")]
use wm_focus::place::PlaceState as _;
#[cfg(feature = "unit-tests")]
use wm_focus::popup_place::PopupPlaceState as _;
#[cfg(feature = "unit-tests")]
use wm_lifecycle::Data;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_lifecycle::xdg_shell::*;
#[cfg(feature = "unit-tests")]
use wm_shell_model::positioner::Positioner;
#[cfg(feature = "unit-tests")]
use wm_shell_proto::popup::PopupState as _;

#[cfg(feature = "unit-tests")]
mod nesting_tests;
pub(crate) mod popup;
#[cfg(feature = "unit-tests")]
mod role_tests;
#[cfg(feature = "unit-tests")]
mod tests;
