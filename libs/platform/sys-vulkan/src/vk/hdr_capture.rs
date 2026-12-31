//! On-demand SDR capture conversion from the unified 10-bpc Gamma 2.2 HDR scene
//! (`HDR_TO_SDR`): allocates a BGRA8 `sdr_capture` image only while capture is
//! active, converts damaged (or full initial) rects from `hdr_scene`, downloads
//! them into `capture.staging`, and frees `sdr_capture` as soon as capture stops.
use super::blur::begin;
use super::canvas::{Area, Canvas, Paint};
use super::ffi::*;
use super::hdr_scene_pipelines::HdrScenePipeline;
use super::layers::{EffectImage, Kind};
use super::output_stage::before;
use super::pipelines::VK_PIPELINE_BIND_POINT_GRAPHICS;
use super::readback::CapturePlanes;
use crate::shaders;
use std::io::{Error, ErrorKind, Result};

pub(super) fn require_sdr_capture_color(
    planes: CapturePlanes,
    area: Option<Area>,
    color: Option<&shaders::Color>,
) -> Result<Option<(&shaders::Color, Area)>> {
    let Some(area) = area else {
        return Ok(None);
    };
    if !matches!(planes, CapturePlanes::Scene | CapturePlanes::SceneAndPq) {
        return Ok(None);
    }

    let Some(color) = color else {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            "active SDR capture requires HdrSceneSubmit::sdr_capture",
        ));
    };
    Ok(Some((color, area)))
}

impl Canvas {
    /// Frees the lazy BGRA8 `sdr_capture` image once capture is disabled.
    pub(super) fn release_hdr_capture(&mut self) {
        if let Some(stage) = &mut self.hdr {
            stage.scene.release_sdr_capture();
        }
    }

    /// Converts the clean `hdr_scene` (and any `Kind::HdrLayer` capture patches) into
    /// the lazy BGRA8 `sdr_capture` image and queues readback into `capture.staging`
    /// when SDR capture is active.
    pub(super) fn record_hdr_sdr_capture(
        &mut self,
        sdr_capture_color: Option<&shaders::Color>,
    ) -> Result<()> {
        if self.capture.planes == CapturePlanes::Disabled {
            self.release_hdr_capture();
            return Ok(());
        }

        let Some((color, area)) =
            require_sdr_capture_color(self.capture.planes, self.capture.area, sdr_capture_color)?
        else {
            return Ok(());
        };

        if self.capture.staging.is_none() {
            return Ok(());
        }

        let graphics = self.graphics.clone();
        let command = self.slot.command();
        let extent = self.extent;

        let (capture_stage, first_capture) = {
            let stage = self.hdr.as_mut().expect("HDR scene stage exists");
            let first = !stage.scene.sdr_capture_written;
            if stage.scene.sdr_capture.is_none() {
                stage.scene.sdr_capture = Some(EffectImage::new(
                    graphics.clone(),
                    Kind::Sdr,
                    extent.width,
                    extent.height,
                )?);
            }

            (before(!first), first)
        };

        let pipeline = graphics.hdr_scene_pipeline(HdrScenePipeline::HdrToSdr)?;
        {
            let target = self
                .hdr
                .as_ref()
                .expect("HDR stage")
                .scene
                .sdr_capture
                .as_ref()
                .expect("created above");
            target.barrier(command, capture_stage);
        }

        self.draw_hdr_capture_pass(pipeline, color, first_capture)?;

        self.hdr_sdr_captured = true;
        self.slot.gpu_boundary("gpu-hdr-to-sdr");

        let capture_image = self
            .hdr
            .as_ref()
            .expect("HDR stage")
            .scene
            .sdr_capture
            .as_ref()
            .expect("created above")
            .storage
            .image();
        let copies = self.local_copies(&self.capture.copies);
        let staging = self.capture.staging.as_ref().expect("checked above");
        self.record_codes(capture_image, staging, &copies);
        self.record_capture_patches(staging, area);
        self.record_host_read_barrier();
        self.slot.gpu_boundary("gpu-capture-readback");

        Ok(())
    }

    fn draw_hdr_capture_pass(
        &mut self,
        pipeline: Handle,
        color: &shaders::Color,
        first_capture: bool,
    ) -> Result<()> {
        let graphics = self.graphics.clone();
        let command = self.slot.command();
        let extent = self.extent;
        let stage = self.hdr.as_ref().expect("HDR scene stage exists");
        let scene_set = stage
            .scene
            .hdr_scene
            .as_ref()
            .expect("HDR scene exists")
            .storage
            .set();
        let capture_fb = stage
            .scene
            .sdr_capture
            .as_ref()
            .expect("created above")
            .storage
            .framebuffer();
        let hdr_patches: Vec<(Handle, Area)> = self
            .capture
            .patches
            .iter()
            .filter_map(|patch| {
                let image = self.effects.get(patch.image);
                (image.kind == Kind::HdrLayer).then_some((image.storage.set(), patch.area))
            })
            .collect();
        let render_area = Rect2D {
            offset: Offset2D::default(),
            extent,
        };
        begin(self, graphics.layer_pass(), capture_fb, render_area);

        let mut scene_color = *color;
        scene_color.rows[2][3] = 0.0;
        scene_color.dst[3] = 0.0;

        // SAFETY: `layer_pass` is active on `sdr_capture`'s framebuffer; `scene_set`
        // samples `hdr_scene` in `GENERAL` after its `Stage::Written` barrier, and
        // `scene_color` matches `HDR_TO_SDR`'s 128-byte fragment push constants.
        unsafe {
            (graphics.functions().bind_pipeline)(
                command,
                VK_PIPELINE_BIND_POINT_GRAPHICS,
                pipeline,
            );
            graphics.bind_sets(command, graphics.layout(), &[scene_set]);
            graphics.push_fragment(command, graphics.layout(), &scene_color);
        }

        let full = self.visible();
        let origin = self.origin;
        let regions: Vec<Area> = if first_capture {
            vec![full]
        } else {
            self.capture
                .copies
                .iter()
                .map(|copy| Area {
                    x: copy.image_offset.x,
                    y: copy.image_offset.y,
                    width: copy.image_extent.width,
                    height: copy.image_extent.height,
                })
                .collect()
        };

        let mut paint = Paint::new(self, origin, extent);
        // SAFETY: pipeline and descriptor set remain bound for all clip quads.
        let mut drawn = unsafe { paint.draw_clips(full, regions) };
        if drawn.is_ok() {
            for (patch_set, patch_area) in hdr_patches {
                let mut patch_color = *color;
                patch_color.rows[2][3] = (patch_area.x - origin.0) as f32;
                patch_color.dst[3] = (patch_area.y - origin.1) as f32;
                // SAFETY: `layer_pass` and `HDR_TO_SDR` stay bound; `patch_set` samples a
                // finished `Kind::HdrLayer` in `GENERAL` layout with valid `patch_area`.
                unsafe {
                    graphics.bind_sets(command, graphics.layout(), &[patch_set]);
                    graphics.push_fragment(command, graphics.layout(), &patch_color);
                    drawn = paint.draw_clips(patch_area, [patch_area]);
                }

                if drawn.is_err() {
                    break;
                }
            }
        }

        // SAFETY: `begin` entered one inline subpass above.
        unsafe { (graphics.functions().end_pass)(command) };
        drawn
    }
}
