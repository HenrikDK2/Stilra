//! `ext_data_control_manager_v1`: clipboard access for unfocused clients over the wl_data_device
//! selection. Logic shared with wlr in `data_control.rs`.
use super::data_control::{ControlDevice, ControlSource, Owner, SourceMimes, control_protocol};
use crate::handlers::selection::primary_selection::PrimaryControlState as _;
use crate::handlers::*;
use crate::state::lifecycle::cleanup::LifecycleCleanupState as _;
use crate::user_data::Data;
use std::sync::Arc;
use wayland_protocols::ext::data_control::v1::server::{
    ext_data_control_device_v1, ext_data_control_manager_v1, ext_data_control_offer_v1,
    ext_data_control_source_v1,
};

use wayland_server::backend::ObjectId;

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, ext_data_control_manager_v1::ExtDataControlManagerV1, _>(
        1,
        Data(()),
    );
}

control_protocol!(
    ext_data_control_manager_v1::ExtDataControlManagerV1,
    ext_data_control_device_v1::ExtDataControlDeviceV1,
    ext_data_control_source_v1::ExtDataControlSourceV1,
    ext_data_control_offer_v1::ExtDataControlOfferV1,
    primary since 1
);
