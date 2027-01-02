//! Window behaviour lives in `wm_commit_apply::window` (surfaces) and `wm_window_ops::window`
//! (the compositor).

pub(crate) use wm_commit_apply::window::WindowSurface;
pub(crate) use wm_window_ops::window::WindowState;
