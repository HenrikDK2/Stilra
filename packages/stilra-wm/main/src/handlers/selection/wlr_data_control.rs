//! `zwlr_data_control_manager_v1` v1: the wlroots spelling of `ext_data_control`, used by
//! wl-clipboard and clipboard managers. Logic shared in `data_control.rs`.
use super::data_control::{ControlDevice, ControlSource, Owner, SourceMimes, control_protocol};
use crate::handlers::selection::primary_selection::PrimaryControlState as _;
use crate::handlers::*;
use crate::state::lifecycle::cleanup::LifecycleCleanupState as _;
use crate::user_data::Data;
use std::sync::Arc;
use wayland_protocols_wlr::data_control::v1::server::{
    zwlr_data_control_device_v1, zwlr_data_control_manager_v1, zwlr_data_control_offer_v1,
    zwlr_data_control_source_v1,
};

use wayland_server::backend::ObjectId;

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, zwlr_data_control_manager_v1::ZwlrDataControlManagerV1, _>(
        2,
        Data(()),
    );
}

control_protocol!(
    zwlr_data_control_manager_v1::ZwlrDataControlManagerV1,
    zwlr_data_control_device_v1::ZwlrDataControlDeviceV1,
    zwlr_data_control_source_v1::ZwlrDataControlSourceV1,
    zwlr_data_control_offer_v1::ZwlrDataControlOfferV1,
    primary since 2
);
