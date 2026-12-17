//! What a greeter handoff may copy: the dumb buffer the plane last scanned out,
//! holding a whole, overlay-free picture. Anything less hands off black.
use super::super::{Pixels, Plan, plan::Result};
use super::{Buffer, OwnedFramebuffer};
use crate::backend::kms::handoff::Image;

/// Per buffer: `whole` while its pixels are one complete scene without the cursor
/// sprite or share indicator; `on_plane` while it is the last committed scanout.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(in crate::backend::kms) struct Record {
    whole: bool,
    on_plane: bool,
}

impl Record {
    /// A paint starts: the result is whole only if the pixels left outside its
    /// damage were (`whole`), or the damage covers everything (`covered`).
    pub(super) fn begin(&mut self, covered: bool) -> bool {
        let base = self.whole || covered;
        *self = Self::default();
        base
    }

    pub(super) fn end(&mut self, base: bool, complete: bool, overlays: bool) {
        self.whole = base && complete && !overlays;
    }

    /// A frame was committed: `dumb` when `next` itself went on the plane.
    pub(in crate::backend::kms) fn presented(buffers: &mut [Buffer; 2], next: usize, dumb: bool) {
        for (index, buffer) in buffers.iter_mut().enumerate() {
            let shown = dumb && index == next;
            buffer.neutral.whole &= dumb;
            buffer.neutral.on_plane = shown && buffer.neutral.whole && buffer.damage.is_empty();
        }
    }
}

impl Buffer {
    pub(super) fn covered(&self) -> bool {
        self.damage.iter().any(|r| r == self.bounds)
    }

    /// The pixels of the frame the plane shows, if this buffer may hand them off.
    pub(in crate::backend::kms) fn shown(&mut self) -> Option<Image<'_>> {
        let live = self.live.as_mut()?;
        if !self.neutral.on_plane || !self.damage.is_empty() {
            return None;
        }
        let Pixels::Scanout { map, .. } = &mut live.target else {
            return None;
        };
        Some(Image {
            format: self.format,
            width: self.bounds.w as usize,
            height: self.bounds.h as usize,
            pitch: live.pitch,
            bytes: &*map.bytes_mut(),
        })
    }

    /// A fresh allocation in `format`, never a reused greeter buffer; `fill`
    /// writes every byte, padding and page tail included.
    pub(in crate::backend::kms) fn fresh(
        plan: &Plan,
        format: u32,
        fill: impl FnOnce(&mut [u8], usize) -> bool,
    ) -> Result<OwnedFramebuffer> {
        let mut live = Self::new(plan, format)?.live.take().expect("eager buffer");
        let pitch = live.pitch;
        let Pixels::Scanout { map, .. } = &mut live.target else {
            unreachable!()
        };
        if !fill(map.bytes_mut(), pitch) {
            return Err("neutral frame not written".into());
        }
        Ok(live.fb)
    }

    /// Never reuse a greeter allocation. Clear padding and any page tail too.
    pub(in crate::backend::kms) fn black(plan: &Plan) -> Result<OwnedFramebuffer> {
        Self::fresh(plan, black_format(plan), |bytes, _| {
            bytes.fill(0);
            true
        })
    }
}

fn black_format(plan: &Plan) -> u32 {
    plan.color
        .hdr
        .as_ref()
        .map_or(super::super::plan::FORMAT, |hdr| hdr.format)
}

#[cfg(feature = "unit-tests")]
mod tests {
    use super::Record;

    #[stilra_unit::test]
    fn overlays_and_skipped_copies_end_whole_pictures() {
        let mut record = Record::default();
        let base = record.begin(false);
        assert!(!base, "a partial paint of an unknown buffer is not whole");
        let base = record.begin(true);
        record.end(base, true, false);
        assert!(record.whole);
        let base = record.begin(false);
        record.end(base, true, false);
        assert!(record.whole, "partial damage keeps a whole picture whole");
        for (complete, overlays) in [(false, false), (true, true)] {
            let base = record.begin(false);
            record.end(base, complete, overlays);
            assert!(!record.whole);
            let base = record.begin(false);
            record.end(base, true, false);
            assert!(!record.whole, "only a full repaint makes it whole again");
            let base = record.begin(true);
            record.end(base, true, false);
            assert!(record.whole);
        }
    }
}
