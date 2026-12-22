use std::{io, path::Path};

use crate::Runtime;

/// Default file contents and validation for a complete application snapshot.
pub trait Config: Sized {
    const DEFAULT_FILE: &'static str;
    fn parse(source: &str) -> io::Result<Self>;
}

impl<'a, M: 'static> Runtime<'a, M> {
    /// Apply a loaded snapshot when a prepared configuration watch reports a change.
    pub fn watch_config<T: 'a>(
        &mut self,
        watch: Option<stilra_config::WatchedConfig>,
        mut load: impl FnMut(&Path) -> T + 'a,
        mut apply: impl FnMut(&mut M, T) + 'a,
    ) -> io::Result<()> {
        let Some(watch) = watch else {
            return Ok(());
        };

        self.on_readable(watch, move |model, watch| {
            if let Some(snapshot) = watch.on_ready(&mut load)? {
                apply(model, snapshot);
            }

            Ok(true)
        })
    }
}
