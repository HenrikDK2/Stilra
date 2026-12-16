use std::path::{Path, PathBuf};

/// Navigation history. Apply changes only after the loader opens the requested directory.
///
/// ```text
/// use files_core::History;
/// let mut history = History::new("/home".into());
/// history.visit("/tmp".into());
/// assert_eq!(history.back(), Some(std::path::Path::new("/home")));
/// ```
pub struct History {
    paths: Vec<PathBuf>,
    current: usize,
}

impl History {
    pub fn new(path: PathBuf) -> Self {
        Self {
            paths: vec![path],
            current: 0,
        }
    }

    pub fn path(&self) -> &Path {
        &self.paths[self.current]
    }

    pub fn back(&self) -> Option<&Path> {
        self.current
            .checked_sub(1)
            .map(|index| self.paths[index].as_path())
    }

    pub fn forward(&self) -> Option<&Path> {
        self.paths.get(self.current + 1).map(PathBuf::as_path)
    }

    pub fn visit(&mut self, path: PathBuf) {
        if self.path() != path {
            self.paths.truncate(self.current + 1);
            self.paths.push(path);
            self.current += 1;
        }
    }

    pub fn go_back(&mut self) {
        if self.current > 0 {
            self.current -= 1;
        }
    }

    pub fn go_forward(&mut self) {
        if self.current + 1 < self.paths.len() {
            self.current += 1;
        }
    }
}
