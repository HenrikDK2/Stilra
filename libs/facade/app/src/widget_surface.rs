use std::sync::Arc;

use crate::{
    DamageSurface, Frost, FrostRegion, Size,
    ui::{Brush, Damage, Rect, Widgets},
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
        (damage, widgets): (&mut Damage, Widgets<'_>),
        (frost, region): (&Frost, &mut FrostRegion),
        draw: impl FnMut(&mut Brush),
    ) -> Result<Option<usize>, Error>
    where
        D: Dispatch<WlShmPool, ()>
            + Dispatch<WlBuffer, Arc<BufferData>>
            + Dispatch<WlCallback, FrameTicket>
            + Dispatch<WlRegion, ()>
            + Dispatch<ExtBackgroundEffectSurfaceV1, ()>
            + 'static,
    {
        self.paint_layer(
            target,
            backing,
            (damage, widgets, None),
            (frost, region),
            draw,
        )
    }

    /// Paint a full window, including its uniform backdrop, into dirty bands.
    pub fn paint_window_widgets<D>(
        &mut self,
        target: (&WlSurface, Size),
        backing: (&WlShm, &QueueHandle<D>),
        (damage, widgets, translucent): (&mut Damage, Widgets<'_>, bool),
        (frost, region): (&Frost, &mut FrostRegion),
        draw: impl FnMut(&mut Brush),
    ) -> Result<Option<usize>, Error>
    where
        D: Dispatch<WlShmPool, ()>
            + Dispatch<WlBuffer, Arc<BufferData>>
            + Dispatch<WlCallback, FrameTicket>
            + Dispatch<WlRegion, ()>
            + Dispatch<ExtBackgroundEffectSurfaceV1, ()>
            + 'static,
    {
        self.paint_layer(
            target,
            backing,
            (damage, widgets, Some(translucent)),
            (frost, region),
            draw,
        )
    }

    fn paint_layer<D>(
        &mut self,
        target: (&WlSurface, Size),
        backing: (&WlShm, &QueueHandle<D>),
        (damage, mut widgets, window): (&mut Damage, Widgets<'_>, Option<bool>),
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
        let color = window.map_or(0, |translucent| {
            let full = Rect::new(0, 0, target.1.width as i32, target.1.height as i32);
            widgets.window_color(full, translucent).premultiplied_argb()
        });
        self.paint(target, backing, damage, |pixels, clip| {
            pixels.fill(color);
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
        static SEEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        let _paint = stilra_trace::profile::span!("paint");
        crate::profiling::phase_once("startup:first-paint", &SEEN);
        let scale = self.scale();
        self.paint(target, backing, damage, |pixels, clip| {
            pixels.fill(0);
            widgets.draw(pixels, clip, scale, &mut draw);
        })
    }
}

#[test]
fn window_color_matches_window_paint_and_frost_silhouette() {
    use crate::{
        ui::{Shapes, Text, Theme},
        wl::Scale,
    };

    let mut text = Text::new("Inter", "Noto Sans Mono");
    let mut shapes = Shapes::default();
    let mut theme = Theme::default();
    let full = Rect::new(0, 0, 107, 69);
    let clip = Rect::new(5, 64, 102, 5);
    for alpha in [0, 1, 128, 254, 255] {
        let mut glass = theme.glass;
        glass.alpha = alpha;
        assert!(theme.set("glass", glass));
        for frost in [false, true] {
            theme.frost = frost;
            for (supported, translucent) in
                [(false, false), (false, true), (true, false), (true, true)]
            {
                let mut widgets = Widgets::new(&mut text, &theme, &mut shapes);
                for scale in [Scale::ONE, Scale::from_units(138), Scale::from_integer(2)] {
                    let area = clip.scaled(scale);
                    let mut pixels = vec![0; (area.width * area.height) as usize];
                    widgets.begin_frost(supported);
                    widgets.draw(&mut pixels, clip, scale, |brush| {
                        brush.window_background(full, translucent);
                    });
                    let expected = widgets.frost_shapes().to_vec();
                    widgets.begin_frost(supported);
                    let resolved = widgets.window_color(full, translucent);
                    let active = supported && frost && translucent && alpha < 255;
                    assert_eq!(resolved.alpha, if active { alpha } else { 255 });
                    assert_eq!(expected.len(), usize::from(active));
                    let color = resolved.premultiplied_argb();
                    assert!(pixels.iter().all(|pixel| *pixel == color));
                    assert_eq!(widgets.frost_shapes(), expected);
                }
            }
        }
    }
}
