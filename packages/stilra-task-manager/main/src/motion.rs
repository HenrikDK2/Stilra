//! Presentation-only feedback. Hits, readings and process identity always use the current model.
use crate::{App, Dialog, Hit, Key, Menu};
use std::time::Duration;
use stilra_app::motion::Transition;
use stilra_ui::interact::{EASE_NS, Ease, PointerFeedback};

#[derive(Default)]
pub(crate) struct Motion {
    duration: u64,
    scroll_position: Option<(Hit, i32)>,
    pub scroll_until: Option<u64>,
    pub scroll_alpha: f32,
    now: u64,
    last: Option<Duration>,
    sample: Option<Transition>,
    pub graphs_only: bool,
    pub row_fades: stilra_ui::Rect,
    pointer: PointerFeedback<Hit>,
    choices: Vec<(Hit, Ease)>,
    rows: Vec<(Key, Ease)>,
    viewport: std::collections::HashSet<Key>,
    groups: Vec<(Key, Ease)>,
    menu: Ease,
    dialog: Ease,
    levels: Ease,
    pub closing_levels: Option<stilra_ui::Rect>,
    pub closing_menu: Option<Menu>,
    pub closing_dialog: Option<Dialog>,
}

fn ease(value: &mut Ease, on: bool, now: u64) -> bool {
    value.set(on, now);
    value.amount(now) != f32::from(on)
}

// Keep only selected items and those fading out. For rows the key includes
// process start time, so refresh and sorting cannot reassign a transition.
fn track<K: Copy + Eq>(
    entries: &mut Vec<(K, Ease)>,
    selected: impl Iterator<Item = K> + Clone,
    now: u64,
    initial: impl Fn(K) -> bool,
) -> bool {
    let mut moving = false;
    entries.retain_mut(|(key, value)| {
        let on = selected.clone().any(|k| k == *key);
        let changing = ease(value, on, now);
        moving |= changing;
        on || changing
    });
    for key in selected {
        // perf-ok: small bounded list; a set would cost more
        if !entries.iter().any(|(k, _)| *k == key) {
            let mut value = Ease::resting(initial(key));
            moving |= ease(&mut value, true, now);
            entries.push((key, value));
        }
    }
    moving
}

impl Motion {
    pub fn new(duration: u64) -> Self {
        Self {
            duration,
            ..Self::default()
        }
    }

    pub fn enabled(&self) -> bool {
        self.duration != 0
    }

    // Sample actual movement, including inertial scrolling, once per frame.
    // The hold uses one deadline; only the fade needs animation frames.
    fn scroll_indicator(&mut self, clock: u64, page: Hit, offset: i32) -> bool {
        let previous = self.scroll_position.replace((page, offset));
        match previous {
            Some((last, position)) if last == page => {
                if position != offset {
                    self.scroll_until = Some(clock.saturating_add(650_000_000));
                }
            }
            _ => self.scroll_until = None,
        }
        let Some(start) = self.scroll_until else {
            self.scroll_alpha = 0.;
            return false;
        };
        if clock < start {
            self.scroll_alpha = 1.;
            return false;
        }
        let fade = Transition::new(start, self.duration * 2);
        self.scroll_alpha = 1. - fade.ease(clock);
        if !fade.active(clock) {
            self.scroll_until = None;
        }
        fade.active(clock)
    }

    pub fn selection(&self, hit: Hit, selected: bool) -> f32 {
        if self.last.is_none() {
            return f32::from(selected);
        }
        self.choices
            .iter()
            .find(|(k, _)| *k == hit)
            .map_or(0., |(_, e)| e.amount(self.now))
    }

    pub fn row(&self, key: Key, selected: bool) -> f32 {
        if self.last.is_none() {
            return f32::from(selected);
        }
        self.rows
            .iter()
            .find(|(k, _)| *k == key)
            .map_or(0., |(_, e)| e.amount(self.now))
    }

    pub fn disclosure(&self, key: Key, expanded: bool) -> f32 {
        if self.last.is_none() {
            return f32::from(expanded);
        }
        self.groups
            .iter()
            .find(|(k, _)| *k == key)
            .map_or(f32::from(expanded), |(_, e)| e.amount(self.now))
    }

    pub fn tint(&self, hit: Hit, hover: bool, pressed: bool) -> f32 {
        if self.last.is_some() {
            return self.pointer.amount(hit, self.now);
        }
        if pressed {
            1.
        } else if hover {
            0.65
        } else {
            0.
        }
    }

    pub fn sample(&self) -> f64 {
        self.sample.map_or(1., |t| f64::from(t.progress(self.now)))
    }

    pub fn popup(&self, dialog: bool) -> f32 {
        if self.last.is_none() {
            return 1.;
        }
        let value = if dialog { self.dialog } else { self.menu };
        value.amount(self.now)
    }

    pub fn submenu(&self) -> f32 {
        if self.last.is_none() {
            1.
        } else {
            self.levels.amount(self.now)
        }
    }
}

