//! Pipeline, descriptor-set, and viewport/scissor helpers within one active `Paint` pass.
use super::super::ffi::{Extent2D, Handle, Offset2D, Rect2D, Viewport};
use super::super::pipelines::VK_PIPELINE_BIND_POINT_GRAPHICS;
use super::{Area, Canvas, Error, Paint, Result};
use std::ptr::{null, null_mut};

impl<'a> Paint<'a> {
    pub(in super::super) fn new(
        canvas: &'a mut Canvas,
        origin: (i32, i32),
        extent: Extent2D,
    ) -> Self {
        Self {
            canvas,
            origin,
            extent,
            bound_pipeline: null_mut(),
            bound_layout: null_mut(),
            bound_set: null_mut(),
        }
    }

    /// Sets the viewport to `area` and the scissor to `clip`, both in output
    /// coordinates. Fails unless `clip` lies inside the drawable extent and
    /// `area` is nonempty.
    pub(in super::super) fn set_area(&mut self, area: Area, clip: Area) -> Result<()> {
        let (origin_x, origin_y) = self.origin;
        let clip = Area {
            x: clip.x - origin_x,
            y: clip.y - origin_y,
            ..clip
        };

        let clip_right = u64::from(clip.x as u32) + u64::from(clip.width);
        let clip_bottom = u64::from(clip.y as u32) + u64::from(clip.height);

        if clip.x < 0
            || clip.y < 0
            || clip_right > u64::from(self.extent.width)
            || clip_bottom > u64::from(self.extent.height)
            || area.width == 0
            || area.height == 0
        {
            return Err(Error::other("invalid quad bounds"));
        }

        let target = &self.canvas.target;
        let viewport = Viewport {
            x: (area.x - origin_x) as f32,
            y: (area.y - origin_y) as f32,
            width: area.width as f32,
            height: area.height as f32,
            max_depth: 1.0,
            ..Default::default()
        };

        let scissor = Rect2D {
            offset: Offset2D {
                x: clip.x,
                y: clip.y,
            },
            extent: Extent2D {
                width: clip.width,
                height: clip.height,
            },
        };

        let functions = &target.graphics.functions;

        // SAFETY: positive viewport and output-clipped scissor; both states are dynamic.
        unsafe {
            (functions.viewport)(self.canvas.slot.command, 0, 1, &viewport);
            (functions.scissor)(self.canvas.slot.command, 0, 1, &scissor);
        }

        Ok(())
    }

    /// Binds `pipeline` unless it is already bound on this pass.
    ///
    /// # Safety
    ///
    /// `pipeline` must be a live graphics pipeline compatible with the active render pass.
    pub(in super::super) unsafe fn bind_pipeline(&mut self, pipeline: Handle) {
        if self.bound_pipeline == pipeline {
            return;
        }
        let command = self.canvas.slot.command;
        // SAFETY: upheld by caller; pass is active for `self`.
        unsafe {
            (self.canvas.target.graphics.functions.bind_pipeline)(
                command,
                VK_PIPELINE_BIND_POINT_GRAPHICS,
                pipeline,
            );
        }
        self.bound_pipeline = pipeline;
    }

    /// Binds single descriptor set `set` at slot 0 for `layout` unless already bound.
    ///
    /// # Safety
    ///
    /// `layout` and `set` must be live, compatible with the bound pipeline, and kept alive
    /// through command completion.
    pub(in super::super) unsafe fn bind_set(&mut self, layout: Handle, set: Handle) {
        if self.bound_layout == layout && self.bound_set == set {
            return;
        }
        let command = self.canvas.slot.command;
        // SAFETY: upheld by caller; pass is active for `self`.
        unsafe {
            (self.canvas.target.graphics.functions.bind_set)(
                command,
                VK_PIPELINE_BIND_POINT_GRAPHICS,
                layout,
                0,
                1,
                &set,
                0,
                null(),
            );
        }
        self.bound_layout = layout;
        self.bound_set = set;
    }

    /// Clears cached single-set binding after a multi-set bind.
    pub(in super::super) fn invalidate_sets(&mut self) {
        self.bound_layout = null_mut();
        self.bound_set = null_mut();
    }
}
