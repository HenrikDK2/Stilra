//! Task manager binary: resource views and process control.
#![forbid(unsafe_code)]

use stilra_task_manager::actions;
mod columns;
mod input;
mod layout;
mod metrics;
mod motion;
mod paint;
mod performance;
mod popup;
mod runtime;
mod table;
#[cfg(test)]
mod tests;

use actions::Action;
use layout::Layout;
use metrics::{Key, Process, Scope, Snapshot};
use popup::{Dialog, Item, Menu};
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
use stilra_task_manager::NICE;

const DEFAULT_SIZE: Size = Size::new(1120, 776);
const LEVELS: [&str; 5] = ["Low", "Below normal", "Normal", "Above normal", "High"];
fn level(nice: i32) -> usize {
    match nice {
        ..=-8 => 4,
        -7..=-1 => 3,
        0 => 2,
        1..=7 => 1,
        _ => 0,
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Default)]
enum Hit {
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

enum Request {
    Retry,
    Copy(String),
    CopyProperty(usize, String),
    Minimize,
    Close,
    Change(Action, Vec<stilra_task_manager::Selection>, usize),
}

struct App {
    motion: motion::Motion,
    layout: Layout,
    performance: performance::Performance,
    columns: columns::Columns,
    icons: Icons,
    snapshot: Snapshot,
    visible: Vec<table::Row>,
    expanded: BTreeSet<Key>,
    filter: usize,
    sort: usize,
    descending: bool,
    query: TextEdit,
    keyboard_focus: Option<()>,
    selection: BTreeSet<Key>,
    anchor: Option<table::RowKey>,
    cursor: Option<table::RowKey>,
    focus: Hit,
    hover: Hit,
    pressed: Hit,
    opener: Hit,
    click: Option<(Key, u64)>,
    pointer: Option<(i32, i32)>,
    mods: KeyMods,
    menu: Option<Menu>,
    dialog: Option<Dialog>,
    notice: Option<String>,
    notice_until: Option<u64>,
    error: Option<String>,
    paused: bool,
    loading: bool,
    scroll: ScrollWindow,
    feed: ScrollFeed,
    request: Option<Request>,
    pending: Option<Action>,
}

impl App {
    fn from_config(size: Size, source: &str) -> Self {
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

    fn new(size: Size) -> Self {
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

    fn resize(&mut self, size: Size) {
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

    fn notify(&mut self, message: String) {
        self.notice = Some(message);
        self.notice_until = Some(stilra_sys::time::monotonic_ns() + 5_000_000_000);
    }
}

fn main() {
    // PERF: cap glibc malloc arenas before worker threads allocate.
    stilra_sys::memory::tune_heap(2);
    let _logs = stilra_log::init("task-manager");
    stilra_app::command("stilra-task-manager", runtime::run);
}
