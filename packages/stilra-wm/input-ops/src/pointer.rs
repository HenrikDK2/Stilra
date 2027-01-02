//! Pointer buttons and motion.

pub mod button;
pub mod motion;

pub(crate) use wm_input_base::input::pointer::{
    PointerEventState, PointerEventStateApi, PointerEventStateLocal,
};
