//! Numeric evidence for SHM and scale work. No clocks or image reads off capture.
use crate::{scale::surface::Placement, state::Surface};
use stilra_sys::{memory::Mapping, scheduling::thread_cpu_ns};
use stilra_trace::profile::{self, Span};

pub(crate) struct Rows {
    span: Span,
    rows: u64,
    cpu: u64,
    flags: u64,
}

impl Rows {
    pub(crate) fn begin(
        map: &Mapping,
        row: usize,
        stride: usize,
        rows: usize,
        backend: u64,
    ) -> Option<Self> {
        let mut flags = backend;
        let span = profile::span!("shm-rows", {
            flags |= u64::from(map.recently_read()) << 8;
            [
                (row as u64) << 32 | stride as u64,
                (rows as u64) << 32,
                flags,
                0,
            ]
        })?;
        let cpu = if row.saturating_mul(rows) >= 64 * 1024 {
            thread_cpu_ns()
        } else {
            0
        };
        Some(Self {
            span,
            rows: rows as u64,
            cpu,
            flags,
        })
    }

    pub(crate) fn changed(&mut self, count: usize) {
        self.span.set_arg(1, self.rows << 32 | (count as u64 + 1));
    }

    pub(crate) fn backend(&mut self, backend: u64) {
        self.flags = (self.flags & !255) | backend;
        self.span.set_arg(2, self.flags);
    }
}

impl Drop for Rows {
    fn drop(&mut self) {
        if self.cpu != 0
            && let Some(delta) = thread_cpu_ns().checked_sub(self.cpu)
        {
            self.span.set_arg(3, delta + 1);
        }
    }
}

pub(crate) fn scaling(
    surface: &Surface,
    placement: Placement,
    route: u64,
    size: (i32, i32),
) -> Option<Span> {
    profile::span!("scale-path", {
        use wayland_server::Resource;
        let size = if route == 3 {
            surface
                .dma
                .current
                .as_ref()
                .and_then(|b| b.data::<crate::handlers::linux_dmabuf::Image>())
                .map_or((0, 0), |image| (image.width, image.height))
        } else {
            size
        };
        let (x, y, w, h) = placement.crop;
        let flags = route
            | u64::from(placement.transform.0) << 4
            | u64::from(surface.image.alpha) << 8
            | u64::from(surface.image.ten_bit) << 9;
        let damage = surface
            .damage
            .iter()
            .map(|r| (r.w.max(0) as u64) * (r.h.max(0) as u64))
            .sum::<u64>();
        [
            surface.id.into(),
            pack_pair(size) << 32 | pack_pair(placement.physical),
            pack_pair((x, y)) << 32 | pack_pair((w, h)),
            flags << 48 | damage.min((1 << 48) - 1),
        ]
    })
}

fn pack_pair((w, h): (i32, i32)) -> u64 {
    (u64::from(w.clamp(0, i32::from(u16::MAX)) as u16) << 16)
        | u64::from(h.clamp(0, i32::from(u16::MAX)) as u16)
}

#[cfg(test)]
mod tests {
    use super::pack_pair;

    #[test]
    fn pack_pair_clamps_negative_values_without_corrupting_upper_bits() {
        assert_eq!(pack_pair((1920, -1)), 1920u64 << 16);
        assert_eq!(pack_pair((-5, 1080)), 1080);
        assert_eq!(
            pack_pair((100, 200)) << 32 | pack_pair((-1, -2)),
            (100u64 << 48) | (200u64 << 32)
        );
    }
}
