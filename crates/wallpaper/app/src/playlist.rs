use crate::options::Settings;
use shared_image::Mode;
use std::{collections::HashSet, io::Read, path::PathBuf};

pub struct Playlist {
    files: Vec<PathBuf>,
    index: usize,
    pub last: Option<PathBuf>,
    rng: u64,
    sorted: bool,
}

impl Playlist {
    #[expect(
        clippy::excessive_nesting,
        reason = "quality backlog: flatten nested branches"
    )]
    pub fn new(s: &Settings) -> Self {
        let mut files = Vec::new();
        if let Some(root) = &s.path
            && s.mode != Mode::Solid
        {
            if root.is_dir() {
                let mut dirs = vec![root.clone()];
                let mut visited = HashSet::new();
                while let Some(dir) = dirs.pop() {
                    if let Ok(path) = dir.canonicalize()
                        && visited.insert(path)
                        && let Ok(entries) = dir.read_dir()
                    {
                        for entry in entries.flatten() {
                            let p = entry.path();
                            if p.is_dir() {
                                dirs.push(p);
                            } else if p.is_file()
                                && p.extension().and_then(|v| v.to_str()).is_some_and(|s| {
                                    ["png", "jpg", "jpeg", "pgm", "ppm", "pnm"]
                                        .iter()
                                        .any(|e| s.eq_ignore_ascii_case(e))
                                })
                            {
                                files.push(p);
                            }
                        }
                    }
                }
            } else {
                files.push(root.clone());
            }
        }
        files.sort();
        let mut seed = [0; 8];
        let _ = std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut seed));
        Self {
            files,
            index: 0,
            last: None,
            rng: u64::from_ne_bytes(seed).max(1),
            sorted: s.sorted,
        }
    }

    pub fn multiple(&self) -> bool {
        self.files.len() > 1
    }

    #[expect(
        clippy::many_single_char_names,
        reason = "quality backlog: rename local bindings"
    )]
    pub fn next(
        &mut self,
        s: &Settings,
        w: usize,
        h: usize,
        mut resume: Option<PathBuf>,
    ) -> Result<Vec<u32>, String> {
        while !self.files.is_empty() {
            if let Some(index) = resume
                .take()
                .and_then(|p| self.files.binary_search(&p).ok())
            {
                self.index = index;
            } else if self.sorted {
                self.index %= self.files.len();
            } else {
                self.rng ^= self.rng << 13;
                self.rng ^= self.rng >> 7;
                self.rng ^= self.rng << 17;
                self.index = self.rng as usize % self.files.len();
                if self.multiple() && self.last.as_ref() == Some(&self.files[self.index]) {
                    self.index = (self.index + 1) % self.files.len();
                }
            }
            let p = &self.files[self.index];
            match std::fs::read(p)
                .map_err(|e| e.to_string())
                .and_then(|b| shared_image::decode(&b).map_err(String::from))
            {
                Ok(im) => {
                    self.last = Some(p.clone());
                    self.index += 1;
                    return shared_image::render(Some(&im), w, h, s.mode, s.color)
                        .map_err(String::from);
                }
                Err(e) => {
                    eprintln!("wallpaper: {}: {e}", p.display());
                    self.files.remove(self.index);
                }
            }
        }
        shared_image::render(None, w, h, Mode::Solid, s.color).map_err(String::from)
    }
}
