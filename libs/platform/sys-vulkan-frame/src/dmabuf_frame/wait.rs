use super::*;

impl DmabufFrame {
    /// Makes the next submission wait for the client's pending writes to
    /// `texture`. Signalled fences cost no semaphore.
    pub fn wait_for_writes(
        &mut self,
        graphics: &Rc<QuadPipelines>,
        texture: &DmabufTexture,
        writes: WriteFence<'_>,
        surface: u32,
    ) -> Result<()> {
        let waiting = self.waiting;
        let dependencies = self.profile_dependencies.len();
        let clients = self.client_waits.len();
        let result = match writes {
            WriteFence::Implicit => texture
                .imported()
                .image()
                .storage
                .waits(true)
                .try_for_each(|fence| self.wait_for_fence(graphics, fence?, surface)),
            WriteFence::Explicit(Some(fence)) => {
                self.wait_for_fence(graphics, fence.try_clone_to_owned()?, surface)
            }
            WriteFence::Explicit(None) => Ok(()),
        };

        if result.is_err() {
            // Previously imported temporary semaphore payloads are replaced
            // on reuse. Do not wait on a rejected attachment.
            self.waiting = waiting;
            self.stages.truncate(waiting);
            self.profile_dependencies.truncate(dependencies);
            self.client_waits.truncate(clients);
        }
        result
    }

    fn wait_for_fence(
        &mut self,
        graphics: &Rc<QuadPipelines>,
        fence: std::os::fd::OwnedFd,
        surface: u32,
    ) -> Result<()> {
        if sync_file_ready(fence.as_fd())? {
            return Ok(());
        }

        if self.client_waits.len() < 8 {
            self.client_waits.extend(fence.try_clone().ok());
        }

        let dependency =
            (self.profile && self.profile_dependencies.len() < 32).then(|| Dependency {
                surface,
                observed_ns: stilra_sys::time::monotonic_ns(),
                fence: fence.try_clone().ok(),
            });

        if self.sync.is_none() {
            let device = &graphics.device();
            let proc = device.instance().functions().device_proc;
            // SAFETY: the instance's own lookup and the live device.
            let functions = unsafe { CopyFns::load(proc, device.device()) }?;

            self.sync = Some(Sync {
                graphics: graphics.clone(),
                functions,
                semaphores: Vec::new(),
            });
        }

        let sync = self.sync.as_mut().expect("created above");
        let device = &sync.graphics.device();

        if self.waiting == sync.semaphores.len() {
            let mut semaphore = std::ptr::null_mut();

            // SAFETY: create info and output live through the call; `Sync`
            // destroys the semaphore after the canvas drained its submissions.
            unsafe {
                check(
                    (device.functions().semaphore)(
                        device.device(),
                        &SemaphoreCreateInfo::default(),
                        null(),
                        &mut semaphore,
                    ),
                    "vkCreateSemaphore",
                )?;
            }

            sync.semaphores.push(semaphore);
        }

        let semaphore = sync.semaphores[self.waiting];
        // SAFETY: our semaphore, idle since the canvas drained the frame that waited on it.
        unsafe { import_wait(device, &sync.functions, semaphore, fence) }?;
        self.waiting += 1;
        self.stages
            .push(stilra_sys_vulkan_import::external::PRODUCER_FENCE_WAIT_STAGE);
        self.profile_dependencies.extend(dependency);

        Ok(())
    }
}
