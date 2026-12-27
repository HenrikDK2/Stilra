use super::super::pipelines::{FILL_PIPELINE, QUAD_VERTEX_COUNT, VK_SHADER_STAGE_FRAGMENT_BIT};

use super::{Area, Paint, Result};

impl Paint<'_> {
    /// Fills `area` with `rgba`, blended as premultiplied alpha.
    pub fn fill(&mut self, area: Area, rgba: [f32; 4]) -> Result<()> {
        if self.hdr_scene.is_some() {
            return self.fill_hdr(area, rgba);
        }

        self.set_area(area, area)?;

        let graphics = &self.canvas.target.graphics;
        let pipeline = if rgba[3] == 1.0 {
            graphics.opaque[FILL_PIPELINE]
        } else {
            graphics.pipelines[FILL_PIPELINE]
        };

        // SAFETY: pass is active, push matches FILL's fragment-stage vec4.
        unsafe {
            self.bind_pipeline(pipeline);
            let graphics = &self.canvas.target.graphics;
            let functions = &graphics.functions;
            let command = self.canvas.slot.command;
            (functions.push)(
                command,
                graphics.layout,
                VK_SHADER_STAGE_FRAGMENT_BIT,
                0,
                size_of::<[f32; 4]>() as u32,
                rgba.as_ptr().cast(),
            );
            (functions.draw)(command, QUAD_VERTEX_COUNT, 1, 0, 0);
        }

        Ok(())
    }
}
