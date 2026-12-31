//! Panel screen rendering, damage calculation, popup lifecycle, drawer state, and per-screen
//! rail/tray/ZeroTier integration.
#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

pub mod calendar;
pub mod damage;
pub mod dashboard_paint;
pub mod details;
pub mod drawer;
pub mod icon_idle;
pub mod live_rail;
pub mod popup;
pub mod scale;
pub mod screen;
pub mod screen_rail;

pub use popup::{Popup, PopupShell, PopupSources};
pub use scale::ScaleTarget;
pub use screen::{Screen, ScreenScene};

use stilra_share_protocol::client::{
    wm_share_pool_v1::WmSharePoolV1, wm_share_session_v1::WmShareSessionV1,
};
use stilra_wlclient::ScaleHandler;
use wayland_client::{
    Dispatch,
    protocol::{
        wl_buffer::WlBuffer, wl_callback::WlCallback, wl_region::WlRegion, wl_shm_pool::WlShmPool,
        wl_surface::WlSurface,
    },
};
use wayland_protocols::{
    wp::{
        fractional_scale::v1::client::wp_fractional_scale_v1::WpFractionalScaleV1,
        viewporter::client::wp_viewport::WpViewport,
    },
    xdg::shell::client::{
        xdg_popup::XdgPopup, xdg_positioner::XdgPositioner, xdg_surface::XdgSurface,
    },
};

/// A measured commit and the drawer edge it painted, if any.
pub struct MeasuredFrame(pub Option<i32>, pub Option<bool>);

/// Frame callback for a painted popup.
pub struct PopupFrame(pub Option<(i32, bool)>);

impl MeasuredFrame {
    pub fn new(edge: Option<i32>, screen: &Screen) -> Self {
        let dashboard = match screen.drawer {
            None => Some(false),
            Some(crate::drawer::View::Dashboard)
                if !screen.section_closing
                    && !screen.section_motion.moving()
                    && screen.drawer_layout().glass.height > 0 =>
            {
                Some(true)
            }
            _ => None,
        };
        Self(edge, dashboard)
    }
}

/// Static Wayland queue capability trait implemented automatically by the panel's `State`.
pub trait PanelQueue:
    ScaleHandler<Key = ScaleTarget>
    + Dispatch<WlSurface, ()>
    + Dispatch<WlBuffer, std::sync::Arc<stilra_wlclient::BufferData>>
    + Dispatch<WlShmPool, ()>
    + Dispatch<WlRegion, ()>
    + Dispatch<WlCallback, stilra_wlclient::FrameTicket>
    + Dispatch<WlCallback, MeasuredFrame>
    + Dispatch<WlCallback, PopupFrame>
    + Dispatch<
        wayland_protocols::ext::background_effect::v1::client::ext_background_effect_surface_v1::ExtBackgroundEffectSurfaceV1,
        (),
    >
    + Dispatch<WpViewport, ()>
    + Dispatch<WpFractionalScaleV1, stilra_wlclient::scale::ScaleData<ScaleTarget>>
    + Dispatch<XdgPositioner, ()>
    + Dispatch<XdgSurface, u32>
    + Dispatch<XdgPopup, u32>
    + Dispatch<WmShareSessionV1, u32>
    + Dispatch<WmSharePoolV1, u32>
    + 'static
{
}

impl<S> PanelQueue for S where
    S: ScaleHandler<Key = ScaleTarget>
        + Dispatch<WlSurface, ()>
        + Dispatch<WlBuffer, std::sync::Arc<stilra_wlclient::BufferData>>
        + Dispatch<WlShmPool, ()>
        + Dispatch<WlRegion, ()>
        + Dispatch<WlCallback, stilra_wlclient::FrameTicket>
        + Dispatch<WlCallback, MeasuredFrame>
        + Dispatch<WlCallback, PopupFrame>
        + Dispatch<
            wayland_protocols::ext::background_effect::v1::client::ext_background_effect_surface_v1::ExtBackgroundEffectSurfaceV1,
            (),
        >
        + Dispatch<WpViewport, ()>
        + Dispatch<WpFractionalScaleV1, stilra_wlclient::scale::ScaleData<ScaleTarget>>
        + Dispatch<XdgPositioner, ()>
        + Dispatch<XdgSurface, u32>
        + Dispatch<XdgPopup, u32>
        + Dispatch<WmShareSessionV1, u32>
        + Dispatch<WmSharePoolV1, u32>
        + 'static
{
}
