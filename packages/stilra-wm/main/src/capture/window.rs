//! Toplevel capture source: one window's surface tree, live while covered or hidden.
//!
//! Damage comes from the tree's commits, not from composed output damage, and the
//! frame is composited from surface pixels after the display frame was handed to
//! the backend. The display indicator is independent of the window copy.
//! Behavior: `docs/usage/capture.md` `# Screen sharing`
//! and `docs/usage/display.md` `# Presentation feedback`.

mod composite;
mod hidden;
mod intake;
#[cfg(feature = "unit-tests")]
pub(in crate::capture) use wm_capture_window::window::ComposeWindow;

mod direct;
pub(crate) use direct::DirectWindowCapture;
#[cfg(feature = "unit-tests")]
pub(in crate::capture) use hidden::HiddenWindowCapture;
pub(crate) use intake::WindowIntake;

#[cfg(feature = "unit-tests")]
pub(crate) use wm_capture_model::window::Window;
