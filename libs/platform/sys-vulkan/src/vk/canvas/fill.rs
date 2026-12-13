use super::super::pipelines::{
    FILL_PIPELINE, QUAD_VERTEX_COUNT, VK_PIPELINE_BIND_POINT_GRAPHICS, VK_SHADER_STAGE_FRAGMENT_BIT,
};

use super::{Area, Paint, Result};

impl Paint<'_> {
    /// Fills `area` with `rgba`, blended as premultiplied alpha.
    pub fn fill(&mut self, area: Area, rgba: [f32; 4]) -> Result<()> {
        self.set_area(area, area)?;

        let graphics = &self.canvas.target.graphics;
        let functions = &graphics.functions;
        let command = self.canvas.slot.command;
        let push_size = size_of::<[f32; 4]>() as u32;

        // An opaque colour replaces the destination, so blending is skipped.
        let pipeline = if rgba[3] == 1.0 {
            graphics.opaque[FILL_PIPELINE]
        } else {
            graphics.pipelines[FILL_PIPELINE]
        };

        // SAFETY: pass is active, push matches FILL's fragment-stage vec4.
        unsafe {
            (functions.bind_pipeline)(command, VK_PIPELINE_BIND_POINT_GRAPHICS, pipeline);
            (functions.push)(
                command,
                graphics.layout,
                VK_SHADER_STAGE_FRAGMENT_BIT,
                0,
                push_size,
                rgba.as_ptr().cast(),
            );
            (functions.draw)(command, QUAD_VERTEX_COUNT, 1, 0, 0);
        }

        Ok(())
    }
}
