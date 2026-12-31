//! Properties dialog UI, tabs, permission editor, checksums, and recursive watch.

#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::let_underscore_must_use,
        reason = "tests assert via unwrap and clean up fixtures"
    )
)]

mod actions;
mod copy;
mod dialog;
mod eases;
mod pages;
mod picker;
mod tabs;
mod watch;
mod worker;

pub use actions::{Action, PointerOutcome};
pub use copy::Field as CopyField;
pub use watch::Watch;
pub use worker::{RefreshRequest, ReplyOutcome};

use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use files_ops::properties::{Properties, PropertyLease};
use stilra_app::{
    DamageSurface, Size,
    ui::{Damage, Text, TextEdit, Theme, widgets::Widgets},
    wl::{self, Error},
};
use stilra_os_files::file_usage::Usage;

pub const SIZE: Size = Size::new(568, 648);
pub const TABS: &[&str] = &["General", "Permissions", "Details", "Storage"];

pub struct Dialog {
    pub id: u64,
    pub role: wl::Window,
    target: DamageSurface,
    size: Size,
    normal_height: u32,
    configured: bool,
    damage: Damage,
    motion: stilra_app::pointer::Motion,
    frost: stilra_app::FrostRegion,
    state: State,
}

impl Dialog {
    pub fn new(id: u64, role: wl::Window, scale: wl::SurfaceScale, paths: Vec<PathBuf>) -> Self {
        Self {
            id,
            role,
            target: DamageSurface::new(Some(scale)),
            size: SIZE,
            normal_height: SIZE.height,
            configured: false,
            damage: Damage::default(),
            motion: Default::default(),
            frost: Default::default(),
            state: State::new(paths),
        }
    }

    pub fn title_for(paths: &[PathBuf]) -> String {
        match paths {
            [path] => format!("{} Properties", filename(path)),
            _ => format!("{} items Properties", paths.len()),
        }
    }

    pub fn paths(&self) -> &[PathBuf] {
        &self.state.paths
    }

    pub fn set_tab(&mut self, tab: usize) {
        self.state.tab = tab;
    }

    pub fn configure(&mut self, size: Size) {
        self.configured = true;

        if size.width > 0 {
            self.size.width = size.width;
        }

        if size.height > 0 && self.state.tab != 2 {
            self.normal_height = size.height;
        }

        self.invalidate();
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "paint borrows narrow App sub-fields directly without coupling to App"
    )]
    pub fn paint<D>(
        &mut self,
        text: &mut Text,
        theme: &Theme,
        shapes: &mut stilra_app::ui::Shapes,
        shm: &wl::wayland_client::protocol::wl_shm::WlShm,
        queue: &wl::wayland_client::QueueHandle<D>,
        frost_mgr: &stilra_app::Frost,
        zone: &stilra_time::TimeZone,
        translucent: bool,
        animate: bool,
        focused: bool,
    ) -> Result<Option<(&'static str, u32)>, Error>
    where
        D: 'static
            + wl::wayland_client::Dispatch<
                wl::wayland_client::protocol::wl_shm_pool::WlShmPool,
                (),
            > + wl::wayland_client::Dispatch<
                wl::wayland_client::protocol::wl_buffer::WlBuffer,
                Arc<wl::BufferData>,
            > + wl::wayland_client::Dispatch<
                wl::wayland_client::protocol::wl_callback::WlCallback,
                wl::FrameTicket,
            > + wl::wayland_client::Dispatch<
                wl::wayland_client::protocol::wl_region::WlRegion,
                (),
            > + wl::wayland_client::Dispatch<
                wl::wayland_protocols::ext::background_effect::v1::client::ext_background_effect_surface_v1::ExtBackgroundEffectSurfaceV1,
                (),
            >,
{
        if !self.configured {
            return Ok(None);
        }

        // Every tab keeps the window's height; Details grows it only when its rows need more.
        self.size.height = if self.state.tab == 2 {
            let error_height = if self.state.error.is_some() { 24 } else { 0 };
            let details = (205 + self.state.details_height() + error_height) as u32;
            details.max(self.normal_height)
        } else {
            self.normal_height
        };
        let frame = self.frame().with_glass(translucent);

        if animate && self.motion.frame_due() {
            self.invalidate();
        }

        let now = stilra_sys::time::monotonic_ns();
        self.state.pointer_sample = if animate {
            self.motion.sample(now)
        } else {
            u64::MAX
        };
        let (scrolled, scrolling) = self.state.tick_pickers(animate, now);
        let easing = self.state.sync_eases(now) && animate;

        if scrolled {
            self.invalidate();
        }

        let state = &self.state;
        let motion = &mut self.motion;
        let surface = self.role.surface();
        let widgets = Widgets::new(text, theme, shapes);
        let result = self.target.paint_frosted_widgets(
            (self.role.surface(), self.size),
            (shm, queue),
            (&mut self.damage, widgets),
            (frost_mgr, &mut self.frost),
            |brush| {
                if state.pointer_sample != u64::MAX {
                    motion.present(&state.pointer, now, surface, queue);
                }

                state.paint(brush, frame, zone, focused);
            },
        )?;

        let painted = result.map(|_| (TABS[state.tab], self.size.height));

        // Frames keep coming only while a picker glides; a resting list costs none.
        self.motion
            .keep(scrolling || easing, self.role.surface(), queue);

        Ok(painted)
    }
}

