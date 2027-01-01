//! The composed frame read back from the GPU, for dumps and cases.
use super::hdr;
use crate::{output::output_scale::mixed_hdr, state::State};
use std::io::Result;

/// Gpu dump behaviour of the compositor.
pub trait GpuDumpState {
    /// The GPU frame: BGRA8 bytes, or XRGB2101010 PQ words on an HDR output
    /// (with mixed outputs, SDR outputs widened to ten bits).
    fn dump_gpu(&mut self) -> Result<Option<Vec<u8>>>;
}

impl GpuDumpState for State {
    fn dump_gpu(&mut self) -> Result<Option<Vec<u8>>> {
        let hdr = self.render.output_color.is_some();
        let mixed = mixed_hdr(self);
        let Some(gpu) = self.render.gpu.as_mut().filter(|gpu| !gpu.core.direct) else {
            return Ok(None);
        };

        if mixed {
            let sdr = gpu.core.canvas.dump()?;
            let Some(mut codes) = gpu.core.canvas.dump_codes()? else {
                return Ok(None);
            };

            hdr::widen_sdr_outputs(self, &mut codes, &sdr);

            Ok(Some(codes))
        } else if hdr {
            gpu.core.canvas.dump_codes()
        } else {
            gpu.core.canvas.dump().map(Some)
        }
    }
}
