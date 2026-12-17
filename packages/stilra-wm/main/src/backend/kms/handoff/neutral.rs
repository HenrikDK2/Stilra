//! The neutral frame's pixels: a bounded, row-by-row copy of the shown dumb
//! buffer into a fresh allocation, or black on any doubt.
use super::super::plan::{FORMAT, Result};
use stilra_sys_display::drm::XR30;

/// Above this the copy stops and the handoff falls back to black.
pub(super) const BUDGET_NS: u64 = 20_000_000;
const CHECK_ROWS: usize = 64;

/// The pixels the plane shows, in the source buffer's own layout.
pub(in crate::backend::kms) struct Image<'a> {
    pub format: u32,
    pub width: usize,
    pub height: usize,
    pub pitch: usize,
    pub bytes: &'a [u8],
}

/// Writes a fresh mapping of the given pitch; `false` leaves it unusable.
pub(super) type Fill<'a> = &'a mut dyn FnMut(&mut [u8], usize) -> bool;

pub(super) trait Device {
    type Frame;
    /// The mode's visible size, in pixels.
    fn size(&self) -> (usize, usize);
    fn create(&mut self, format: u32, fill: Fill<'_>) -> Result<Self::Frame>;
    fn black(&mut self) -> Result<Self::Frame>;
}

/// The neutral frame and whether it holds the greeter's picture.
pub(super) fn frame<D: Device>(
    device: &mut D,
    source: Option<Image<'_>>,
    now: impl Fn() -> u64,
) -> Result<(D::Frame, bool)> {
    if let Some(image) = source {
        let start = now();
        let size = device.size();
        let within = || now().saturating_sub(start) < BUDGET_NS;
        let mut fill = |target: &mut [u8], pitch: usize| copy(&image, size, target, pitch, &within);
        let made = device.create(image.format, &mut fill);
        let elapsed_us = now().saturating_sub(start) / 1000;
        match made {
            Ok(frame) => {
                stilra_log::info!("kms", elapsed_us = elapsed_us, "greeter frame copied");
                return Ok((frame, true));
            }
            Err(error) => stilra_log::warn!(
                "kms",
                elapsed_us = elapsed_us,
                "greeter frame not copied ({error}); handing off black"
            ),
        }
    }
    Ok((device.black()?, false))
}

/// Copies whole rows, zeroes row padding and the tail; `false` on any layout
/// mismatch or when `within` reports the budget spent.
pub(super) fn copy(
    image: &Image<'_>,
    (width, height): (usize, usize),
    target: &mut [u8],
    pitch: usize,
    within: &dyn Fn() -> bool,
) -> bool {
    let row = image.width.saturating_mul(4);
    let fits = |stride: usize, len: usize| {
        stride
            .checked_mul(image.height - 1)
            .and_then(|n| n.checked_add(row))
            .is_some_and(|n| n <= len)
    };
    if !matches!(image.format, FORMAT | XR30)
        || (image.width, image.height) != (width, height)
        || width == 0
        || height == 0
        || image.pitch < row
        || pitch < row
        || !fits(image.pitch, image.bytes.len())
        || !fits(pitch, target.len())
    {
        return false;
    }
    for y in 0..height {
        if y % CHECK_ROWS == 0 && !within() {
            return false;
        }
        let from = &image.bytes[y * image.pitch..][..row];
        let to = &mut target[y * pitch..];
        let end = pitch.min(to.len());
        to[..row].copy_from_slice(from);
        to[row..end].fill(0);
    }
    let written = (pitch * height).min(target.len());
    target[written..].fill(0);
    within()
}
