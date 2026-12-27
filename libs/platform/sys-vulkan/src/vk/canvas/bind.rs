//! Pipeline, descriptor-set, and viewport/scissor helpers within one active `Paint` pass.
use super::super::QuadPipelines;
use super::super::ffi::{Extent2D, Handle, Offset2D, Rect2D, Viewport};
use super::super::pipelines::{
    QUAD_VERTEX_COUNT, VK_PIPELINE_BIND_POINT_GRAPHICS, VK_SHADER_STAGE_FRAGMENT_BIT,
};
use super::{Area, Canvas, Error, Paint, Result};
use std::ptr::{from_ref, null, null_mut};

fn clips(
    damage: impl IntoIterator<Item = Area>,
    reuse: bool,
    mut draw: impl FnMut(Area, bool) -> Result<()>,
) -> Result<()> {
    for (index, clip) in damage.into_iter().enumerate() {
        draw(clip, index == 0 || !reuse)?;
    }
    Ok(())
}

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
            hdr_scene: None,
        }
    }

    pub(in super::super) fn new_hdr(
        canvas: &'a mut Canvas,
        origin: (i32, i32),
        extent: Extent2D,
        params: super::super::HdrSceneParams,
    ) -> Self {
        Self {
            hdr_scene: Some(params),
            ..Self::new(canvas, origin, extent)
        }
    }

    /// Sets the viewport to `area` and the scissor to `clip`, both in output
    /// coordinates. Fails unless `clip` lies inside the drawable extent and
    /// `area` is nonempty.
    pub(in super::super) fn set_area(&mut self, area: Area, clip: Area) -> Result<()> {
        self.set_clip(area, clip, true)
    }

    /// # Safety
    /// The caller bound a compatible dynamic viewport pipeline and live sets.
    pub(in super::super) unsafe fn draw_clips(
        &mut self,
        area: Area,
        damage: impl IntoIterator<Item = Area>,
    ) -> Result<()> {
        // opt-switch: owner=gpu since=2026-12-20
        let reuse = stilra_sys::opt!("vk-clip-viewport");
        clips(damage, reuse, |clip, viewport| {
            self.set_clip(area, clip, viewport)?;
            if !viewport {
                stilra_sys::opt_active!("vk-clip-viewport");
            }
            // SAFETY: no pipeline changes inside this loop. The first clip
            // establishes the viewport, and every clip sets a valid scissor.
            unsafe {
                (self.canvas.target.graphics.functions.draw)(
                    self.canvas.slot.command,
                    QUAD_VERTEX_COUNT,
                    1,
                    0,
                    0,
                )
            };
            Ok(())
        })
    }

    fn set_clip(&mut self, area: Area, clip: Area, set_viewport: bool) -> Result<()> {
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
            if set_viewport {
                (functions.viewport)(self.canvas.slot.command, 0, 1, &viewport);
            }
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
            self.canvas
                .target
                .graphics
                .bind_sets(command, layout, &[set]);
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

impl QuadPipelines {
    /// Binds `sets` from set 0 of `layout` on.
    ///
    /// # Safety
    ///
    /// `command` must be recording on this device. `layout` and `sets` must be live and match,
    /// and stay so until the command completes.
    pub(in super::super) unsafe fn bind_sets(
        &self,
        command: Handle,
        layout: Handle,
        sets: &[Handle],
    ) {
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
    pub(in super::super) unsafe fn push_fragment<T>(
        &self,
        command: Handle,
        layout: Handle,
        constants: &T,
    ) {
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

#[cfg(test)]
mod tests {
    use super::*;

    const CLIP: Area = Area {
        x: 3,
        y: 4,
        width: 1,
        height: 1,
    };

    #[test]
    fn viewport_once_per_nonempty_batch() {
        for n in [0, 1, 8, 32, 64] {
            let mut commands = 0;
            clips(std::iter::repeat_n(CLIP, n), true, |_, viewport| {
                commands += 2 + usize::from(viewport);
                Ok(())
            })
            .unwrap();
            assert_eq!(commands, 2 * n + usize::from(n > 0));
        }
    }

    #[test]
    fn disabled_path_restores_per_clip_viewports() {
        let mut count = 0;
        clips([CLIP; 32], false, |_, viewport| {
            count += usize::from(viewport);
            Ok(())
        })
        .unwrap();
        assert_eq!(count, 32);
    }

    #[test]
    fn bad_scissor_aborts_even_after_a_valid_first_draw() {
        let mut seen = 0;
        let result = clips([CLIP, Area { x: -1, ..CLIP }, CLIP], true, |clip, _| {
            seen += 1;
            if clip.x < 0 {
                return Err(Error::other("invalid"));
            }
            Ok(())
        });
        assert!(result.is_err());
        assert_eq!(seen, 2);
    }
}
