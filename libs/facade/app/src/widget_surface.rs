use std::sync::Arc;

use crate::{
    DamageSurface, Frost, FrostRegion, Size,
    ui::{Brush, Damage, Widgets},
    wl::{
        BufferData, Error, FrameTicket,
        wayland_client::{
            Dispatch, QueueHandle,
            protocol::{
                wl_buffer::WlBuffer, wl_callback::WlCallback, wl_shm::WlShm,
                wl_shm_pool::WlShmPool, wl_surface::WlSurface,
            },
        },
    },
};

use stilra_wlclient::wayland_client::protocol::wl_region::WlRegion;
use stilra_wlclient::wayland_protocols::ext::background_effect::v1::client::
    ext_background_effect_surface_v1::ExtBackgroundEffectSurfaceV1;

impl DamageSurface {
    /// Paint a transparent widget popup. Its draw callback declares the same
    /// glass shapes for every dirty band.
    pub fn paint_frosted_widgets<D>(
        &mut self,
        target: (&WlSurface, Size),
        backing: (&WlShm, &QueueHandle<D>),
        (damage, mut widgets): (&mut Damage, Widgets<'_>),
        (frost, region): (&Frost, &mut FrostRegion),
        mut draw: impl FnMut(&mut Brush),
    ) -> Result<Option<usize>, Error>
    where
        D: Dispatch<WlShmPool, ()>
            + Dispatch<WlBuffer, Arc<BufferData>>
            + Dispatch<WlCallback, FrameTicket>
            + Dispatch<WlRegion, ()>
            + Dispatch<ExtBackgroundEffectSurfaceV1, ()>
            + 'static,
    {
        let scale = self.scale();
        let mut staged = false;
        widgets.begin_frost(frost.supported());
        self.paint(target, backing, damage, |pixels, clip| {
            pixels.fill(0);
            widgets.draw(pixels, clip, scale, &mut draw);

            if !staged {
                frost.stage(region, target.0, backing.1, widgets.frost_shapes(), (0, 0));
                staged = true;
            }
        })
    }

    /// Paint themed widgets into the available dirty bands of a transparent surface.
    pub fn paint_widgets<D>(
        &mut self,
        target: (&WlSurface, Size),
        backing: (&WlShm, &QueueHandle<D>),
        damage: &mut Damage,
        mut widgets: Widgets<'_>,
        mut draw: impl FnMut(&mut Brush),
    ) -> Result<Option<usize>, Error>
    where
        D: Dispatch<WlShmPool, ()>
            + Dispatch<WlBuffer, Arc<BufferData>>
            + Dispatch<WlCallback, FrameTicket>
            + 'static,
    {
        let _paint = stilra_trace::profile::span!("paint");
        let scale = self.scale();
        self.paint(target, backing, damage, |pixels, clip| {
            pixels.fill(0);
            widgets.draw(pixels, clip, scale, &mut draw);
        })
    }
}
