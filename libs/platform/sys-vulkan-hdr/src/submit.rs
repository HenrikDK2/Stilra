use super::canvas::{Canvas, Paint};
use crate::prelude::*;
use std::io::Result;
use std::os::fd::{AsFd, OwnedFd};
/// `Canvas` methods of this module.
pub trait CanvasSubmit {
    /// Submits the recorded frame outside any pass; it waits for and then
    /// releases the client dma-bufs it samples.
    fn submit_frame(&mut self) -> Result<OwnedFd>;

    fn submit_recorded_frame(&mut self) -> Result<OwnedFd>;
}

impl CanvasSubmit for Canvas {
    #[inline]
    fn submit_frame(&mut self) -> Result<OwnedFd> {
        self.record_capture();
        self.submit_recorded_frame()
    }

    fn submit_recorded_frame(&mut self) -> Result<OwnedFd> {
        let mirrored = self.record_mirror()?;
        if self.direct_codes.is_some() {
            self.release_pq();
        }
        if !self.hdr_scene_pass {
            self.leave_attachment();
        }

        // SAFETY: `command` is this canvas's recording buffer, after its last pass ended.
        unsafe {
            self.dmabufs.release(&self.graphics, self.slot.command());
        };

        let (waits, stages) = self.dmabufs.waits();
        // SAFETY: the producer-fence semaphores imported for this frame only.
        let result = unsafe { self.slot.submit_waiting(waits, stages) };
        if !self.slot.queued() {
            return result;
        }
        if let Some(direct) = self.direct_codes.take() {
            self.hdr.as_mut().expect("encoded frame").submitted(direct);
        }

        if self.hdr_scene_pass {
            self.commit_hdr_scene();
        }

        self.commit_layouts();
        if mirrored {
            self.mirror.ready = true;
        }
        if self.scene_pass {
            self.sdr.as_mut().expect("recorded scene").initialized = true;
        }

        self.effects.submitted();
        self.capture.submitted();
        self.pq_reads.submitted(self.recording);
        self.created.clear();
        let fd = result?;
        self.dmabufs.publish(fd.as_fd())?;

        Ok(fd)
    }
}

/// `Paint` methods of this module.
pub trait PaintSubmit {
    fn submit(self) -> Result<OwnedFd>;
}

impl PaintSubmit for Paint<'_> {
    fn submit(self) -> Result<OwnedFd> {
        self.canvas.ensure_sdr_pass("submit")?;

        let canvas = self.canvas;

        // SAFETY: begin entered exactly one inline subpass.
        unsafe { (canvas.graphics.functions().end_pass)(canvas.slot.command()) };
        canvas.slot.gpu_boundary("gpu-scene");

        canvas.submit_frame()
    }
}
