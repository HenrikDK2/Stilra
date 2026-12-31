//! Command buffer recording, queue submission with sync_file fences, and teardown.
use super::*;
use crate::result::export_sync_file;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

/// Wait stage for the producer fence. ALL_COMMANDS includes the queue family
/// ownership acquire barrier.
pub const PRODUCER_FENCE_WAIT_STAGE: u32 = VK_PIPELINE_STAGE_ALL_COMMANDS_BIT;

impl Work {
    /// Allocate a primary command buffer from the device pool and begin recording.
    pub(super) fn begin(&mut self) -> Result<()> {
        let dev = &self.dev;
        let alloc = CommandBufferAllocateInfo {
            command_pool: dev.pool(),
            command_buffer_count: 1,
            ..Default::default()
        };

        // SAFETY: the pool belongs to this single-threaded device; this work owns
        // the new command buffer and frees it on drop.
        unsafe {
            check(
                (dev.functions().allocate)(dev.device(), &alloc, &mut self.cmd),
                "vkAllocateCommandBuffers",
            )?;
            check(
                (dev.functions().begin)(self.cmd, &CommandBufferBeginInfo::default()),
                "vkBeginCommandBuffer",
            )
        }
    }

    /// Finish recording and submit, waiting on every producer fence.
    /// Returns a sync_file that signals on completion.
    pub(super) fn submit(&mut self, wait: impl IntoIterator<Item = OwnedFd>) -> Result<OwnedFd> {
        let dev = &self.dev;

        // SAFETY: `begin` started recording on this command buffer.
        unsafe {
            check((dev.functions().end)(self.cmd), "vkEndCommandBuffer")?;
        }

        for fd in wait {
            self.import_wait_semaphore(fd)?;
        }

        self.create_completion_objects()?;

        self.submit_recorded()
    }

    pub(super) fn submit_recorded(&mut self) -> Result<OwnedFd> {
        let mut info = SubmitInfo {
            command_buffer_count: 1,
            p_command_buffers: &self.cmd,
            signal_semaphore_count: 1,
            p_signal_semaphores: &self.outgoing,
            ..Default::default()
        };

        info.wait_semaphore_count = self.waiting as u32;
        info.p_wait_semaphores = self.incoming.as_ptr();
        info.p_wait_dst_stage_mask = WAIT_STAGES.as_ptr();

        let dev = &self.dev;

        // SAFETY: recording finished. The stage masks and handle arrays live
        // through submission. Work retains all GPU objects until the fence signals.
        unsafe {
            check(
                (dev.functions().submit)(dev.queue(), 1, &info, self.fence),
                "vkQueueSubmit",
            )?;
        }

        self.pending = true;

        self.export_completion()
    }

    /// Create `incoming` and move the sync_file payload into it as a temporary import.
    fn import_wait_semaphore(&mut self, fd: OwnedFd) -> Result<()> {
        if self.waiting == self.incoming.len() {
            return Err(Error::other("more producer fences than planes"));
        }

        let mut semaphore = null_mut();
        let dev = &self.dev;

        // SAFETY: create info and output handle are live; this work owns the semaphore.
        unsafe {
            check(
                (dev.functions().semaphore)(
                    dev.device(),
                    &SemaphoreCreateInfo::default(),
                    null(),
                    &mut semaphore,
                ),
                "vkCreateSemaphore",
            )?;
        }

        self.incoming[self.waiting] = semaphore;
        self.waiting += 1;
        // SAFETY: our functions for this device, and a semaphore just created.
        unsafe { import_wait(dev, &self.functions, semaphore, fd) }
    }

    /// Create the exportable `outgoing` semaphore and the submission `fence`.
    pub(super) fn create_completion_objects(&mut self) -> Result<()> {
        let dev = &self.dev;
        let export = ExportSemaphoreCreateInfo {
            handle_types: VK_EXTERNAL_SEMAPHORE_HANDLE_TYPE_SYNC_FD_BIT,
            ..Default::default()
        };

        let signal = SemaphoreCreateInfo {
            p_next: from_ref(&export).cast(),
            ..Default::default()
        };

        // SAFETY: create infos and their extension chain live across the calls;
        // this work owns and destroys both new handles.
        unsafe {
            check(
                (dev.functions().semaphore)(dev.device(), &signal, null(), &mut self.outgoing),
                "vkCreateSemaphore",
            )?;
            check(
                (dev.functions().fence)(
                    dev.device(),
                    &FenceCreateInfo::default(),
                    null(),
                    &mut self.fence,
                ),
                "vkCreateFence",
            )
        }
    }

    /// Export the submitted `outgoing` semaphore as a sync_file.
    fn export_completion(&self) -> Result<OwnedFd> {
        let dev = &self.dev;
        let get = SemaphoreGetFdInfoKHR {
            semaphore: self.outgoing,
            handle_type: VK_EXTERNAL_SEMAPHORE_HANDLE_TYPE_SYNC_FD_BIT,
            ..Default::default()
        };

        // SAFETY: `outgoing` has a pending signal operation, as SYNC_FD export requires.
        unsafe { export_sync_file(|fd| (dev.functions().export)(dev.device(), &get, fd)) }?
            .ok_or_else(|| Error::other("missing sync_file"))
    }
}

