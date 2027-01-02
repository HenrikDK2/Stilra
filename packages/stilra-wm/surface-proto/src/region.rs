//! `wl_region`: the rectangles a client describes for input and opaque areas.

use crate::user_data::Data;
use std::sync::Mutex;
use wayland_server::Resource as _;
use wayland_server::protocol::wl_region;
use wayland_server::{DataInit, New};
use wm_core_api::layout::Rect;
use wm_scene::effects::Region;
use wm_state::State;

pub(crate) type RegionData = Mutex<Region>;

requests!(
    wl_region::WlRegion,
    Data<RegionData>,
    |_s, _obj, req, data, _init| {
        match req {
            wl_region::Request::Add {
                x,
                y,
                width,
                height,
            } => data
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .add(Rect::new(x, y, width, height)),
            wl_region::Request::Subtract {
                x,
                y,
                width,
                height,
            } => data
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .subtract(Rect::new(x, y, width, height)),
            _ => {}
        }
    }
);

/// Initializes the object of `wl_compositor.create_region`.
pub fn create(init: &mut DataInit<'_, State>, id: New<wl_region::WlRegion>) {
    init.init(id, Data(RegionData::default()));
}

/// The rectangles added to `region` so far.
#[inline]
pub fn of(region: &wl_region::WlRegion) -> Option<Region> {
    region.data::<Data<RegionData>>().map(|data| {
        data.lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    })
}
