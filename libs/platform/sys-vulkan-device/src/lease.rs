//! Ties images that change hands to the canvas that draws them.
use super::Device;
use std::rc::Rc;

/// One canvas's identity, shared with the images it swaps out. Dropping a share that
/// holds swapped-out images first waits for the device, as their frame may still run.
/// Put it before those images, so that it drops first.
pub struct Lease {
    canvas: Rc<()>,
    device: Rc<Device>,
    held: bool,
}

impl Lease {
    /// The identity of one canvas on `device`.
    pub fn new(device: &Rc<Device>) -> Self {
        Self {
            canvas: Rc::new(()),
            device: device.clone(),
            held: false,
        }
    }

    /// A share for images of the same canvas, holding none of its frames yet.
    pub fn share(&self) -> Self {
        Self {
            canvas: self.canvas.clone(),
            device: self.device.clone(),
            held: false,
        }
    }

    /// Records that this share now holds images a frame of `canvas` may still use.
    ///
    /// # Panics
    ///
    /// When this is not a share of `canvas`: its images belong to another command
    /// slot, possibly of another device.
    #[inline]
    pub fn hold(&mut self, canvas: &Lease) {
        assert!(
            Rc::ptr_eq(&self.canvas, &canvas.canvas),
            "screen of another canvas"
        );
        self.held = true;
    }

    /// Hands the wait over to `canvas`, which keeps the images until its frame
    /// completed.
    ///
    /// # Panics
    ///
    /// As `hold`.
    #[inline]
    pub fn settle(&mut self, canvas: &Lease) {
        self.hold(canvas);
        self.held = false;
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        if !self.held {
            return;
        }

        // SAFETY: a live device, used from its one thread.
        let code = unsafe { (self.device.functions.idle)(self.device.device) };
        // A lost device permits destroying; `check_fence` records it for `wedged`.
        self.device.check_fence(code, "vkDeviceWaitIdle").ok();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::panic::{AssertUnwindSafe, catch_unwind};

    #[test]
    fn a_share_serves_only_its_own_canvas() {
        let Ok(device) = Device::open(0) else {
            eprintln!("skipped: no Vulkan device");
            return;
        };

        let device = Rc::new(device);
        let (canvas, other) = (Lease::new(&device), Lease::new(&device));
        let mut screen = canvas.share();
        screen.hold(&canvas);
        screen.settle(&canvas);

        assert!(catch_unwind(AssertUnwindSafe(|| screen.hold(&other))).is_err());
    }
}
