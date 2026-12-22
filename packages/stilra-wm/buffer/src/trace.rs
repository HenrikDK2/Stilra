//! Numeric evidence for shm row copies. No clocks or image reads off capture.
use stilra_sys::{memory::Mapping, scheduling::thread_cpu_ns};
use stilra_trace::profile::{self, Span};

/// One copy or comparison of shm rows, recorded while a profile capture runs.
pub struct Rows {
    span: Span,
    rows: u64,
    cpu: u64,
    flags: u64,
}

impl Rows {
    pub fn begin(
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

    pub fn changed(&mut self, count: usize) {
        self.span.set_arg(1, self.rows << 32 | (count as u64 + 1));
    }

    pub fn backend(&mut self, backend: u64) {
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
