//! Blur behind the rail glass through `ext_background_effect_v1`.
use crate::State;
use wayland_client::{
    Connection, Dispatch, QueueHandle, delegate_noop,
    protocol::{wl_compositor::WlCompositor, wl_surface::WlSurface},
};

use wayland_protocols::ext::background_effect::v1::client::{
    ext_background_effect_manager_v1::{self as manager, Capability, ExtBackgroundEffectManagerV1},
    ext_background_effect_surface_v1::ExtBackgroundEffectSurfaceV1,
};

const RAIL_WIDTH: i32 = 72;
const CORNER_RADIUS: i32 = 20;

delegate_noop!(State: ignore ExtBackgroundEffectSurfaceV1);

/// The compositor's blur support. `epoch` changes whenever it does.
#[derive(Default)]
pub struct Blur {
    pub manager: Option<ExtBackgroundEffectManagerV1>,
    supported: bool,
    epoch: u32,
}

/// A surface's effect object and the state its region was built for.
pub struct Effect {
    object: ExtBackgroundEffectSurfaceV1,
    height: u32,
    epoch: u32,
}

impl Drop for Effect {
    fn drop(&mut self) {
        self.object.destroy();
    }
}

impl Blur {
    /// Brings the surface's blur region in line with the glass.
    /// Returns true when the surface needs a commit to apply it.
    pub fn sync(
        &self,
        effect: &mut Option<Effect>,
        surface: &WlSurface,
        compositor: &WlCompositor,
        height: u32,
        queue: &QueueHandle<State>,
    ) -> bool {
        let Some(manager) = self.manager.as_ref().filter(|_| self.supported) else {
            return effect.take().is_some();
        };

        if effect
            .as_ref()
            .is_some_and(|e| (e.height, e.epoch) == (height, self.epoch))
        {
            return false;
        }

        let current = effect.get_or_insert_with(|| Effect {
            object: manager.get_background_effect(surface, queue, ()),
            height,
            epoch: self.epoch,
        });
        let region = compositor.create_region(queue, ());

        for (x, y, w, h) in glass_rects(height as i32) {
            region.add(x, y, w, h);
        }

        current.object.set_blur_region(Some(&region));
        region.destroy();
        current.height = height;
        current.epoch = self.epoch;

        true
    }
}

/// The rounded glass as rows of equal inset: wl_region has rectangles only.
fn glass_rects(height: i32) -> Vec<(i32, i32, i32, i32)> {
    let radius = CORNER_RADIUS.min(height / 2);
    let inset = |row: i32| {
        let dy = (radius - row) as f32 - 0.5;
        radius - ((radius * radius) as f32 - dy * dy).sqrt().round() as i32
    };

    let mut rects: Vec<(i32, i32, i32, i32)> = Vec::new();

    for row in (0..radius).chain(height - radius..height) {
        let corner_row = if row < radius { row } else { height - 1 - row };
        let x = inset(corner_row);

        match rects.last_mut() {
            Some(last) if last.0 == x && last.1 + last.3 == row => last.3 += 1,
            _ => rects.push((x, row, RAIL_WIDTH - 2 * x, 1)),
        }
    }

    // The middle rows span the full width.
    rects.push((0, radius, RAIL_WIDTH, height - 2 * radius));

    rects
}

impl Dispatch<ExtBackgroundEffectManagerV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ExtBackgroundEffectManagerV1,
        event: manager::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let manager::Event::Capabilities { flags } = event {
            let blur = flags
                .into_result()
                .is_ok_and(|flags| flags.contains(Capability::Blur));

            if state.blur.supported != blur {
                state.blur.supported = blur;
                state.blur.epoch = state.blur.epoch.wrapping_add(1);
            }
        }
    }
}
