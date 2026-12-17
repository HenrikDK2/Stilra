use std::{fs::File, sync::Arc};

use stilra_sys::memory::Mapping;
use stilra_sys_dmabuf::pool::Background;

use super::Buffer;

/// Keep the final reference across dispatch so dropping an abandoned pool can
/// free its pages on the worker, even when destroy precedes a commit.
#[derive(Default)]
pub(crate) struct ShmRetirement {
    staged: Option<(Arc<Mapping>, Arc<File>)>,
    worker: Option<(Background<()>, Arc<()>)>,
}

impl ShmRetirement {
    pub(super) fn stage(&mut self, buffer: &Buffer) {
        const MIN_BYTES: usize = 8 * 1024 * 1024;
        let busy = self
            .worker
            .as_ref()
            .is_some_and(|(_, active)| Arc::strong_count(active) > 1);
        if !busy
            && self.staged.is_none()
            && buffer.stride * buffer.h as usize >= MIN_BYTES
            && Arc::strong_count(&buffer.map) == 1
            && Arc::strong_count(&buffer.file) == 1
        {
            self.staged = Some((buffer.map.clone(), buffer.file.clone()));
        }
    }

    pub(crate) fn submit(&mut self) {
        let Some(backing) = self.staged.take() else {
            return;
        };

        if self.worker.is_none() {
            let Ok(worker) = Background::new("shm-release") else {
                return;
            };

            self.worker = Some((worker, Arc::default()));
        }

        if let Some((worker, active)) = &self.worker {
            // Reclaim has no result to publish. Drain completions when there
            // is more memory to release, without waking an idle compositor.
            worker.finished(&mut Vec::new());
            let active = active.clone();
            worker.spawn(move || {
                drop(backing);
                drop(active);
            });
        }
    }
}
