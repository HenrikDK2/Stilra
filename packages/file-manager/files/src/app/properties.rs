mod actions;
mod copy;
mod dialog;
mod eases;
mod pages;
mod picker;
mod tabs;
mod watch;
mod worker;

pub(super) use watch::Watch;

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
    ui::{Damage, TextEdit, widgets::Widgets},
    wl::{self, Error},
};

use stilra_os::file_usage::Usage;

use super::{App, menu::PopupMenu, window::Role};

const SIZE: Size = Size::new(568, 648);
const TABS: &[&str] = &["General", "Permissions", "Details", "Storage"];

pub(super) struct Dialog {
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

/// A selection snapshot lives for the lifetime of its transient.
struct State {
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
        match self.paths.as_slice() {
            [path] => format!("{} Properties", filename(path)),
            _ => format!("{} items Properties", self.paths.len()),
        }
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

fn filename(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

impl App {
    pub(super) fn show_properties(&mut self, path: PathBuf) {
        self.show_selection_properties(vec![path]);
    }

    pub(super) fn show_context_properties(&mut self, path: PathBuf) {
        let selected = self.selected_paths();

        if selected.contains(&path) {
            self.show_selection_properties(selected);
        } else {
            self.show_properties(path);
        }
    }

    pub(super) fn show_device_properties(&mut self, path: PathBuf) {
        self.show_properties(path);

        if let Some(dialog) = &mut self.properties {
            dialog.state.tab = 3;
        }
    }

    pub(super) fn show_selection_properties(&mut self, paths: Vec<PathBuf>) {
        if paths.is_empty()
            || self
                .properties
                .as_ref()
                .is_some_and(|dialog| dialog.state.paths == paths)
        {
            return;
        }

        self.menu = None;
        let id = PopupMenu::next_token();
        let state = State::new(paths);
        let title = state.title();
        let window = &self.window;
        let builder = wl::Window::builder()
            .parent(&window.role)
            .app_id("files")
            .title(&title)
            .min_size(Size::new(460, 220));
        let (role, scale) = window.shell.window(builder, Role::Properties(id));
        self.properties = Some(Dialog {
            id,
            role,
            target: DamageSurface::new(Some(scale)),
            size: SIZE,
            normal_height: SIZE.height,
            configured: false,
            damage: Damage::default(),
            motion: Default::default(),
            frost: Default::default(),
            state,
        });
        self.refresh_properties();
    }

    pub(super) fn configure_properties(&mut self, id: u64, size: Size) {
        if let Some(dialog) = self.properties.as_mut().filter(|dialog| dialog.id == id) {
            dialog.configured = true;

            if size.width > 0 {
                dialog.size.width = size.width;
            }

            if size.height > 0 && dialog.state.tab != 2 {
                dialog.normal_height = size.height;
            }

            dialog.invalidate();
        }
    }

    pub(super) fn damage_properties(&mut self, id: u64) {
        if let Some(dialog) = self.properties.as_mut().filter(|dialog| dialog.id == id) {
            dialog.invalidate();
        }
    }

    pub(super) fn close_properties(&mut self, id: u64) {
        if self
            .properties
            .as_ref()
            .is_some_and(|dialog| dialog.id == id)
        {
            self.properties = None;
            if let Err(error) = self.property_watch.command(Watch::close) {
                stilra_log::warn!("app", "files: Could not detach properties watch: {error}");
            }
        }
    }

    pub(super) fn paint_properties(&mut self) -> Result<(), Error> {
        let Some(dialog) = self.properties.as_mut().filter(|dialog| dialog.configured) else {
            return Ok(());
        };

        let focused =
            self.seat.keyboard_focus() == Some(super::window::Role::Properties(dialog.id));
        // Every tab keeps the window's height; Details grows it only when its rows need more.
        dialog.size.height = if dialog.state.tab == 2 {
            let error_height = if dialog.state.error.is_some() { 24 } else { 0 };
            let details = (205 + dialog.state.details_height() + error_height) as u32;
            details.max(dialog.normal_height)
        } else {
            dialog.normal_height
        };
        let frame = dialog.frame().with_glass(self.settings.translucent);
        let animate = self.settings.animations == super::theme::Animations::On;

        if animate && dialog.motion.frame_due() {
            dialog.invalidate();
        }

        let now = stilra_sys::time::monotonic_ns();
        dialog.state.pointer_sample = if animate {
            dialog.motion.sample(now)
        } else {
            u64::MAX
        };
        let (scrolled, scrolling) = dialog.state.tick_pickers(animate, now);
        let easing = dialog.state.sync_eases(now) && animate;

        if scrolled {
            dialog.invalidate();
        }

        let state = &dialog.state;
        let motion = &mut dialog.motion;
        let surface = dialog.role.surface();
        let window = &mut self.window;
        let widgets = Widgets::new(
            &mut self.text,
            &self.settings.look.theme,
            &mut window.shapes,
        );
        let result = dialog.target.paint_frosted_widgets(
            (dialog.role.surface(), dialog.size),
            (&window.shell.shm, &window.shell.queue),
            (&mut dialog.damage, widgets),
            (&window.frost, &mut dialog.frost),
            |brush| {
                if state.pointer_sample != u64::MAX {
                    motion.present(&state.pointer, now, surface, &window.shell.queue);
                }

                state.paint(brush, frame, &self.zone, focused);
            },
        )?;

        if result.is_some() {
            self.trace.emit(format_args!(
                "files-properties-frame tab={} height={}",
                TABS[state.tab], dialog.size.height
            ));
        }

        // Frames keep coming only while a picker glides; a resting list costs none.
        dialog.motion.keep(
            scrolling || easing,
            dialog.role.surface(),
            &window.shell.queue,
        );

        Ok(())
    }
}
