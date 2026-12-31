//! Blur and frosted-client reconstruction inside an active unified 10-bpc Gamma 2.2
//! HDR pass (`BLUR_HDR` / `FROSTED_HDR`).
use super::HdrSceneParams;
use super::blur::{Blurred, Cells};
use super::canvas::Paint;
use super::ffi::Handle;
use super::hdr_scene_pipelines::HdrScenePipeline;
use super::pipelines::QUAD_VERTEX_COUNT;
use crate::shaders;
use std::io::{Error, Result};

/// `Paint` methods of this module.
pub trait PaintHdrBlur {
    fn reconstruct_hdr(
        &mut self,
        params: HdrSceneParams,
        blurred: &Blurred,
        client: Option<(Handle, f32, f32)>,
    ) -> Result<()>;
}

impl PaintHdrBlur for Paint<'_> {
    fn reconstruct_hdr(
        &mut self,
        params: HdrSceneParams,
        blurred: &Blurred,
        client: Option<(Handle, f32, f32)>,
    ) -> Result<()> {
        let set = match blurred.source {
            Cells::Pool(index) => blurred.pool(&self.canvas.effects, index)?.storage.set(),
            Cells::Cache(id) => {
                let cache = self.canvas.effects.cached(id).filter(|cache| {
                    cache.complete() && cache.cells == blurred.cells && cache.size == blurred.size
                });
                cache
                    .ok_or_else(|| Error::other("dropped blur cache"))?
                    .image
                    .storage
                    .set()
            }
        };

        let graphics = &self.canvas.graphics;
        if let Some((client_set, opacity, client_opacity)) = client {
            let pipeline = graphics.hdr_scene_pipeline(HdrScenePipeline::Frosted)?;
            let layout = graphics.hdr().two_set_layout();
            let push = shaders::FrostedHdr {
                sdr_to_hdr: params.sdr_to_hdr,
                dst_origin: [self.origin.0, self.origin.1],
                src_origin: blurred.cells,
                src_size: blurred.size,
                scale: blurred.spec.scale,
                opacity,
                client_opacity,
                flags: shaders::HDR_FLAG_DITHER,
            };
            // SAFETY: `hdr_scene_pass` is active; sets sample blurred backdrop + SDR client.
            unsafe {
                self.bind_pipeline(pipeline);
                let command = self.canvas.slot.command();
                self.canvas
                    .graphics
                    .bind_sets(command, layout, &[set, client_set]);
                self.invalidate_sets();
                let graphics = &self.canvas.graphics;
                graphics.push_fragment(command, layout, &push);
                (graphics.functions().draw)(command, QUAD_VERTEX_COUNT, 1, 0, 0);
            }
        } else {
            let pipeline = graphics.hdr_scene_pipeline(HdrScenePipeline::Blur)?;
            let layout = graphics.layout();
            let push = shaders::BlurHdr {
                dst_origin: [self.origin.0, self.origin.1],
                src_origin: blurred.cells,
                src_size: blurred.size,
                scale: blurred.spec.scale,
                frost: i32::from(blurred.spec.frost),
                sdr_white_g22: params.sdr_white_g22,
                flags: shaders::HDR_FLAG_DITHER,
            };
            // SAFETY: `hdr_scene_pass` is active; set samples finished blurred cells.
            unsafe {
                self.bind_pipeline(pipeline);
                self.bind_set(layout, set);
                let graphics = &self.canvas.graphics;
                let command = self.canvas.slot.command();
                graphics.push_fragment(command, layout, &push);
                (graphics.functions().draw)(command, QUAD_VERTEX_COUNT, 1, 0, 0);
            }
        }
        Ok(())
    }
}
