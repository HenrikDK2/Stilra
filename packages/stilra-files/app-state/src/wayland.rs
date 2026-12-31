//! Wayland data-device clipboard and drag-and-drop state.

use files_ops_ui::{ActiveDrag, Hover, Incoming, Press};
use stilra_app::wl::{
    data_transfer::Transfers,
    wayland_client::protocol::{
        wl_data_device::WlDataDevice, wl_data_device_manager::WlDataDeviceManager,
        wl_data_offer::WlDataOffer, wl_data_source::WlDataSource,
    },
};

pub struct WaylandClipboard {
    pub manager: WlDataDeviceManager,
    pub device: WlDataDevice,
    pub transfers: Transfers<Incoming>,
    pub selection: Option<WlDataOffer>,
    pub publishing: bool,
    pub owner: Option<WlDataSource>,
    pub cut: bool,
    pub press: Option<Press>,
    pub drag: Option<ActiveDrag>,
    pub hover: Option<Hover>,
}
