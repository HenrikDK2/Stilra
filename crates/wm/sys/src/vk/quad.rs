use super::{Area, Paint};
use crate::shaders;
use std::io::{Error, Result};
use std::ptr::{from_ref, null};

impl Paint<'_> {
    pub fn blit(&mut self, id: u32, viewport: Area, scissor: Area, opacity: f32) -> Result<()> {
        self.textured(id, viewport, scissor, None, opacity)
    }

    pub fn rounded(
        &mut self,
        id: u32,
        viewport: Area,
        scissor: Area,
        style: shaders::Rounded,
    ) -> Result<()> {
        self.textured(id, viewport, scissor, Some(style), 1.0)
    }

    fn textured(
        &mut self,
        id: u32,
        viewport: Area,
        scissor: Area,
        style: Option<shaders::Rounded>,
        opacity: f32,
    ) -> Result<()> {
        self.set_area(viewport, scissor)?;
        let c = &self.canvas;
        let texture = c
            .textures
            .get(&id)
            .ok_or_else(|| Error::other("unknown texture"))?;
        let graphics = &c.target.graphics;
        let f = &graphics.functions;
        let cmd = c.slot.command;
        let (index, len, ptr) = match &style {
            Some(style) => (2, size_of_val(style), from_ref(style).cast()),
            None => (1, size_of_val(&opacity), from_ref(&opacity).cast()),
        };
        // SAFETY: view, set, sampler, push range and pipeline share the canvas layout.
        // Shader payload lives through recording, texture lives through completion.
        unsafe {
            (f.bind_pipeline)(cmd, 0, graphics.pipelines[index]);
            (f.bind_set)(cmd, 0, graphics.layout, 0, 1, &texture.set, 0, null());
            (f.push)(cmd, graphics.layout, 16, 0, len as u32, ptr);
            (f.draw)(cmd, 4, 1, 0, 0);
        }
        Ok(())
    }
}
