//! `WlBuffer` import path using `udmabuf`, `PoolCache`, and `Canvas`.
use super::{Imports, Slot, failed};
use crate::render::gpu::shm_holds::failure::wrap_cause;
use crate::render::gpu::shm_holds::miss::Miss;
use crate::render::gpu::shm_import::ShmImport;
use std::os::fd::AsFd;
use stilra_sys_dmabuf::shm_dmabuf;
use stilra_sys_dmabuf::shm_route::{Cause, Step};
use stilra_sys_vulkan::vk::{Canvas, ShmSource};
use wayland_server::Resource;
use wayland_server::protocol::wl_buffer::WlBuffer;

impl Imports<ShmSource> {
    /// The import of shm buffer `resource`, whose commit is applying: made on the
    /// buffer's second commit. None when the buffer is refused, seen for the first
    /// time, or its client is at a limit.
    pub(in crate::render::gpu::shm_holds) fn source(
        &mut self,
        import: &ShmImport,
        canvas: &Canvas,
        resource: &WlBuffer,
        now: u64,
    ) -> Option<(ShmSource, usize)> {
        let answer = self.import(import, canvas, resource, now);
        self.miss = answer.as_ref().err().copied();

        answer.ok()
    }

    fn import(
        &mut self,
        import: &ShmImport,
        canvas: &Canvas,
        resource: &WlBuffer,
        now: u64,
    ) -> Result<(ShmSource, usize), Miss> {
        let ShmImport::Udmabuf(device) = import else {
            return Err(self.refused(Cause::new(Step::CopyRoute, 0)));
        };

        let key = resource.id();
        if let Some(cached) = self.cached_slot(&key, now) {
            return cached;
        }

        let candidate = Self::candidate(resource);
        let buffer = candidate.as_ref().map(|(buffer, ..)| *buffer);
        if let Some(buffer) = buffer
            && let Some(cause) = self.pools.get(&buffer.file)
        {
            self.slots.insert(key, Slot::Refused(cause));
            return Err(self.refused(cause));
        }

        let keyed = candidate.map(|(_, layout, client)| (layout, client));
        let mut pool_refused = None;

        failed::name(buffer, canvas);
        let result = self.import_with(key, keyed, now, |layout, limit| {
            let buffer = buffer.ok_or((false, Cause::NONE))?;

            shm_dmabuf::wrap_image(device, buffer.file.as_fd(), layout, limit)
                .map_err(|error| {
                    let cause = wrap_cause(&error);
                    if shm_dmabuf::ineligible(&error) {
                        pool_refused = Some((buffer.file.clone(), cause));
                    }
                    (shm_dmabuf::unwritten(&error), cause)
                })
                .and_then(|range| {
                    let source = canvas
                        .import_shm_step(range.dmabuf.as_fd(), range.len)
                        .map_err(|failure| (false, failure.cause))?;

                    Ok((source, range.offset as usize, range.len))
                })
        });

        if let Some((file, cause)) = pool_refused {
            self.pools.refuse(&file, cause);
        }

        result
    }
}
