//! Dock drop policy and its bridge to the panel's Wayland runtime.

mod protocol;
mod reorder;

use crate::{Content, Result, State, rail::pin::Edit};
use std::{
    path::{Path, PathBuf},
    sync::mpsc::Sender,
};

use stilra_desktop::DroppedApp;
use stilra_icons::PixelIcon;
use stilra_ui::{Rect, widgets::InsertGap};
use stilra_wlclient::{Globals, data_transfer::Transfers, monotonic_ns};

use wayland_client::protocol::{
    wl_data_device::WlDataDevice,
    wl_data_device_manager::{DndAction, WlDataDeviceManager},
    wl_data_offer::WlDataOffer,
    wl_data_source::WlDataSource,
};

const URI_LIST: &str = "text/uri-list";
const DOCK_TILE: &str = "application/x-stilra-dock-tile";

#[derive(Clone)]
pub(crate) struct Artwork {
    pub icon: String,
    pub pixels: Option<PixelIcon>,
    pub show_add_badge: bool,
}

#[derive(Default)]
pub(crate) struct Preview {
    pub gap: InsertGap,
    pub art: Option<Artwork>,
    pub ghost: Option<Rect>,
    pub animate: bool,
}

struct Press {
    output: u32,
    key: String,
    at: (i32, i32),
    serial: u32,
}

pub(crate) enum Item {
    Tile(String),
    File(DroppedApp, Artwork),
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

    pub(crate) fn setup_dock_drop(
        &mut self,
        runtime: &mut stilra_app::Runtime<'_, Self>,
        globals: &Globals,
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
                    Err(error) => {
                        stilra_log::warn!("app", "dock pin: {error}");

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
        if let Some(drop) = &mut self.dock_drop
            && let Some(hover) = &mut drop.hover
        {
            let screen = self.screens.get_mut(hover.output);
            let target = hover
                .item
                .as_ref()
                .zip(screen.as_ref())
                .and_then(|(item, screen)| screen.dock_slot(hover.at, item.key()));
            hover.slot = target.map(|(slot, _)| slot).filter(|_| {
                path.is_some()
                    && !drop.installing
                    && drop.ready.is_none()
                    && protocol::copy(&hover.offer)
            });
            let accepted = hover.slot.is_some();

            if accepted != hover.accepted {
                hover.accepted = accepted;
                let item = hover.item.as_ref().filter(|_| accepted);
                hover
                    .offer
                    .accept(hover.serial, item.map(|item| item.mime().into()));
            }

            if let Some(screen) = screen {
                if let Some(slot) = hover.slot
                    && let Some((_, source)) = target
                    && let Some(item) = &hover.item
                {
                    screen.open_dock_gap(
                        slot,
                        source,
                        item,
                        monotonic_now_ns,
                        content.config.dock_motion,
                    );
                } else {
                    screen.close_dock_gap(monotonic_now_ns);
                }
            }
        }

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

impl Item {
    fn key(&self) -> &str {
        match self {
            Self::Tile(key) => key,
            Self::File(app, _) => &app.id,
        }
    }

    fn mime(&self) -> &'static str {
        match self {
            Self::Tile(_) => DOCK_TILE,
            Self::File(..) => URI_LIST,
        }
    }

    pub(crate) fn art(&self) -> Artwork {
        match self {
            Self::Tile(icon) => Artwork {
                icon: icon.clone(),
                pixels: None,
                show_add_badge: false,
            },
            Self::File(_, artwork) => artwork.clone(),
        }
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
        Job::Install(placement, app) => Reply::Installed(placement, app.install()),
        Job::InstallImage(placement, path, app_id) => Reply::Installed(
            placement,
            DroppedApp::prepare_app_image(&path, &app_id).and_then(DroppedApp::install),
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
