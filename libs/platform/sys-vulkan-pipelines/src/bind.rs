//! Descriptor binding and push constants on a recording command buffer.
use super::QuadPipelines;
use super::ffi::*;
use super::pipelines::{VK_PIPELINE_BIND_POINT_GRAPHICS, VK_SHADER_STAGE_FRAGMENT_BIT};
use std::ptr::{from_ref, null};

impl QuadPipelines {
    /// Binds `sets` from set 0 of `layout` on.
    ///
    /// # Safety
    ///
    /// `command` must be recording on this device. `layout` and `sets` must be live and match,
    /// and stay so until the command completes.
    #[inline]
    pub unsafe fn bind_sets(&self, command: Handle, layout: Handle, sets: &[Handle]) {
        // SAFETY: upheld by the caller; no dynamic offsets are passed.
        unsafe {
            (self.functions.bind_set)(
                command,
                VK_PIPELINE_BIND_POINT_GRAPHICS,
                layout,
                0,
                sets.len() as u32,
                sets.as_ptr(),
                0,
                null(),
            );
        }
    }

    /// Sets the fragment stage's push constants.
    ///
    /// # Safety
    ///
    /// `command` must be recording on this device, and `T` must have the layout of the
    /// fragment push range of `layout`.
    #[inline]
    pub unsafe fn push_fragment<T>(&self, command: Handle, layout: Handle, constants: &T) {
        // SAFETY: upheld by the caller; the pointer and size describe `constants`.
        unsafe {
            (self.functions.push)(
                command,
                layout,
                VK_SHADER_STAGE_FRAGMENT_BIT,
                0,
                size_of::<T>() as u32,
                from_ref(constants).cast(),
            );
        }
    }
}
