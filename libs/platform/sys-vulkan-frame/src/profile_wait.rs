//! Private journey probe: delay a frame with a host-signaled semaphore.
use super::{Result, Uploads};
pub use stilra_sys_vulkan_device::profile_wait::ProbeWait;

impl Uploads<'_> {
    /// Delay this private test frame with a host-signaled Vulkan semaphore.
    /// ```
    /// # fn probe(uploads: &mut stilra_sys_vulkan_frame::upload::Uploads<'_>) -> std::io::Result<()> {
    /// uploads.probe_dependency_wait()?;
    /// # Ok(()) }
    /// ```
    #[inline]
    pub fn probe_dependency_wait(&mut self) -> Result<()> {
        let device = self.canvas.graphics.device().clone();
        let probe = ProbeWait::new(device)?;
        // SAFETY: a probe of this device, set between frames.
        unsafe { self.canvas.slot.set_probe_wait(probe) };

        Ok(())
    }
}
