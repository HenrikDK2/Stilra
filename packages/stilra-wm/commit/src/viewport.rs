//! What `wp_viewporter` and `wp_fractional_scale_v1` ask of a surface: source crop, destination
//! size and preferred scale. `wm_output::scale::surface` turns it into a placement.

use wayland_server::Resource;
use wm_output::scale::surface::WHOLE_BUFFER;
use wm_state::Surface;

pub use wm_commit_model::viewport::Swapped;

/// `Surface` operations of this module.
pub trait ViewportSurfaceOps {
    /// Resolve viewport damage against the buffer and geometry of this commit.
    fn commit_viewport_damage(&mut self);
}

impl ViewportSurfaceOps for Surface {
    fn commit_viewport_damage(&mut self) {
        let geometry = self.scaling.pending;
        let damage = self.scaling.viewport_damage.take();
        self.trace.viewport_damage = None;
        let changed = geometry != self.scaling.current;

        if let Some(damage) = damage {
            let raw = damage;
            let cached = self.sub.as_ref().map(|sub| &sub.buffer);
            let buffer = self.staged.buffer.or_cached(cached).as_set();

            let size = match buffer {
                Some(buffer) => buffer
                    .data::<wm_buffer::shm::Buffer>()
                    .map(|buffer| (buffer.w, buffer.h))
                    .or_else(|| {
                        buffer
                            .data::<wm_buffer::dmabuf::Image>()
                            .map(|image| (image.width, image.height))
                    }),
                None => Some(
                    self.scaling
                        .other
                        .as_ref()
                        .map_or((self.image.w, self.image.h), |image| {
                            (image.width, image.height)
                        }),
                ),
            };

            let before = u64::from(raw.w.max(0) as u32) * u64::from(raw.h.max(0) as u32);

            if !changed
                && let Some(damage) = size.and_then(|size| geometry.viewport_damage(damage, size))
            {
                self.trace.viewport_damage = Some((before, damage));
                self.damage.add(damage);
                return;
            }

            // Why the whole buffer is uploaded instead of the mapped damage.
            let reason = if changed {
                1
            } else if size.is_none() {
                2
            } else {
                3
            };

            wm_ops_base::profile::surfaces::viewport_fallback(self.id, reason, before);
        } else if !changed || self.damage.is_empty() {
            return;
        }

        self.damage.add(WHOLE_BUFFER);
    }
}
