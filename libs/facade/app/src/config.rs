use std::{
    fs, io,
    os::fd::{AsFd, BorrowedFd},
    path::{Path, PathBuf},
};

use stilra_sys::inotify::Watch;

use crate::{Action, App, Runtime, Service};

/// Default file contents and validation for a complete application snapshot.
pub trait Config: Sized {
    const DEFAULT_FILE: &'static str;
    fn parse(source: &str) -> io::Result<Self>;
}

/// Apply a valid snapshot at startup and after changes to its file.
pub trait ConfigModel<T> {
    fn configured(&mut self, config: T) -> Action;
}

struct Subscription<T> {
    path: PathBuf,
    watch: Watch,
    initial: Option<T>,
}

impl<T> AsFd for Subscription<T> {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.watch.as_fd()
    }
}

impl<T: Config, M: ConfigModel<T>> Service<M> for Subscription<T> {
    fn start(&mut self, model: &mut M) -> io::Result<()> {
        if let Some(initial) = self.initial.take() {
            model.configured(initial);
        }

        Ok(())
    }

    fn ready(&mut self, model: &mut M) -> io::Result<Action> {
        if self.watch.changed()? {
            match fs::read_to_string(&self.path).and_then(|source| T::parse(&source)) {
                Ok(snapshot) => return Ok(model.configured(snapshot)),
                Err(error) => stilra_log::warn!("config", "{}: {error}", self.path.display()),
            }
        }

        Ok(Action::Keep)
    }
}

impl<'a, S> App<'a, S> {
    /// Create defaults, validate the initial file, and watch atomic replacements.
    pub fn config<T: Config, M: ConfigModel<T>>(
        self,
        path: impl AsRef<Path>,
    ) -> io::Result<App<'a, (S, impl Service<M>)>> {
        let path = path.as_ref().to_owned();
        stilra_config::create_default(&path, T::DEFAULT_FILE)?;
        let watch = Watch::new(&path)?;
        let initial = T::parse(&fs::read_to_string(&path)?)?;
        crate::profiling::phase("startup:config");
        Ok(self.attach(Subscription {
            path,
            watch,
            initial: Some(initial),
        }))
    }
}

impl<'a, M: 'static> Runtime<'a, M> {
    /// Apply a loaded snapshot when a prepared configuration watch reports a change.
    pub fn watch_config<T: 'a>(
        &mut self,
        watch: Option<stilra_config::WatchedConfig>,
        mut load: impl FnMut(&Path) -> T + 'a,
        mut apply: impl FnMut(&mut M, T) + 'a,
    ) -> Result<(), std::io::Error> {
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
