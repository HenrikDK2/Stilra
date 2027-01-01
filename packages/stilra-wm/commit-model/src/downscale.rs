//! Per-surface GPU downscale choice and commit pacing. Planning and painting the
//! downscale stay with the compositor.

/// Least steady VRAM a downscale must save.
pub const MIN_SAVING: usize = 8 << 20;
/// Commits closer together than this count as fast.
pub const FAST_NS: u64 = 66_000_000;
/// Consecutive fast commits that mark a surface busy.
const FAST_RUN: u8 = 3;
/// How long a busy surface keeps the buffer-size texture after its last fast run.
pub const BUSY_NS: u64 = 2_000_000_000;

/// Per-surface downscale choice and commit pacing.
#[derive(Default, Clone, Copy, Debug)]
pub struct Downscale {
    /// The surface's texture is (or becomes at the next upload) a physical
    /// target; meaningful only while the surface is native-scaled.
    pub active: bool,
    /// Original buffer dimensions while the CPU source is a physical snapshot.
    pub snapshot_buffer: Option<(i32, i32)>,
    last_ns: u64,
    fast: u8,
    busy_until_ns: u64,
}

impl Downscale {
    /// Compact only after the commit burst settles.
    /// Bound both the leased source and retained target.
    #[inline]
    pub fn can_park(&self, buffer: (i32, i32), physical: (i32, i32), now: u64) -> bool {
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
    #[inline]
    pub fn busy(&mut self, now: u64) -> bool {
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
#[inline]
pub fn pays(buffer: (i32, i32), physical: (i32, i32)) -> bool {
    let bytes = |(width, height): (i32, i32)| width.max(0) as usize * height.max(0) as usize * 4;
    physical.0 < buffer.0
        && physical.1 < buffer.1
        && bytes(buffer).saturating_sub(bytes(physical)) >= MIN_SAVING
}

/// Buffer texels around damage that one physical pixel's bilinear taps can
/// reach: the pass redraws only pixels whose taps were all uploaded.
#[inline]
pub fn margin(buffer: (i32, i32), physical: (i32, i32)) -> i32 {
    let scale = |buffer: i32, physical: i32| (buffer + physical.max(1) - 1) / physical.max(1);
    scale(buffer.0, physical.0).max(scale(buffer.1, physical.1)) / 2 + 3
}

#[cfg(test)]
mod tests;
