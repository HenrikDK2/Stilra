//! Idle tracking: one timerfd, re-armed lazily, drives `ext-idle-notify`, the built-in idle
//! policy (dim, lock, screen off, suspend) and output power.
//!
//! Input only sets a flag. The main loop reads the clock once per pass that saw input, so an
//! input event costs no syscall. The timer is never pulled forward or pushed back on input: it
//! fires at its old deadline, re-checks the last input time and re-arms.

pub(crate) mod blank;
pub(crate) use wm_ops_base::idle::logind;
pub(crate) mod screensaver;
pub(crate) use wm_ops_base::idle::veil;

#[cfg(feature = "unit-tests")]
mod evaluate_tests;
#[cfg(feature = "unit-tests")]
mod inhibit_tests;
#[cfg(feature = "unit-tests")]
mod lifecycle_tests;
#[cfg(feature = "unit-tests")]
mod lock_stage_tests;
#[cfg(feature = "unit-tests")]
mod notification_tests;
#[cfg(feature = "unit-tests")]
mod test_client;

pub(crate) use veil::{shade_rgb, shade_xr30};
#[cfg(feature = "unit-tests")]
use wm_seat_model::idle::NANOS_PER_MILLISECOND;
pub(crate) use wm_seat_model::idle::{SUPPLY_TOKEN, TOKEN, Watch};
#[cfg(feature = "unit-tests")]
use wm_session::idle::stage;

pub(crate) use logind::SUSPEND_TOKEN;
