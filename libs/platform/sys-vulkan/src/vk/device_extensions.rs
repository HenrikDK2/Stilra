//! Device extension list for `Device::open`.
use super::device_selection::{HOST_IMPORT, REQUIRED, SCANOUT_EXTENSIONS, SelectedDevice};

/// Device extension names `Device::open` enables for `selected`.
pub(super) fn enabled(selected: &SelectedDevice, calibrated: bool) -> Vec<*const i8> {
    let mut extensions = REQUIRED.map(|name| name.as_ptr()).to_vec();

    if selected.modifiers {
        extensions.extend(SCANOUT_EXTENSIONS.map(|name| name.as_ptr()));
    }

    if selected.host_import {
        extensions.push(HOST_IMPORT.as_ptr());
    }

    if calibrated {
        extensions.push(super::timestamps::CALIBRATED.as_ptr());
    }

    extensions
}
