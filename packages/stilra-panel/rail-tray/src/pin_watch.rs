//! Keeps pinned tiles true to their files: a worker checks them when the file
//! system or the mounts change, and the main loop marks the missing ones. The
//! launch itself runs here too, off the event loop.

use std::{collections::HashMap, fs::File, path::PathBuf, sync::mpsc::Sender};

use stilra_desktop_entries::{AppGroups, DesktopEntry, PinWatcher, report_launch_failure};

type Targets = Vec<(String, PathBuf)>;
type Missing = HashMap<String, PathBuf>;

pub struct Pins {
    /// New targets, or `None` to check the last ones again.
    jobs: Sender<Option<Targets>>,
    missing: Option<Missing>,
    /// The bookmarks or installed apps changed since the targets were sent.
    pub stale: bool,
}

impl Pins {
    /// Starts the worker; `slot` is where the model keeps the returned value.
    pub fn watch<M: 'static>(
        runtime: &mut stilra_app::Runtime<'_, M>,
        slot: fn(&mut M) -> &mut Option<Pins>,
    ) -> std::io::Result<Self> {
        let mut watcher = PinWatcher::new()?;
        let events = watcher.events();
        let mut targets = Vec::new();
        let jobs = stilra_app::worker(
            runtime,
            "panel-pins",
            move |next: Option<Targets>| {
                if let Some(next) = next {
                    targets = next;
                }

                watcher.check(&targets)
            },
            move |model: &mut M, missing| {
                if let Some(pins) = slot(model) {
                    pins.missing = Some(missing);
                }
                Ok(())
            },
        )?;

        let changed = jobs.clone();
        runtime.on_readable(events, move |_, events| {
            events.drain(|_| {})?;
            changed.send(None).map_err(std::io::Error::other)?;
            Ok(true)
        })?;

        // A drive mounted or unmounted raises no directory event.
        let mounted = jobs.clone();
        runtime.on_priority(File::open("/proc/self/mountinfo")?, move |_, _| {
            mounted.send(None).map_err(std::io::Error::other)?;
            Ok(true)
        })?;

        Ok(Self {
            jobs,
            missing: None,
            stale: true,
        })
    }

    /// Sends changed targets to the worker and applies what it found. `true`
    /// when a tile changed.
    pub fn sync(&mut self, dock: &mut AppGroups, bookmarks: &[String]) -> bool {
        if std::mem::take(&mut self.stale)
            && self.jobs.send(Some(dock.pin_targets(bookmarks))).is_err()
        {
            stilra_log::warn!("app", "panel: pinned file checks stopped");
        }

        self.missing
            .take()
            .is_some_and(|missing| dock.set_missing(missing))
    }
}

/// Opens `entry` on its own thread, because reading its file can block, and calls
/// `started` with its app ID once it runs. A failure is shown to the user.
pub fn start_app(
    entry: DesktopEntry,
    token: Option<String>,
    started: impl FnOnce(&str) + Send + 'static,
) {
    let name = entry.name.clone();
    let spawned = std::thread::Builder::new()
        .name("app-launch".into())
        .spawn(move || match entry.open() {
            Ok(mut launch) => {
                if let Some(token) = &token {
                    launch = launch.activation_token(token);
                }

                match launch.spawn_independent() {
                    Ok(()) => started(&entry.id),
                    Err(error) => report_launch_failure(&entry.name, error),
                }
            }
            Err(error) => report_launch_failure(&entry.name, error),
        });

    if let Err(error) = spawned {
        report_launch_failure(&name, error);
    }
}
