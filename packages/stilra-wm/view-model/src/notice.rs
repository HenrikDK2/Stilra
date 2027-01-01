//! The launcher and terminal commands and the banner telling the user of a problem. No
//! `State`.

use std::io;
use std::path::Path;

pub struct Notice {
    pub duration_ns: u64,
    pub timer: stilra_sys::event::Timer,
    pub programs: [String; 2],
    pub path: String,
    pub previous: Option<Option<crate::overlay::Banner>>,
}

impl Notice {
    pub fn new() -> io::Result<Self> {
        Ok(Self {
            duration_ns: 3_000_000_000,
            timer: stilra_sys::event::Timer::new()?,
            programs: Default::default(),
            path: String::new(),
            previous: None,
        })
    }

    pub fn watch(
        &self,
        poll: &stilra_sys::event::Poll,
        config: Option<&stilra_config::WatchedConfig>,
    ) -> io::Result<()> {
        self.timer.watch(poll, 10)?;

        if let Some(w) = config {
            w.register(poll, 8)?;
        }

        Ok(())
    }

    pub fn configure(&mut self, terminal: String, launcher: String, path: Option<&Path>) {
        self.programs = [launcher, terminal];
        self.path = path.map_or_else(
            || "$XDG_CONFIG_HOME/stilra/config".into(),
            |p| p.display().to_string(),
        );
    }
}
