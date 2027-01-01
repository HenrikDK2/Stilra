//! Session programs: `wm_session::spawn` resolves, starts and reaps them; wm keeps the
//! screenshot launch, `wm_window::spawn` the portal's client marker and the reap reporting.

pub(crate) use wm_window::screenshot;

pub(crate) use wm_session::spawn::*;
pub(crate) use wm_window::spawn::{PortalPeer, SessionSpawnState};
