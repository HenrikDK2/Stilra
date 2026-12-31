use super::*;
use std::os::fd::BorrowedFd;

/// A persistent DMA-BUF with a recorded GPU clear for repeated presentation.
///
/// Create two or more images with distinct colors, present each with the fence
/// from `draw`, and wait for its consumer's release point before drawing again.
pub struct ClearImage {
    work: Work,
    fd: OwnedFd,
    planes: Vec<(u64, u32)>,
}

impl ClearImage {
    pub fn new(
        dev: &Rc<Device>,
        modifier: Modifier,
        width: u32,
        height: u32,
        color: [f32; 4],
    ) -> Result<Self> {
        let format = (Format::AR24, modifier);
        check_export_support(dev, format, width, height)?;
        let mut work = Work::new(dev)?;
        let proc = dev.instance().functions().device_proc;
        // SAFETY: the instance's own lookup and the live device.
        let functions = unsafe { ProducerFns::load(proc, dev.device()) }?;
        work.create_exportable_image(format, width, height)?;
        work.bind_export_image()?;
        work.begin()?;
        work.record_fill(&functions, width, height, Content::Solid(color), false);
        work.submit(None)?;
        work.reset_completed()?;

        // SAFETY: initialization has completed and the old command has no users.
        unsafe {
            (work.functions.free_cmd)(dev.device(), dev.pool(), 1, &work.cmd);
        }

        work.cmd = null_mut();
        work.begin()?;
        work.record_fill(&functions, width, height, Content::Solid(color), true);

        // SAFETY: recording started successfully and all barriers and writes are closed.
        unsafe {
            check((dev.functions().end)(work.cmd), "vkEndCommandBuffer")?;
        }

        let (fd, planes) = export_planes(&work, &functions, modifier)?;
        Ok(Self { work, fd, planes })
    }

    pub fn fd(&self) -> BorrowedFd<'_> {
        self.fd.as_fd()
    }

    pub fn planes(&self) -> &[(u64, u32)] {
        &self.planes
    }

    /// Queue the clear and export its completion fence. The consumer must have
    /// released its previous use of this image before this call.
    pub fn draw(&mut self) -> Result<OwnedFd> {
        self.work.reset_completed()?;
        self.work.submit_recorded()
    }
}

impl Work {
    fn reset_completed(&mut self) -> Result<()> {
        if self.pending {
            let dev = &self.dev;

            // SAFETY: this fence belongs to the last successful submission.
            unsafe {
                dev.check_fence(
                    (self.functions.wait)(
                        dev.device(),
                        1,
                        &self.fence,
                        VK_TRUE,
                        dev.fence_timeout(),
                    ),
                    "vkWaitForFences",
                )?;
                check(
                    (dev.functions().reset)(dev.device(), 1, &self.fence),
                    "vkResetFences",
                )?;
            }

            self.pending = false;
        }

        Ok(())
    }
}