/// A selection snapshot lives for the lifetime of its transient.
pub(crate) struct State {
    paths: Vec<PathBuf>,
    token: u64,
    stop: Arc<AtomicBool>,
    lease: Option<PropertyLease>,
    data: Option<Box<Properties>>,
    usage: Usage,
    work: Work,
    tab: usize,
    name: TextEdit,
    editing_name: bool,
    name_hover: bool,
    pointer: stilra_app::ui::interact::PointerFeedback<actions::Target>,
    pointer_sample: u64,
    copy: copy::Copies,
    eases: eases::Eases,
    changed_mask: u32,
    mode: u32,
    recursive: bool,
    picker: Option<picker::Picker>,
    account_picker: Option<picker::AccountPicker>,
    scroll_feed: stilra_app::ScrollFeed,
    checksums: [Option<String>; 2],
    checksum_pending: Option<usize>,
    storage_index: usize,
    error: Option<String>,
}

#[derive(Default)]
struct Work {
    scanning: bool,
    editing: bool,
    refresh_pending: bool,
}

impl Drop for State {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl State {
    /// Stops older reads and scans once the lane took an edit; the dialog then follows the
    /// edit's own flag, so closing it stops a running checksum too.
    fn restart_work(&mut self, own_stop: Option<Arc<AtomicBool>>) {
        self.stop.store(true, Ordering::Relaxed);

        if let Some(stop) = own_stop {
            self.stop = stop;
        }
    }

    fn new(paths: Vec<PathBuf>) -> Self {
        let name = match paths.as_slice() {
            [path] => filename(path),
            _ => format!("{} items", paths.len()),
        };

        Self {
            paths,
            token: 0,
            stop: Arc::default(),
            lease: None,
            data: None,
            usage: Usage::default(),
            work: Work::default(),
            tab: 0,
            name: TextEdit::new(name, 0),
            editing_name: false,
            name_hover: false,
            pointer: Default::default(),
            pointer_sample: 0,
            copy: Default::default(),
            eases: Default::default(),
            changed_mask: 0,
            mode: 0,
            recursive: false,
            picker: None,
            account_picker: None,
            scroll_feed: Default::default(),
            checksums: Default::default(),
            checksum_pending: None,
            storage_index: 0,
            error: None,
        }
    }

    fn title(&self) -> String {
        Dialog::title_for(&self.paths)
    }

    fn bit(&self, mask: u32) -> Option<bool> {
        if self.changed_mask & mask == mask {
            return Some(self.mode & mask != 0);
        }

        let data = self.data.as_ref()?;
        let mut states = data
            .entries
            .iter()
            .filter(|entry| entry.link.is_none())
            .map(|entry| {
                (((entry.mode & !self.changed_mask) | (self.mode & self.changed_mask)) & mask) != 0
            });
        let first = states.next()?;

        states.all(|state| state == first).then_some(first)
    }

    fn toggle(&mut self, mask: u32) {
        let enable = self.bit(mask) != Some(true);
        self.changed_mask |= mask;
        self.mode = if enable {
            self.mode | mask
        } else {
            self.mode & !mask
        };
    }
}

pub(crate) fn filename(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}
