//! Publish toolkit glass silhouettes as surface-local Wayland blur regions.
use crate::{
    ui::{Rect, Shapes},
    wl::{
        Globals,
        wayland_client::{
            Connection, Dispatch, QueueHandle,
            protocol::{wl_compositor::WlCompositor, wl_region::WlRegion, wl_surface::WlSurface},
        },
        wayland_protocols::ext::background_effect::v1::client::{
            ext_background_effect_manager_v1::{Capability, Event, ExtBackgroundEffectManagerV1},
            ext_background_effect_surface_v1::ExtBackgroundEffectSurfaceV1,
        },
    },
};

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

/// Connection-wide background effect support. Bind before the first configure.
/// ```ignore
/// let frost = Frost::bind(&globals, &compositor, &queue);
/// ```
pub struct Frost {
    manager: Option<ExtBackgroundEffectManagerV1>,
    compositor: WlCompositor,
    supported: Arc<AtomicBool>,
}

/// Cached effect for one painted surface.
/// ```ignore
/// frost.paint((&mut effect, surface, &queue), &mut shapes, true, |shapes| {
///     // Paint themed widgets using these shapes.
/// });
/// ```
#[derive(Default)]
pub struct FrostRegion {
    effect: Option<ExtBackgroundEffectSurfaceV1>,
    surface: Option<WlSurface>,
    shapes: Vec<(Rect, i32)>,
    origin: (i32, i32),
}

impl Drop for FrostRegion {
    fn drop(&mut self) {
        if let Some(effect) = self.effect.take() {
            effect.destroy();
        }
    }
}

impl Frost {
    pub fn bind<D>(globals: &Globals, compositor: &WlCompositor, queue: &QueueHandle<D>) -> Self
    where
        D: Dispatch<ExtBackgroundEffectManagerV1, Arc<AtomicBool>> + 'static,
    {
        let supported = Arc::new(AtomicBool::new(false));
        let manager = globals.list().bind(queue, 1..=1, supported.clone()).ok();
        Self {
            manager,
            compositor: compositor.clone(),
            supported,
        }
    }

    /// Wrap a manager a client bound from its own registry, with `supported`
    /// as the proxy's user data.
    pub fn from_manager(
        manager: Option<ExtBackgroundEffectManagerV1>,
        supported: Arc<AtomicBool>,
        compositor: &WlCompositor,
    ) -> Self {
        Self {
            manager,
            compositor: compositor.clone(),
            supported,
        }
    }

    /// Whether the compositor currently advertises background blur.
    pub fn supported(&self) -> bool {
        self.supported.load(Ordering::Relaxed)
    }

    /// Paint themed widgets and update the effect on a complete redraw.
    /// Partial redraws keep the surface's existing glass silhouette.
    pub fn paint<D, T>(
        &self,
        (current, surface, queue): (&mut FrostRegion, &WlSurface, &QueueHandle<D>),
        shapes: &mut Shapes,
        complete: bool,
        draw: impl FnOnce(&mut Shapes) -> T,
    ) -> T
    where
        D: Dispatch<ExtBackgroundEffectSurfaceV1, ()> + Dispatch<WlRegion, ()> + 'static,
    {
        shapes.begin_frost(self.supported());
        let result = draw(shapes);

        if complete {
            self.stage(current, surface, queue, shapes.frost_shapes(), (0, 0));
        }

        result
    }

    /// Stage changed geometry before the caller's normal buffer commit.
    pub(crate) fn stage<D>(
        &self,
        current: &mut FrostRegion,
        surface: &WlSurface,
        queue: &QueueHandle<D>,
        shapes: &[(Rect, i32)],
        origin: (i32, i32),
    ) where
        D: Dispatch<ExtBackgroundEffectSurfaceV1, ()> + Dispatch<WlRegion, ()> + 'static,
    {
        if current.surface.as_ref() != Some(surface) {
            *current = FrostRegion::default();
        }

        if current.shapes == shapes && current.origin == origin {
            return;
        }

        if shapes.is_empty() {
            if let Some(effect) = &current.effect {
                effect.set_blur_region(None);
            }
        } else {
            let Some(manager) = self.manager.as_ref() else {
                return;
            };

            let effect = current
                .effect
                .get_or_insert_with(|| manager.get_background_effect(surface, queue, ()));
            let region = self.compositor.create_region(queue, ());

            for &(area, radius) in shapes {
                add_rounded(&region, area.offset(-origin.0, -origin.1), radius);
            }

            effect.set_blur_region(Some(&region));
            region.destroy();
            current.surface = Some(surface.clone());
        }

        current.shapes.clear();
        current.shapes.extend_from_slice(shapes);
        current.origin = origin;
    }
}

fn add_rounded(region: &WlRegion, area: Rect, radius: i32) {
    let radius = radius.clamp(0, area.width.min(area.height) / 2);

    if area.height > 2 * radius {
        region.add(
            area.x,
            area.y + radius,
            area.width,
            area.height - 2 * radius,
        );
    }

    for row in 0..radius {
        let dy = f64::from(radius - row) - 0.5;
        let dx = (f64::from(radius).powi(2) - dy * dy).sqrt();
        let inset = (f64::from(radius) - dx + 0.5).floor() as i32;
        let width = area.width - 2 * inset;

        if width > 0 {
            region.add(area.x + inset, area.y + row, width, 1);
            region.add(area.x + inset, area.bottom() - row - 1, width, 1);
        }
    }
}

impl<D> Dispatch<ExtBackgroundEffectManagerV1, Arc<AtomicBool>, D> for Frost
where
    D: Dispatch<ExtBackgroundEffectManagerV1, Arc<AtomicBool>>,
{
    fn event(
        _: &mut D,
        _: &ExtBackgroundEffectManagerV1,
        event: Event,
        supported: &Arc<AtomicBool>,
        _: &Connection,
        _: &QueueHandle<D>,
    ) {
        if let Event::Capabilities { flags } = event {
            supported.store(
                flags
                    .into_result()
                    .is_ok_and(|flags| flags.contains(Capability::Blur)),
                Ordering::Relaxed,
            );
        }
    }
}

/// Route frost protocol messages through the shared surface implementation.
#[macro_export]
macro_rules! delegate_frost {
    ($app:ty) => {
        $crate::wl::wayland_client::delegate_dispatch!($app:
            [$crate::wl::wayland_protocols::ext::background_effect::v1::client
                ::ext_background_effect_manager_v1::ExtBackgroundEffectManagerV1:
                ::std::sync::Arc<::std::sync::atomic::AtomicBool>] => $crate::Frost);
        $crate::wl::wayland_client::delegate_noop!($app: ignore
            $crate::wl::wayland_protocols::ext::background_effect::v1::client
                ::ext_background_effect_surface_v1::ExtBackgroundEffectSurfaceV1);
    };
}
