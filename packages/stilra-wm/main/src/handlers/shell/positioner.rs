//! xdg_positioner requests; the rules and the math live in `wm_shell_model::positioner`.

use crate::handlers::*;
use std::sync::Mutex;
pub use wm_shell_model::positioner::Positioner;

unbound!(std::sync::Mutex<Positioner>);

requests!(
    xdg_positioner::XdgPositioner,
    Data<Mutex<Positioner>>,
    |_s, obj, req, data, _init| {
        data.lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .apply(obj, req)
    }
);
