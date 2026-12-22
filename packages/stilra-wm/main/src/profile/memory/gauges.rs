//! One observation and its measurement basis. Categories may overlap.
use std::io::{self, Write};
use stilra_trace::profile::json_string;

#[derive(Clone, Copy)]
pub(super) struct SurfaceIdentity {
    pub map_generation: u64,
    pub commit_generation: u64,
    pub mapped: bool,
    pub lazy: bool,
}

impl From<&crate::state::Surface> for SurfaceIdentity {
    fn from(surface: &crate::state::Surface) -> Self {
        Self {
            map_generation: surface.map_generation,
            commit_generation: surface.commit_generation,
            mapped: surface.mapped,
            lazy: surface.image.upload.lazy,
        }
    }
}

pub(super) struct Gauge {
    pub name: &'static str,
    pub basis: &'static str,
    pub owner: (&'static str, u32),
    pub bytes: usize,
    pub size: (i32, i32),
    pub traced: bool,
    pub surface: Option<SurfaceIdentity>,
}

impl Gauge {
    pub fn new(
        name: &'static str,
        basis: &'static str,
        owner: (&'static str, u32),
        bytes: usize,
        size: (i32, i32),
    ) -> Self {
        Self {
            name,
            basis,
            owner,
            bytes,
            size,
            traced: true,
            surface: None,
        }
    }

    pub fn detail(mut self) -> Self {
        self.traced = false;
        self
    }

    pub fn identify(&mut self, surfaces: &[(u32, SurfaceIdentity)]) {
        if self.owner.0 == "surface" {
            if let Ok(index) = surfaces.binary_search_by_key(&self.owner.1, |(id, _)| *id) {
                self.surface = Some(surfaces[index].1);
            } else if self.name == "memory:Surface Vulkan texture" {
                // Reserved renderer IDs and textures outliving a surface have no
                // current surface generation. Keep the legacy label, not that ownership.
                self.owner.0 = "renderer_texture";
            }
        }
    }

    pub fn write(&self, out: &mut impl Write) -> io::Result<()> {
        out.write_all(br#"{"name":"#)?;
        json_string(out, self.name)?;
        out.write_all(br#","basis":"#)?;
        json_string(out, self.basis)?;
        out.write_all(br#","owner_kind":"#)?;
        json_string(out, self.owner.0)?;
        write!(
            out,
            r#","owner_id":{},"bytes":{},"width":{},"height":{}"#,
            self.owner.1,
            self.bytes,
            self.size.0.max(0),
            self.size.1.max(0)
        )?;
        if let Some(surface) = self.surface {
            write!(
                out,
                r#","map_generation":{},"commit_generation":{},"mapped":{},"lazy":{}"#,
                surface.map_generation, surface.commit_generation, surface.mapped, surface.lazy
            )?;
        }
        out.write_all(b"}")
    }
}