/// Move `fd`, a sync_file, into `semaphore` as a temporary payload, so the next
/// queue submission waiting on `semaphore` waits for it.
///
/// # Safety
///
/// `functions` must be loaded for `dev`, and `semaphore` must be a live binary
/// semaphore of `dev` that no pending operation uses.
pub unsafe fn import_wait(
    dev: &Device,
    functions: &CopyFns,
    semaphore: Handle,
    fd: OwnedFd,
) -> Result<()> {
    let import = ImportSemaphoreFdInfoKHR {
        semaphore,
        flags: VK_SEMAPHORE_IMPORT_TEMPORARY_BIT,
        handle_type: VK_EXTERNAL_SEMAPHORE_HANDLE_TYPE_SYNC_FD_BIT,
        fd: fd.as_raw_fd(),
        ..Default::default()
    };

    // SAFETY: `semaphore` belongs to `dev` and no pending operation uses it, and
    // `fd` is a live sync_file. Vulkan takes ownership of the fd only on
    // success, so release it just then.
    unsafe {
        check(
            (functions.import)(dev.device(), &import),
            "vkImportSemaphoreFdKHR",
        )?;
    }

    let _driver_owned = fd.into_raw_fd();

    Ok(())
}

impl Work {
    /// Nonblocking host wait on the submission fence: `true` only for `VK_SUCCESS`,
    /// `false` while it runs (`VK_TIMEOUT`), `Err` on a lost device or other failure.
    /// The fence wait, unlike a signalled sync_file, makes device writes host-visible.
    pub(super) fn fence_signalled(&self) -> Result<bool> {
        match self.wait_result(0)? {
            VK_SUCCESS => Ok(true),
            super::super::VK_TIMEOUT => Ok(false),
            code => check(code, "vkWaitForFences").map(|()| false),
        }
    }

    pub(super) fn wait_for_host(&self) -> Result<()> {
        let code = self.wait_result(self.dev.fence_timeout())?;
        self.dev.check_fence(code, "vkWaitForFences")
    }

    fn wait_result(&self, timeout: u64) -> Result<i32> {
        if !self.pending {
            return Err(Error::other("copy was never submitted"));
        }
        // SAFETY: the live device owns this fence and its submitted work.
        Ok(unsafe { (self.functions.wait)(self.dev.device(), 1, &self.fence, VK_TRUE, timeout) })
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        let dev = &self.dev;

        // SAFETY: wait for submitted work before destroying it, including on
        // post-submit errors. Destroy and free functions accept null handles.
        // Freeing imported host memory precedes unmapping `host`, which drops later.
        unsafe {
            if self.pending {
                let code = (self.functions.wait)(
                    dev.device(),
                    1,
                    &self.fence,
                    VK_TRUE,
                    dev.fence_timeout(),
                );

                if code != VK_SUCCESS {
                    // Still in flight (or device lost): leak the objects, the host
                    // pages the GPU may touch and the device itself rather than
                    // free them or block forever.
                    if let Err(error) = dev.check_fence(code, "vkWaitForFences") {
                        // Logged at the 1st, 2nd, 4th... leak: a stuck GPU repeats this.
                        static LEAKS: AtomicU32 = AtomicU32::new(0);
                        let leaks = LEAKS.fetch_add(1, Relaxed) + 1;

                        if leaks.is_power_of_two() {
                            eprintln!("stilra: leaking in-flight dma-buf copy {leaks}: {error}");
                        }
                    }
                    std::mem::forget(self.host.take());
                    leak(&self.dev);
                    return;
                }
            }

            if !self.cmd.is_null() {
                (self.functions.free_cmd)(dev.device(), dev.pool(), 1, &self.cmd);
            }

            (dev.functions().drop_fence)(dev.device(), self.fence, null());

            let incoming = self.incoming[..self.waiting].iter().copied();

            for semaphore in incoming.chain([self.outgoing]) {
                (dev.functions().drop_semaphore)(dev.device(), semaphore, null());
            }

            (self.functions.destroy_image)(dev.device(), self.image, null());
            (self.functions.destroy_buffer)(dev.device(), self.buffer, null());

            for memory in [self.image_mem, self.buffer_mem]
                .into_iter()
                .chain(self.plane_mem)
            {
                crate::alloc_tag::release(memory);
                (self.functions.free)(dev.device(), memory, null());
            }
        }
    }
}

/// One wait stage per imported semaphore; a client has at most one per dma-buf plane.
pub(super) const WAIT_STAGES: [u32; MAX_MODIFIER_PLANES] =
    [PRODUCER_FENCE_WAIT_STAGE; MAX_MODIFIER_PLANES];
