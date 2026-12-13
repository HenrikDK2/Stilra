//! A cloud stress fixture can keep the immutable, unanimated scene on reclaimable disk pages.
use crate::{MAX_DIMENSION, Result, content};
use std::{env, fs::File, io, os::unix::fs::FileExt, path::Path, rc::Rc};

pub(super) fn scratch_dir(kind: &str, animate: bool, dmabuf: bool) -> Option<&'static Path> {
    if animate || dmabuf || kind != "terminal" {
        return None;
    }

    let enabled = stilra_sys::fixture_var!("STILRA_STRESS_DISK_ATLAS");
    stress_filler(enabled.as_deref(), env::args().skip(1))
        .then_some(Path::new("/workspace/.target"))
}

fn stress_filler(enabled: Option<&std::ffi::OsStr>, args: impl Iterator<Item = String>) -> bool {
    enabled.is_some_and(|value| value == "1") && args.eq(["surface", "still", "stress"])
}

enum Pixels {
    Resident(Vec<u8>),
    Scratch(File),
}

/// Pre-rendered scene taller than the surface; frames scroll through its rows.
pub(crate) struct Atlas {
    pixels: Pixels,
    pub(super) width: usize,
    rows: usize,
}

impl Atlas {
    pub(super) fn fit(
        previous: Option<&Rc<Self>>,
        kind: &str,
        width: usize,
        height: usize,
        scroll: usize,
        scratch: Option<&Path>,
    ) -> Result<Rc<Self>> {
        let rows = height + scroll;

        if let Some(atlas) = previous.filter(|atlas| atlas.width >= width && atlas.rows >= rows) {
            return Ok(Rc::clone(atlas));
        }

        // Grow geometrically so a continuous resize can keep using the same pixels.
        let width = previous.map_or(width, |atlas| {
            (atlas.width * 2).min(MAX_DIMENSION as usize).max(width)
        });
        let rows = previous.map_or(rows, |atlas| {
            (atlas.rows * 2)
                .min(MAX_DIMENSION as usize + scroll)
                .max(rows)
        });
        let mut pixels = Vec::with_capacity(width * rows * 4);
        content::draw(&mut pixels, kind, width, rows, content::seed()?, "rgb")?;
        let pixels = if let Some(directory) = scratch {
            let file = stilra_sys::fs::scratch_file(directory)?;
            file.write_all_at(&pixels, 0)?;
            Pixels::Scratch(file)
        } else {
            Pixels::Resident(pixels)
        };

        Ok(Rc::new(Self {
            pixels,
            width,
            rows,
        }))
    }

    pub(super) fn initial(&self, len: usize) -> io::Result<Vec<u8>> {
        match &self.pixels {
            Pixels::Resident(pixels) => Ok(pixels[..len].to_vec()),
            Pixels::Scratch(file) => {
                let mut initial = vec![0; len];
                file.read_exact_at(&mut initial, 0)?;
                Ok(initial)
            }
        }
    }

    pub(super) fn animated_pixels(&self) -> &[u8] {
        match &self.pixels {
            Pixels::Resident(pixels) => pixels,
            Pixels::Scratch(_) => unreachable!("only still stress fillers use scratch files"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffers::{draw_prompt, draw_shadow};

    #[test]
    fn only_explicitly_enabled_still_stress_fillers_use_disk() {
        let args = |s: &str| {
            s.split_whitespace()
                .map(str::to_owned)
                .collect::<Vec<_>>()
                .into_iter()
        };
        let enabled = Some(std::ffi::OsStr::new("1"));
        assert!(stress_filler(enabled, args("surface still stress")));
        assert!(!stress_filler(None, args("surface still stress")));
        assert!(!stress_filler(
            Some("0".as_ref()),
            args("surface still stress")
        ));
        for s in [
            "surface still",
            "surface animate stress",
            "surface still fullscreen",
        ] {
            assert!(!stress_filler(enabled, args(s)));
        }
        assert!(scratch_dir("video", false, false).is_none());
        assert!(scratch_dir("terminal", true, false).is_none());
        assert!(scratch_dir("terminal", false, true).is_none());
    }

    #[test]
    fn static_shm_initial_bytes_match_across_resizes_with_and_without_shadows() {
        let temp = env::temp_dir();
        let mut previous = None;
        let mut previous_disk = None;
        for (w, h) in [(56, 48), (35, 40), (57, 48), (35, 97), (52, 33)] {
            let ram = Atlas::fit(previous.as_ref(), "terminal", w, h, 0, None).unwrap();
            let disk =
                Atlas::fit(previous_disk.as_ref(), "terminal", w, h, 0, Some(&temp)).unwrap();
            assert!(matches!(disk.pixels, Pixels::Scratch(_)));
            assert_eq!((ram.width, ram.rows), (disk.width, disk.rows));
            let stride = ram.width * 4;
            for shadow in [false, true] {
                let initial = |atlas: &Atlas| {
                    let mut pixels = atlas.initial(stride * h).unwrap();
                    draw_prompt(&mut pixels, stride, h);
                    if shadow {
                        draw_shadow(&mut pixels, atlas.width, (w as i32, h as i32));
                    }
                    pixels
                };
                assert_eq!(initial(&ram), initial(&disk));
            }
            previous = Some(ram);
            previous_disk = Some(disk);
        }
    }

    #[test]
    fn scratch_errors_do_not_select_another_mode() {
        let directory = env::temp_dir();
        let file = stilra_sys::fs::scratch_file(&directory).unwrap();
        let atlas = Atlas {
            pixels: Pixels::Scratch(file),
            width: 1,
            rows: 1,
        };
        assert_eq!(
            atlas.initial(4).unwrap_err().kind(),
            io::ErrorKind::UnexpectedEof
        );
        let invalid = directory.join("not-a-directory").join("missing");
        assert!(Atlas::fit(None, "terminal", 40, 35, 0, Some(&invalid)).is_err());
    }
}
