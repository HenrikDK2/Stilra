//! GPU downscaling of native-scaled surfaces (`vk::Downscale`).
//!
//! A native-scaled surface normally keeps a buffer-size texture that the scene
//! samples at physical size. Downscaling keeps a physical-size target instead
//! and resamples each commit's damage into it. That pays only for large
//! savings and surfaces that commit rarely: each commit costs a resampling
//! pass and a transient source texture as large as its damage, so surfaces
//! committing every frame (games, video) and newly mapped surfaces keep the
//! buffer-size texture.
use crate::scale::surface::Placement;
use crate::state::{State, Surface};
use wm_core::layout::Rect;

/// Least steady VRAM a downscale must save.
const MIN_SAVING: usize = 8 << 20;
/// Commits closer together than this count as fast.
const FAST_NS: u64 = 66_000_000;
/// Consecutive fast commits that mark a surface busy.
const FAST_RUN: u8 = 3;
/// How long a busy surface keeps the buffer-size texture after its last fast run.
const BUSY_NS: u64 = 2_000_000_000;

/// Per-surface downscale choice and commit pacing.
#[derive(Default, Clone, Copy, Debug)]
pub struct Downscale {
    /// The surface's texture is (or becomes at the next upload) a physical
    /// target; meaningful only while the surface is native-scaled.
    pub active: bool,
    /// Original buffer dimensions while the CPU source is a physical snapshot.
    pub(crate) snapshot_buffer: Option<(i32, i32)>,
    last_ns: u64,
    fast: u8,
    busy_until_ns: u64,
}

impl Downscale {
    /// Compact only after the commit burst settles.
    /// Bound both the leased source and retained target.
    fn can_park(&self, buffer: (i32, i32), physical: (i32, i32), now: u64) -> bool {
        let fits = |(w, h): (i32, i32), mib: i64| {
            w > 0 && h > 0 && i64::from(w) * i64::from(h) <= mib << 18
        };
        now >= self.busy_until_ns
            && fits(buffer, 48)
            && fits(physical, 16)
            && pays(buffer, physical)
    }

    /// Records a commit at `now`; true while commits come too fast. Hysteresis:
    /// one fast run keeps the surface busy for `BUSY_NS`. A new surface starts
    /// busy: mapping bursts commits, and a downscale pays only once it settles.
    fn busy(&mut self, now: u64) -> bool {
        if self.last_ns == 0 {
            self.busy_until_ns = now + BUSY_NS;
        }
        let fast = self.last_ns != 0 && now.saturating_sub(self.last_ns) < FAST_NS;
        self.last_ns = now;
        self.fast = if fast { self.fast.saturating_add(1) } else { 0 };
        if self.fast >= FAST_RUN {
            self.busy_until_ns = now + BUSY_NS;
        }
        now < self.busy_until_ns
    }
}

/// Whether downscaling `buffer` to `physical` saves enough VRAM.
fn pays(buffer: (i32, i32), physical: (i32, i32)) -> bool {
    let bytes = |(width, height): (i32, i32)| width.max(0) as usize * height.max(0) as usize * 4;
    physical.0 < buffer.0
        && physical.1 < buffer.1
        && bytes(buffer).saturating_sub(bytes(physical)) >= MIN_SAVING
}

/// Buffer texels around damage that one physical pixel's bilinear taps can
/// reach: the pass redraws only pixels whose taps were all uploaded.
pub(crate) fn margin(buffer: (i32, i32), physical: (i32, i32)) -> i32 {
    let scale = |buffer: i32, physical: i32| (buffer + physical.max(1) - 1) / physical.max(1);
    scale(buffer.0, physical.0).max(scale(buffer.1, physical.1)) / 2 + 3
}

impl Surface {
    /// Whether the texture is a downscale target of the native-scaled image.
    pub(crate) fn downscaled(&self) -> bool {
        self.scaling.downscale.active && self.native_scaled_image().is_some()
    }

    /// Grows this commit's damage by the downscale margin.
    pub(crate) fn widen_downscale_damage(&mut self, bounds: Rect) {
        let Some(placement) = self.scaling.placement else {
            return;
        };
        let margin = margin((bounds.w, bounds.h), placement.physical);
        self.damage
            .project(|rect| rect.inset_by(-margin).clip(bounds));
    }
}

fn enabled() -> bool {
    // opt-switch: owner=lead since=2026-12-16
    stilra_sys::opt!("wm-downscale-scaled")
}

impl State {
    /// A complete native image that permits texture-only or compact snapshot storage.
    pub(crate) fn can_park_downscaled(&self, surface: &Surface, now: u64) -> bool {
        let (Some(image), Some(placement)) =
            (surface.native_scaled_image(), surface.scaling.placement)
        else {
            return false;
        };
        let buffer = (image.width, image.height);
        surface
            .scaling
            .downscale
            .can_park(buffer, placement.physical, now)
            // Never put this optional transfer on a wake-up input event,
            // workspace transition or login animation. No follow-up is armed.
            && !self.session.greeter
            && !self.session.lock.locked()
            && !self.session.idle.recent_input(now, 500_000_000)
            && !self.render.anim.active()
            && !self.render.anim.moving()
            && (surface.image.w, surface.image.h) == placement.physical
            && surface.scaling.downscale.snapshot_buffer.is_none()
            && !surface.scaling.resample
            && !placement.fractional()
            && placement.transform.is_normal()
            && placement.crop == (0, 0, image.width, image.height)
            && surface.native_pixels_held()
            && self.texture_gate_with_upload(surface, true) == 0
            && enabled()
    }

    /// Whether a commit placing `buffer` per `placement` should downscale on the GPU.
    fn wants_downscale(&mut self, index: usize, buffer: (i32, i32), placement: Placement) -> bool {
        let now = stilra_sys::time::monotonic_ns();
        let surface = &mut self.surfaces[index];
        let busy = surface.scaling.downscale.busy(now);
        let scaled = enabled()
            && surface.scaling.downscale.snapshot_buffer.is_none()
            && !busy
            && !placement.fractional()
            && !surface.captured
            && pays(buffer, placement.physical);
        if scaled {
            stilra_sys::opt_active!("wm-downscale-scaled");
        }
        scaled
    }

    /// Before importing a buffer: keeps, enters or leaves downscaling. A kept
    /// downscale uploads its damage with the margin; a changed placement
    /// rebuilds the target from the whole buffer. Leaving drops a textured-only
    /// image: the attached buffer is imported whole.
    pub(super) fn plan_downscale(
        &mut self,
        index: usize,
        buffer: (i32, i32),
        placement: Option<Placement>,
        changed: bool,
    ) {
        let want =
            placement.is_some_and(|placement| self.wants_downscale(index, buffer, placement));
        let surface = &mut self.surfaces[index];
        let was = surface.downscaled();
        surface.scaling.downscale.active = want;

        if !was {
            return;
        }
        let bounds = Rect::new(0, 0, buffer.0, buffer.1);
        if want && changed {
            surface.damage.add(bounds);
        } else if want {
            surface.widen_downscale_damage(bounds);
        } else if surface.image.upload.lazy {
            self.lose_downscale(index);
        }
    }

    /// The physical target cannot give back the buffer-size image: forget the
    /// texture and import the next buffer whole.
    pub(crate) fn lose_downscale(&mut self, index: usize) {
        self.drop_lazy(index);
        let surface = &mut self.surfaces[index];
        surface.image.upload.lost = true;
        surface.scaling.downscale.active = false;
    }
}

#[cfg(feature = "unit-tests")]
mod tests;
