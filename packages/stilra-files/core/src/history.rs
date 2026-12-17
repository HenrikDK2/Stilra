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

    /// Keeps at most `limit` entries, dropping the oldest; the current position moves with them.
    pub fn trim(&mut self, limit: usize) {
        let excess = self.paths.len().saturating_sub(limit.max(1));
        let excess = excess.min(self.current);
        if excess > 0 {
            self.paths.drain(..excess);
            self.current -= excess;
            self.paths.shrink_to(self.paths.len());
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trim_drops_oldest_and_keeps_position() {
        let mut history = History::new("/0".into());
        for index in 1..10 {
            history.visit(format!("/{index}").into());
        }
        history.trim(4);
        assert_eq!(history.path(), Path::new("/9"));
        assert_eq!(history.back(), Some(Path::new("/8")));
        history.go_back();
        history.go_back();
        history.go_back();
        assert_eq!(history.path(), Path::new("/6"));
        assert_eq!(history.back(), None);
        assert_eq!(history.forward(), Some(Path::new("/7")));
    }
}
