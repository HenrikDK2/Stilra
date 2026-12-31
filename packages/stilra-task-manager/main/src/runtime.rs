mod authorize;
mod canvas;
mod control;
use control::{Report, perform};
mod protocol;
#[cfg(test)]
mod startup_tests;
use crate::popup::command;
use crate::{Action, App, DEFAULT_SIZE, Hit, Request, Snapshot, metrics::Sampler};
use std::{io, ops::ControlFlow};
use stilra_app::{
    Completions, DesktopShell, Frost, FrostRegion, Lane, Runtime, SCROLL_FRAME_NS, Size,
    text_field::{self, Clipboard},
    ui::{Rect, Shapes, Text, Theme},
    wl::{
        self, BufferedSurface, Seat, Window,
        cursor_shapes::wp_cursor_shape_manager_v1::WpCursorShapeManagerV1, monotonic_ns,
        wayland_client::protocol::wl_shm::Format,
    },
};

pub(crate) const SAMPLE_NS: u64 = 2_000_000_000;
const PRIME_NS: u64 = 160_000_000;

fn next_sample(now: u64, previous: &Snapshot, reply: &io::Result<Snapshot>) -> u64 {
    // One short interval gives rates real deltas. Count time spent enumerating
    // processes and drawing the first frame toward it, even on a slow launch.
    if previous.detail.history.is_empty()
        && let Ok(first) = reply
    {
        return first.detail.current.at.as_nanos() as u64 + PRIME_NS;
    }
    now + SAMPLE_NS
}

fn submit(sample: &Lane<()>) -> io::Result<()> {
    sample
        .submit(())
        .map_err(|_| io::Error::other("Sampler unavailable"))
}

// None marks a new or entirely invalid slot. Otherwise remember the
// changes since this particular buffer was last displayed.
#[derive(Clone, Copy, Default)]
struct Repair {
    cards: Rect,
    rows: Rect,
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "independent window state flags"
)]
struct Client {
    app: App,
    shell: DesktopShell<Self>,
    window: Window,
    seat: Seat<()>,
    cursor: Option<WpCursorShapeManagerV1>,
    clipboard: Option<Clipboard>,
    target: BufferedSurface<Option<Repair>>,
    size: Size,
    frost: Frost,
    region: FrostRegion,
    canvas: canvas::Canvas,
    next_graph: Option<u64>,
    shapes: Shapes,
    text: Text,
    theme: Theme,
    sample: Lane<()>,
    changes: Lane<(Action, Vec<stilra_task_manager::Selection>, usize)>,
    commands: command::Reader,
    next_sample: Option<u64>,
    /// The compositor reports the window minimized or fully hidden: no sampling, no drawing.
    suspended: bool,
    title: protocol::Titlebar,
    configured: bool,
    dirty: bool,
    hover_rows: Rect,
    tooltip: Rect,
    closed: bool,
}

pub fn run() -> io::Result<()> {
    let (mut runtime, globals) = Runtime::<Client>::connect()?;
    runtime.on_fonts_ready(|client| client.dirty = true)?;
    let queue = runtime.queue();
    let seat = DesktopShell::bind_seat(&globals, &queue)?;
    let clipboard = Clipboard::watched(&globals, &seat, &mut runtime)?;
    let cursor = globals.try_bind(&queue, 1);
    let shell = DesktopShell::bind(&globals, queue)?;
    let builder = Window::builder()
        .app_id("stilra-task-manager")
        .title("Task Manager")
        .min_size(Size::new(480, 380));
    let (window, scale) = shell.window(builder, ());
    let frost = shell.frost(&globals);
    let target = BufferedSurface::builder()
        .scale(scale)
        .format(Format::Argb8888)
        .build();
    let (look, mut app) = {
        let source = stilra_config::default_source().unwrap_or_default();
        (
            stilra_config::Look::parse(&source),
            App::from_config(DEFAULT_SIZE, &source),
        )
    };
    let readings = Completions::new(1)?;
    let mut sampler = Sampler::new();
    let _cleanup = sampler.shutdown_guard();
    let sample = readings.lane("task-metrics", 1, move |()| sampler.sample())?;
    runtime.on_completions(readings, Client::receive)?;
    submit(&sample)?;
    let replies = Completions::new(1)?;
    let commands = command::Reader::new(&replies, &look.font, &look.mono)?;
    runtime.on_completions(replies, |client, reply| {
        client.dirty |= client.commands.receive(&mut client.app, reply);
    })?;
    let reports = Completions::new(1)?;
    let changes = reports.lane("task-control", 1, perform)?;
    runtime.on_completions(reports, Client::report)?;
    app.motion = crate::motion::Motion::new(
        stilra_app::motion::MotionPreference::session().duration_ns(120),
    );
    app.scroll.set_animate(app.motion.enabled());
    let mut client = Client {
        app,
        shell,
        window,
        seat,
        cursor,
        clipboard,
        target,
        size: DEFAULT_SIZE,
        frost,
        region: FrostRegion::default(),
        canvas: canvas::Canvas::default(),
        next_graph: None,
        shapes: Shapes::default(),
        text: Text::new(&look.font, &look.mono),
        theme: look.theme,
        sample,
        changes,
        commands,
        next_sample: None,
        suspended: false,
        title: protocol::Titlebar::default(),
        configured: false,
        dirty: true,
        hover_rows: Rect::default(),
        tooltip: Rect::default(),
        closed: false,
    };
    runtime.run_until(&mut client, Client::update)
}

