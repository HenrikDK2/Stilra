#[cfg(feature = "unit-tests")]
use crate::state::State;
#[cfg(feature = "unit-tests")]
use wayland_protocols::ext::session_lock::v1::server::ext_session_lock_v1 as lock;
#[cfg(feature = "unit-tests")]
use wayland_server::DisplayHandle;
#[cfg(feature = "unit-tests")]
use wm_lifecycle::Data;
pub(crate) use wm_lifecycle::session_lock::*;
#[cfg(feature = "unit-tests")]
use wm_links::contracts::SessionLockPresentedState as _;
#[cfg(feature = "unit-tests")]
use wm_render::animation::session::AnimationSessionState as _;

#[cfg(feature = "unit-tests")]
mod isolation_tests;
#[cfg(feature = "unit-tests")]
mod key_privacy;
#[cfg(feature = "unit-tests")]
mod powered_off_tests;
pub(crate) mod presented;
#[cfg(feature = "unit-tests")]
mod presented_tests;
#[cfg(feature = "unit-tests")]
mod recovery_tests;
