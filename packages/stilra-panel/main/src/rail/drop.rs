//! Dock drop policy and its bridge to the panel's Wayland runtime.

mod protocol;
mod reorder;

use crate::{Content, Result, State, rail::pin::Edit};
use std::{
    path::{Path, PathBuf},
    sync::mpsc::Sender,
};

use panel_rail_tray::pin_watch::Pins;
use stilra_desktop::{DroppedApp, report_pin_failure};
use stilra_icons::PixelIcon;
use stilra_wlclient::{Globals, data_transfer::Transfers, monotonic_ns};

use wayland_client::protocol::{
    wl_data_device::WlDataDevice,
    wl_data_device_manager::{DndAction, WlDataDeviceManager},
    wl_data_offer::WlDataOffer,
    wl_data_source::WlDataSource,
};

pub(crate) use panel_rail::drop::{Artwork, DOCK_TILE, Item, URI_LIST};

struct Press {
    output: u32,
    key: String,
    at: (i32, i32),
    serial: u32,
}

struct Hover {
    offer: WlDataOffer,
    serial: u32,
    output: u32,
    at: (i32, i32),
    item: Option<Item>,
    slot: Option<usize>,
    accepted: bool,
}

struct Placement {
    output: u32,
    before: Option<String>,
}

enum Job {
    Preview(u32, Vec<u8>),
    Install(Placement, DroppedApp),
    InstallImage(Placement, PathBuf, String),
}

enum Reply {
    Preview(u32, Option<(DroppedApp, Option<stilra_image::Image>)>),
    Installed(Placement, std::io::Result<String>),
}

pub(crate) struct DockDrop {
    manager: WlDataDeviceManager,
    device: Option<WlDataDevice>,
    transfers: Transfers<u32>,
    jobs: Sender<Job>,
    press: Option<Press>,
    source: Option<(WlDataSource, String)>,
    hover: Option<Hover>,
    ready: Option<(Placement, String)>,
    installing: bool,
    // None when the panel has no configuration writeback path.
    motion: Option<crate::config::DockMotion>,
}

impl State {
    pub(crate) fn prepare_menu_pin(&mut self, output: u32, path: PathBuf, app_id: String) {
        if let Some(drop) = &mut self.dock_drop
            && !drop.installing
            && drop.ready.is_none()
        {
            let placement = Placement {
                output,
                before: None,
            };

            drop.install(Job::InstallImage(placement, path, app_id));
        }
    }

    /// Call after every other file watch.
    pub(crate) fn watch_pins(&mut self, runtime: &mut stilra_app::Runtime<'_, Self>) -> Result<()> {
        self.pins = Some(Pins::watch(runtime, |state: &mut Self| &mut state.pins)?);
        Ok(())
    }

    pub(crate) fn setup_dock_drop(
        &mut self,
        runtime: &mut stilra_app::Runtime<'_, Self>,
        globals: &Globals,
        motion: Option<crate::config::DockMotion>,
    ) -> Result<()> {
        let queue = runtime.queue();
        let Ok(manager) = globals.bind_range::<WlDataDeviceManager, _>(&queue, 3..=3) else {
            return Ok(());
        };

        let transfers = Transfers::new(64 * 1024)?;
        runtime.on_readable(transfers.readiness(), |state: &mut Self, _| {
            if let Some(drop) = &mut state.dock_drop {
                while let Some((serial, result)) = drop.transfers.ready()? {
                    if drop
                        .hover
                        .as_ref()
                        .is_some_and(|hover| hover.serial == serial)
                        && let Ok(bytes) = result
                    {
                        drop.jobs
                            .send(Job::Preview(serial, bytes))
                            .map_err(std::io::Error::other)?;
                    }
                }
            }

            Ok(true)
        })?;
        let jobs = stilra_app::worker(
            runtime,
            "panel-dock-drop",
            process,
            |state: &mut Self, reply| {
                state.dock_drop_reply(reply);
                Ok(())
            },
        )?;
        self.dock_drop = Some(DockDrop {
            device: self
                .seat
                .wl_seat()
                .map(|seat| manager.get_data_device(seat, &queue, protocol::Device)),
            manager,
            transfers,
            jobs,
            press: None,
            source: None,
            hover: None,
            ready: None,
            installing: false,
            motion,
        });

        Ok(())
    }

    fn dock_drop_reply(&mut self, reply: Reply) {
        let Some(drop) = &mut self.dock_drop else {
            return;
        };

        match reply {
            Reply::Preview(serial, item) => {
                if let Some(hover) = drop.hover.as_mut().filter(|hover| hover.serial == serial) {
                    hover.item = item.map(|(app, image)| {
                        let artwork = Artwork {
                            icon: app.icon.clone().unwrap_or_default(),
                            pixels: image.and_then(PixelIcon::from_image),
                            show_add_badge: true,
                        };

                        Item::File(app, artwork)
                    });
                }
            }
            Reply::Installed(placement, result) => {
                drop.installing = false;

                match result {
                    Ok(key) => drop.ready = Some((placement, key)),
                    Err(_) => {
                        if let Some(screen) = self.screens.get_mut(placement.output) {
                            screen.close_dock_gap(monotonic_ns());
                        }
                    }
                }
            }
        }
    }

    pub(crate) fn advance_dock_drop(
        &mut self,
        content: &mut Content,
        path: Option<&Path>,
        monotonic_now_ns: u64,
    ) -> Option<u64> {
        if let Some(pins) = &mut self.pins {
            let bookmarks = content.config.dock.as_deref().unwrap_or_default();
            self.desktop.changed |= pins.sync(&mut content.dock, bookmarks);
        }

        if let Some(drop) = &mut self.dock_drop {
            drop.motion = path.map(|_| content.config.dock_motion);
        }

        self.sync_dock_target(monotonic_now_ns);

        let monotonic_deadline_ns = self
            .screens
            .iter_mut()
            .filter_map(|(_, screen)| screen.sample_dock_gap(monotonic_now_ns))
            .min();

        if let Some(drop) = &mut self.dock_drop
            && monotonic_deadline_ns.is_none()
            && let Some((placement, key)) = drop.ready.take()
        {
            if let Some(screen) = self.screens.get_mut(placement.output) {
                screen.reset_dock_gap();
            }

            self.edit_pin(
                content,
                path,
                placement.output,
                Edit::Insert {
                    key,
                    before: placement.before,
                },
            );
        }

        monotonic_deadline_ns
    }
}

fn process(job: Job) -> Reply {
    match job {
        Job::Preview(serial, bytes) => {
            let paths = stilra_os::file_uri::decode_list(&bytes);

            let item = if let [path] = paths.as_slice() {
                DroppedApp::prepare(path).ok().map(|app| {
                    let image = app.artwork.as_deref().and_then(PixelIcon::decode_png);

                    (app, image)
                })
            } else {
                None
            };
            Reply::Preview(serial, item)
        }
        Job::Install(placement, app) => Reply::Installed(
            placement,
            app.install().inspect_err(|error| report_pin_failure(error)),
        ),
        Job::InstallImage(placement, path, app_id) => Reply::Installed(
            placement,
            DroppedApp::prepare_app_image(&path, &app_id)
                .and_then(DroppedApp::install)
                .inspect_err(|error| report_pin_failure(error)),
        ),
    }
}

impl DockDrop {
    fn install(&mut self, job: Job) {
        self.installing = self.jobs.send(job).is_ok();
        if !self.installing {
            stilra_log::warn!("app", "dock installation worker unavailable");
        }
    }
}

#[cfg(test)]
mod tests;
