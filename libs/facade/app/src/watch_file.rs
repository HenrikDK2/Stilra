use crate::Runtime;
use std::{error::Error, path::Path};
use stilra_sys::inotify::Watch;

impl<'a, M: 'static> Runtime<'a, M> {
    /// Call back once per ready batch when the file is written or replaced.
    /// Pass no path to leave file watching disabled.
    pub fn watch_file(
        &mut self,
        path: Option<&'a Path>,
        mut changed: impl FnMut(&mut M, &Path) -> Result<(), Box<dyn Error>> + 'a,
    ) -> Result<(), Box<dyn Error>> {
        let Some(path) = path else {
            return Ok(());
        };

        self.on_readable(Watch::new(path)?, move |model, watch| {
            if watch.changed()? {
                changed(model, path)?;
            }

            Ok(true)
        })
    }
}
