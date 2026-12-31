//! The dump's kernel reads as the worker's first job, so the loop thread takes only the gauges.

use std::sync::{Arc, OnceLock};

use wm_profile_memory::{BeforeCopy, ProcessMaps, observe};

use crate::offload::Writer;

/// Kernel observations, set by the dump worker's first job.
pub type Kernel = Arc<OnceLock<(BeforeCopy, ProcessMaps)>>;

/// Run `gauges` here and queue the kernel reads first on `writer`.
pub fn observe_queued<T>(writer: &Writer, gauges: impl FnOnce() -> T) -> (T, Kernel) {
    let kernel = Kernel::default();
    let gauges = gauges();
    let set = Arc::clone(&kernel);
    writer.job(move || {
        let ((), before, maps) = observe(|| ());
        if set.set((before, maps)).is_err() {
            stilra_log::warn!("profile", "kernel observations were already set");
        }
        Ok(())
    });
    (gauges, kernel)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::*;

    #[test]
    fn queued_reads_finish_before_later_writer_jobs() {
        let writer = crate::offload::Writer::start().unwrap();
        let (value, kernel) = observe_queued(&writer, || 3);
        assert_eq!(value, 3);
        let later = std::sync::Arc::clone(&kernel);
        writer.job(move || {
            let (_, maps) = later.get().expect("kernel reads ran first");
            assert!(maps.is_read());
            Ok(())
        });
        writer.finish().unwrap();
    }
}
