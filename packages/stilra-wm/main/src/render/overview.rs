//! Keyboard and pointer state for the compositor's workspace overview.

use crate::state::access::AccessState as _;
pub(crate) mod chrome;
pub(crate) mod input;
mod scene;

pub(crate) use scene::Scene;

pub(super) const SCRIM: f32 = 0.23;

// Introduce the coarse grid gradually while the blur is less than one cell.
pub(super) fn blur_mix(amount: f32) -> f32 {
    (amount * 3.2).min(1.0)
}

use stilra_ui_core::{Rect as UiRect, interact::Interact, widgets::WorkspaceGrid};
use wm_core::{focus::WORKSPACES, layout::Rect};

use crate::state::State;

#[derive(Clone, Copy, Default)]
struct Fade {
    from: f32,
    to: f32,
    start: u64,
    duration: u64,
}

impl Fade {
    fn value(self, now: u64) -> f32 {
        if !self.running(now) {
            return self.to;
        }

        let t = now.saturating_sub(self.start) as f32 / self.duration as f32;

        self.from + (self.to - self.from) * (t * t * (3.0 - 2.0 * t))
    }

    fn running(self, now: u64) -> bool {
        self.from != self.to && now < self.start.saturating_add(self.duration)
    }

    fn target(&mut self, value: f32, now: u64, duration: u64) {
        if self.to != value {
            *self = Self {
                from: self.value(now),
                to: value,
                start: now,
                duration,
            };
        }
    }
}

#[derive(Clone, Copy)]
struct Session {
    origin: usize,
    enabled: bool,
    /// Modifiers held when the overview opened; releasing one of them switches.
    hold: u32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Cards {
    grid: WorkspaceGrid,
    workspaces: [usize; WORKSPACES],
    count: usize,
}

impl Cards {
    fn new(bounds: Rect, scale: f64, occupied: impl Iterator<Item = usize>) -> Option<Self> {
        let mut workspaces = [0; WORKSPACES];
        let mut count = 0;

        for workspace in occupied {
            workspaces[count] = workspace;
            count += 1;
        }

        if count == 0 {
            return None;
        }

        let output = UiRect::new(bounds.x, bounds.y, bounds.w, bounds.h);

        Some(Self {
            grid: WorkspaceGrid::new(output, count, scale / 1.15),
            workspaces,
            count,
        })
    }

    fn hit(self, point: (i32, i32)) -> Option<usize> {
        self.grid.hit(point).map(|slot| self.workspaces[slot])
    }
}

#[derive(Default)]
pub(crate) struct Overview {
    session: Option<Session>,
    output: Option<usize>,
    enabled: bool,
    pointer: Interact,
    buttons: u16,
    cards: Option<Cards>,
    entry: Fade,
    previous: Option<usize>,
    scene_mix: Fade,
    selection: [Fade; WORKSPACES],
    hover: [Fade; WORKSPACES],
    press: [Fade; WORKSPACES],
    now: u64,
    chrome: chrome::Chrome,
}

impl Overview {
    pub(crate) fn visible(&self) -> bool {
        self.session.is_some() || self.entry.value(self.now) > 0.0
    }

    pub(crate) fn animating(&self) -> bool {
        self.entry.running(self.now)
            || self.scene_mix.running(self.now)
            || self.feedback().any(|fade| fade.running(self.now))
    }

    fn feedback(&self) -> impl Iterator<Item = &Fade> {
        self.selection.iter().chain(&self.hover).chain(&self.press)
    }

    pub(super) fn amount(&self) -> f32 {
        self.entry.value(self.now)
    }

    /// Output rectangle covered by Overview this frame (`amount() > 0.0` and unlocked).
    pub(crate) fn coverage(
        &self,
        outputs: &[crate::output::outputs::Output],
        locked: bool,
    ) -> Option<Rect> {
        if locked || self.amount() <= 0.0 {
            return None;
        }

        let bounds = outputs.get(self.output?)?.canvas;
        (bounds.w > 0 && bounds.h > 0).then_some(bounds)
    }

    /// The workspace that fades out below the blur, and how much of it is left.
    pub(super) fn outgoing(&self) -> Option<(usize, f32)> {
        let weight = self.scene_mix.value(self.now);
        self.previous.zip((weight > 0.0).then_some(weight))
    }

    /// Whether the whole monitor changes with the time, not only the feedback of cards.
    fn fading(&self) -> bool {
        self.entry.running(self.now) || self.scene_mix.running(self.now)
    }

    /// Where the feedback of the cards is.
    fn feedback_area(&self) -> Option<Rect> {
        let area = self.cards?.grid.bounds();

        Some(Rect::new(area.x, area.y, area.width, area.height))
    }

    pub(super) fn pixels(&self) -> Option<(Rect, &[u8], u64)> {
        self.cards?;
        self.chrome.pixels()
    }
}

#[cfg(feature = "unit-tests")]
impl Overview {
    /// The time of the last step.
    pub(crate) fn now(&self) -> u64 {
        self.now
    }
}

/// Overview behaviour of the compositor.
#[cfg(feature = "unit-tests")]
pub(crate) trait OverviewTestsState {
    /// The pointer enters or leaves the first card at the time of the last step.
    fn hover_first_card(&mut self, over: bool);
}

#[cfg(feature = "unit-tests")]
impl OverviewTestsState for State {
    fn hover_first_card(&mut self, over: bool) {
        let duration = self.render.anim.overview_duration(135);
        let overview = &mut self.render.anim.overview;
        let card = overview.cards.unwrap().workspaces[0];
        overview.hover[card].target(u8::from(over).into(), overview.now, duration);
        self.refresh_overview(false);
    }
}

/// Overview behaviour of the compositor.
pub(crate) trait OverviewState {
    /// The monitor the overview is on; the others show none of it.
    fn overview_area(&self) -> Rect;
    /// Something the overview shows changed: a window under the blur or on a card.
    fn damage_overview(&mut self);
    /// The overview itself changed. `whole`: more than the feedback of its cards.
    fn refresh_overview(&mut self, whole: bool);
    fn occupied_workspaces(&self) -> impl Iterator<Item = usize> + '_;
}

impl OverviewState for State {
    fn overview_area(&self) -> Rect {
        let shown = self.render.anim.overview.output;
        let output = shown.and_then(|index| self.outputs.get(index));

        output.map_or_else(|| self.bounds(), |output| output.canvas)
    }

    #[inline]
    fn damage_overview(&mut self) {
        self.dirty.add(self.overview_area());
    }

    fn refresh_overview(&mut self, whole: bool) {
        let feedback = self.render.anim.overview.feedback_area();
        let area = feedback
            .filter(|_| !whole)
            .unwrap_or_else(|| self.overview_area());

        self.dirty.add_over(area);
    }

    #[inline]
    fn occupied_workspaces(&self) -> impl Iterator<Item = usize> + '_ {
        (0..WORKSPACES).filter(|&workspace| self.model.workspace_windows(workspace).len() != 0)
    }
}
