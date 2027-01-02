//! Lives in `wm_shell_proto::activation`; its tests need the whole compositor.

#[cfg(feature = "unit-tests")]
use crate::handlers::selection::dnd_grab::DndGrabState as _;
#[cfg(feature = "unit-tests")]
use crate::handlers::shell::foreign_toplevel::requests::ForeignRequestState as _;
#[cfg(feature = "unit-tests")]
use crate::handlers::*;
pub(crate) use wm_shell_proto::activation::{ActivationState, register};

#[cfg(feature = "unit-tests")]
mod tests;
