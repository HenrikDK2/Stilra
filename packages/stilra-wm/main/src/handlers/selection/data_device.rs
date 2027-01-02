//! Lives in `wm_dnd::data_device`.

#[cfg(feature = "unit-tests")]
use crate::handlers::*;
#[cfg(feature = "unit-tests")]
use crate::user_data::Data;
#[cfg(feature = "unit-tests")]
use std::sync::Mutex;
pub(crate) use wm_dnd::data_device::*;
#[cfg(feature = "unit-tests")]
use wm_selection::clipboard::source;
#[cfg(feature = "unit-tests")]
use wm_selection::data_control::focus::ClipboardData as _;
#[cfg(feature = "unit-tests")]
use wm_shell_model::selection::{Owner, Source};

#[cfg(feature = "unit-tests")]
mod native_text_tests;