impl App {
    /// Called only when a Wayland frame is available. The final frame paints
    /// the exact target and leaves no animation timer or further damage.
    pub fn animate(&mut self, clock: u64) -> bool {
        let (page, offset) = if self.performance.active {
            (Hit::Card(self.performance.metric), self.performance.offset)
        } else {
            (Hit::Processes, self.scroll.offset())
        };
        self.motion.row_fades = Default::default();
        let fading = self.motion.scroll_indicator(clock, page, offset);
        if !self.motion.enabled() {
            self.motion.closing_menu = None;
            self.motion.closing_dialog = None;
            return false;
        }
        let hover = self.enabled(self.hover).then_some(self.hover);
        let view = &self.performance;
        let m = &mut self.motion;
        // Put toolkit easing and pointer feedback on the same session clock.
        let now = (u128::from(clock) * u128::from(EASE_NS) / u128::from(m.duration)) as u64;
        m.now = now;
        let at = self.snapshot.detail.current.at;
        let last = m.last.replace(at);
        let initial = last.is_none();
        if let Some(previous) = last
            && previous != at
        {
            // Only join an adjacent sample we actually displayed. A refresh
            // may replace the latest bucket or follow a long pause.
            let adjacent = matches!(
                self.snapshot.detail.history.as_slice(),
                [.., before, _] if before.at == previous
                    && at > previous && at - previous <= Duration::from_secs(4)
            );
            // A time axis advances at constant speed. Use the sampling period,
            // not the variable arrival interval. Faster motion can settle early,
            // but slow preferences must not push peaks past the next reading.
            let sweep = crate::runtime::SAMPLE_NS * EASE_NS / m.duration.max(EASE_NS);
            m.sample = adjacent.then(|| Transition::new(now, sweep));
        }
        if view.inspected.is_some() || self.paused || m.sample.is_some_and(|t| !t.active(now)) {
            m.sample = None;
        }
        m.pointer.update(hover, self.pressed == self.hover, now);
        let mut moving = fading || m.pointer.moving(now, |hit| !matches!(hit, Hit::Row(_)));
        let selected = [
            if view.active {
                Hit::Performance
            } else {
                Hit::Processes
            },
            Hit::Filter(self.filter),
            Hit::TimeRange(view.range),
        ];
        let current = view.active.then_some(Hit::Card(view.metric));
        moving |= track(
            &mut m.choices,
            selected.into_iter().chain(current),
            now,
            |_| initial,
        );
        if !view.active {
            let rows = self
                .scroll
                .visible()
                .filter_map(|index| {
                    self.visible[index]
                        .task(&self.snapshot.processes)
                        .map(|p| p.key)
                })
                .filter(|key| self.selection.contains(key));
            moving |= track(&mut m.rows, rows, now, |key| {
                initial || !m.viewport.contains(&key)
            });
            let groups = self.scroll.visible().filter_map(|index| {
                let row = &self.visible[index];
                let key = self.snapshot.processes[row.index].key;
                (row.group() && self.expanded.contains(&key)).then_some(key)
            });
            moving |= track(&mut m.groups, groups, now, |key| {
                initial || !m.viewport.contains(&key)
            });
            m.viewport.clear();
            m.viewport.extend(
                self.scroll
                    .visible()
                    .map(|index| self.snapshot.processes[self.visible[index].index].key),
            );
            // Scrolling can reverse before the old tint would have faded out.
            m.rows.retain(|(key, _)| m.viewport.contains(key));
            m.groups.retain(|(key, _)| m.viewport.contains(key));
        }

        moving |= m.animate_popups(self.menu.as_ref(), self.dialog.as_ref(), now);
        // A sample may require a full frame while a row is fading. Resume
        // narrow damage on the following frame if no other transition remains.
        if !moving && m.pointer.moving(now, |hit| matches!(hit, Hit::Row(_))) {
            moving = true;
            if !view.active {
                for index in self.scroll.visible() {
                    if m.pointer.moving(now, |hit| hit == Hit::Row(index)) {
                        m.row_fades = m.row_fades.union(self.layout.row(index));
                    }
                }
                m.row_fades = m.row_fades.intersection(self.layout.list);
            }
        }
        m.graphs_only = !moving && m.sample.is_some();
        moving || m.sample.is_some()
    }
}

#[test]
fn offscreen_expansions_do_not_start_disclosure_animations() {
    let mut app = crate::tests::fixture();
    app.motion = Motion::new(EASE_NS);
    app.animate(0);
    app.expanded.extend((1..=1000).map(|pid| Key {
        pid,
        start_ticks: 1,
    }));
    app.animate(1);
    assert!(app.motion.groups.is_empty());
}

impl Motion {
    fn animate_popups(&mut self, menu: Option<&Menu>, dialog: Option<&Dialog>, now: u64) -> bool {
        let mut moving = false;
        let levels = menu.as_ref().and_then(|menu| menu.levels);
        moving |= ease(&mut self.menu, menu.is_some(), now);
        moving |= ease(&mut self.dialog, dialog.is_some(), now);
        moving |= ease(&mut self.levels, levels.is_some(), now);
        if levels.is_some() || self.levels.amount(now) == 0. {
            self.closing_levels = levels;
        }
        if menu.is_some() || self.menu.amount(now) == 0. {
            self.closing_menu = None;
        }
        if dialog.is_some() || self.dialog.amount(now) == 0. {
            self.closing_dialog = None;
        }
        moving
    }
}
