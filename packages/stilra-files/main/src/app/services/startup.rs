use files_app_ops::prelude::*;
use std::{fs::File, path::PathBuf};

use stilra_app::Runtime;

use super::{App, Direction, Priority, Result, TIME_ZONE_TOKEN, Task};

impl App {
    pub(super) fn start_browser(
        &mut self,
        runtime: &mut Runtime<'static, Self>,
        path: PathBuf,
        mounts: &mut File,
    ) -> Result<()> {
        self.update_mounts(mounts)?;
        self.navigate(path, Direction::Visit);
        self.queue_places();
        self.load_first_icons();
        self.prepare_text();
        self.lookup_archiver();
        self.lanes
            .load(TIME_ZONE_TOKEN, None, Priority::Visible, Task::TimeZone);
        self.register_flash(runtime)?;
        self.register_network(runtime);
        self.register_lan(runtime);
        self.register_owner_watch(runtime)?;
        self.register_devices(runtime);
        self.watch_transfers(runtime)
    }
}
