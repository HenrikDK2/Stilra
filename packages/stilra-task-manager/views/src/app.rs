//! Top-level task manager UI state.
use crate::actions::Action;
use crate::layout::Layout;
use crate::metrics::{Key, Snapshot};
use crate::popup::{Dialog, Item, Menu};
use crate::{columns, motion, performance, table};
use std::collections::BTreeSet;
use stilra_app::{
    ScrollFeed, Size,
    ui::{
        TextEdit,
        icon::{DEFAULT_THEME, Icons},
        widgets::ScrollWindow,
    },
    wl::KeyMods,
};

pub const DEFAULT_SIZE: Size = Size::new(1120, 776);
pub const LEVELS: [&str; 5] = ["Low", "Below normal", "Normal", "Above normal", "High"];

pub fn level(nice: i32) -> usize {
    match nice {
        ..=-8 => 4,
        -7..=-1 => 3,
        0 => 2,
        1..=7 => 1,
        _ => 0,
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Default)]
pub enum Hit {
    #[default]
    None,
    Processes,
    Performance,
    Card(performance::Metric),
    TimeRange(usize),
    NextGpu,
    Search,
    Clear,
    Pause,
    Minimize,
    Close,
    Filter(usize),
    Details,
    End,
    Column(usize),
    Divider(usize),
    Row(usize),
    Reset,
    Menu(Item),
    Level(usize),
    Property(usize),
    Cancel,
    Confirm,
}

pub enum Request {
    Retry,
    Copy(String),
    CopyProperty(usize, String),
    Minimize,
    Close,
    Change(Action, Vec<crate::Selection>, usize),
}

pub struct App {
    pub motion: motion::Motion,
    pub layout: Layout,
    pub performance: performance::Performance,
    pub columns: columns::Columns,
    pub icons: Icons,
    pub snapshot: Snapshot,
    pub visible: Vec<table::Row>,
    pub expanded: BTreeSet<Key>,
    pub filter: usize,
    pub sort: usize,
    pub descending: bool,
    pub query: TextEdit,
    pub keyboard_focus: Option<()>,
    pub selection: BTreeSet<Key>,
    pub anchor: Option<table::RowKey>,
    pub cursor: Option<table::RowKey>,
    pub focus: Hit,
    pub hover: Hit,
    pub pressed: Hit,
    pub opener: Hit,
    pub click: Option<(Key, u64)>,
    pub pointer: Option<(i32, i32)>,
    pub mods: KeyMods,
    pub menu: Option<Menu>,
    pub dialog: Option<Dialog>,
    pub notice: Option<String>,
    pub notice_until: Option<u64>,
    pub error: Option<String>,
    pub paused: bool,
    pub loading: bool,
    pub scroll: ScrollWindow,
    pub feed: ScrollFeed,
    pub request: Option<Request>,
    pub pending: Option<Action>,
}

impl App {
    pub fn from_config(size: Size, source: &str) -> Self {
        let mut app = Self::new(size);
        for (key, value) in stilra_config::block_settings(source, "task-manager") {
            if key == "initial-view"
                && let Some(index) = stilra_config::TASK_MANAGER_VIEWS
                    .iter()
                    .position(|&view| view == value)
            {
                app.filter = index;
            }
        }
        app
    }

    pub fn new(size: Size) -> Self {
        let layout = Layout::new(size);
        Self {
            layout,
            motion: motion::Motion::default(),
            performance: performance::Performance::default(),
            columns: columns::Columns::default(),
            icons: Icons::new(DEFAULT_THEME),
            snapshot: Snapshot::default(),
            visible: Vec::new(),
            expanded: BTreeSet::new(),
            filter: 1,
            sort: 3,
            descending: true,
            keyboard_focus: Some(()),
            query: TextEdit::new(String::new(), 0),
            selection: BTreeSet::new(),
            anchor: None,
            cursor: None,
            focus: Hit::None,
            hover: Hit::None,
            pressed: Hit::None,
            opener: Hit::None,
            click: None,
            pointer: None,
            mods: KeyMods::NONE,
            menu: None,
            dialog: None,
            notice: None,
            notice_until: None,
            error: None,
            paused: false,
            loading: true,
            scroll: ScrollWindow::with_height(layout.row_h, layout.list.height, 0),
            feed: ScrollFeed::default(),
            request: None,
            pending: None,
        }
    }

    pub fn resize(&mut self, size: Size) {
        let first = self.scroll.first();
        self.cancel_press();
        self.layout = Layout::new(size);
        self.restore_columns();
        self.scroll = ScrollWindow::with_height(
            self.layout.row_h,
            self.layout.list.height,
            self.visible.len(),
        );
        self.scroll.set_animate(self.motion.enabled());
        self.scroll.jump_to_row(first);
        self.layout.scroll_px = self.scroll.offset();
        if self.menu.is_some() {
            self.dismiss();
        }
        if let Some(dialog) = self.dialog.as_mut() {
            dialog.place(self.layout.bounds);
        }
        self.repair_focus();
        self.track_pointer();
        if self.performance.follow_pointer {
            self.inspect_graph();
        }
    }

    pub fn notify(&mut self, message: String) {
        self.notice = Some(message);
        self.notice_until = Some(stilra_sys::time::monotonic_ns() + 5_000_000_000);
    }

    pub fn memory_tooltip(&self) -> bool {
        let Hit::Row(index) = self.hover else {
            return false;
        };

        self.visible.get(index).is_some_and(|row| row.group())
            && self.pointer.is_some_and(|(x, _)| {
                let cell = self.layout.columns[4];
                (cell.x..cell.right()).contains(&x)
            })
    }
}