impl Client {
    // Don't swap the mapping under a pressed pointer or an open action menu.
    fn can_refresh(&self) -> bool {
        self.app.menu.is_none()
            && self.app.dialog.is_none()
            && self.app.pressed == Hit::None
            && self.app.pending.is_none()
            && (!self.app.paused || self.app.loading)
    }

    /// Sampling is parked while the window is suspended; resuming samples at once.
    fn can_sample(&self) -> bool {
        // opt-switch: owner=lead since=2026-12-17 untested
        let parked = self.suspended && stilra_sys::opt!("xdg-suspended-state");
        self.can_refresh() && !parked
    }

    fn receive(&mut self, reply: io::Result<Snapshot>) {
        self.next_sample = Some(next_sample(monotonic_ns(), &self.app.snapshot, &reply));
        if !self.can_refresh() {
            self.next_sample = Some(0);
            return;
        }
        match reply {
            Ok(snapshot) => {
                self.app.received(snapshot);
                self.app.preload_icons(self.target.scale());
            }
            Err(error) => {
                self.app.loading = false;
                let message = format!("Refresh failed · {error}");
                self.app.error = Some(message.clone());
                self.app.notify(message);
            }
        }
        self.dirty = true;
    }

    fn report(&mut self, report: Report) {
        self.app.pending = None;
        self.app.notify(report.message());
        if self.app.paused {
            self.app.record_changes(report.action, &report.success);
        }
        if self.next_sample.is_some() {
            self.next_sample = Some(0);
        }
        self.dirty = true;
    }

    fn handle(&mut self) {
        match self.app.request.take() {
            Some(Request::Retry) => {
                if self.next_sample.is_some() {
                    self.next_sample = Some(0);
                }
            }
            Some(Request::Close) => self.closed = true,
            Some(Request::Minimize) => self.window.toplevel().set_minimized(),
            Some(Request::Copy(value)) => self.copy(value, None),
            Some(Request::CopyProperty(index, value)) => self.copy(value, Some(index)),
            Some(Request::Change(action, keys, skipped)) => {
                if self.changes.submit((action, keys, skipped)).is_err() {
                    self.app.pending = None;
                    self.app.notify("Process controls unavailable".into());
                }
            }
            None => {}
        }
        self.dirty = true;
    }

    fn update(&mut self) -> io::Result<ControlFlow<(), Option<u64>>> {
        if self.closed {
            return Ok(ControlFlow::Break(()));
        }
        let now = monotonic_ns();
        wl::seat::dispatch_repeats(self, now);
        self.dirty |= self.commands.request(&mut self.app);
        if self.can_sample() && self.next_sample.is_some_and(|due| due <= now) {
            submit(&self.sample)?;
            self.next_sample = None;
        }
        if let Some(dialog) = &mut self.app.dialog {
            self.dirty |= dialog.copy.expire(now);
        }
        if self.app.notice_until.is_some_and(|due| due <= now) {
            self.app.notice = None;
            self.app.notice_until = None;
            self.dirty = true;
        }
        let (caret, damage) =
            self.app
                .search_caret(self.seat.keyboard_focus(), now, &mut self.dirty);
        self.dirty |= damage.is_some();
        let (moved, moving) = self.app.tick_scroll(now);
        if moved {
            self.app.layout.scroll_px = self.app.scroll.offset();
            self.app.track_pointer();
            self.dirty = true;
        }
        if self.app.icons.has_pending() && self.app.icons.load_next().is_some() {
            self.dirty = true;
        }
        self.dirty |= self.app.motion.scroll_until.is_some_and(|due| due <= now);
        self.draw(now)?;
        let due = [
            graph_wake(self.next_graph, now),
            self.next_sample.filter(|_| self.can_sample()),
            self.seat.next_repeat(),
            self.app.notice_until,
            self.app.dialog.as_ref().and_then(|d| d.copy.deadline()),
            caret,
            self.app.motion.scroll_until.filter(|&due| due > now),
            moving.then_some(now + SCROLL_FRAME_NS),
            self.app.icons.has_pending().then_some(now + 1_000_000),
        ];
        Ok(ControlFlow::Continue(due.into_iter().flatten().min()))
    }
}

/// When to wake for the next graph frame. It stays armed while a frame callback is outstanding:
/// that usually arrives first, and dropping the deadline for it would arm the timer twice a
/// frame. A passed time waits for the callback, so a hidden window wakes at most once.
fn graph_wake(next: Option<u64>, now: u64) -> Option<u64> {
    next.filter(|&due| due > now)
}

/// Only a move between rows or blank space can skip full-window damage.
pub(crate) fn hover_rows(layout: &crate::Layout, old: Hit, new: Hit) -> Rect {
    let mut band = Rect::default();
    for hit in [old, new] {
        match hit {
            Hit::None => (),
            Hit::Row(index) => band = band.union(layout.row(index)),
            _ => return Rect::default(),
        }
    }
    band.intersection(layout.list)
}

pub(crate) fn hover_damage(bounds: Rect, rows: Rect, old_tip: Rect, new_tip: Rect) -> Rect {
    rows.union(old_tip)
        .union(new_tip)
        .inset(-1)
        .intersection(bounds)
}

impl App {
    fn search_caret(
        &mut self,
        focused: Option<()>,
        now: u64,
        dirty: &mut bool,
    ) -> (Option<u64>, Option<Rect>) {
        *dirty |= std::mem::replace(&mut self.keyboard_focus, focused) != focused
            && self.focus == Hit::Search;
        text_field::advance(
            &mut self.query,
            focused.is_some() && self.focus == Hit::Search,
            now,
        )
    }
}
