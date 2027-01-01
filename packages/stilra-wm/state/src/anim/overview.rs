//! Keyboard and pointer state for the compositor's workspace overview.

pub mod chrome;

use stilra_ui_core::{Rect as UiRect, interact::Interact, widgets::WorkspaceGrid};
use wm_core_api::layout::Rect;
use wm_desktop_model::focus::WORKSPACES;
use wm_output::outputs::Output;

pub const SCRIM: f32 = 0.23;

// Introduce the coarse grid gradually while the blur is less than one cell.
pub fn blur_mix(amount: f32) -> f32 {
    (amount * 3.2).min(1.0)
}

#[derive(Clone, Copy, Default)]
pub struct Fade {
    pub from: f32,
    pub to: f32,
    pub start: u64,
    pub duration: u64,
}

impl Fade {
    pub fn value(self, now: u64) -> f32 {
        if !self.running(now) {
            return self.to;
        }

        let t = now.saturating_sub(self.start) as f32 / self.duration as f32;

        self.from + (self.to - self.from) * (t * t * (3.0 - 2.0 * t))
    }

    pub fn running(self, now: u64) -> bool {
        self.from != self.to && now < self.start.saturating_add(self.duration)
    }

    pub fn target(&mut self, value: f32, now: u64, duration: u64) {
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
pub struct Session {
    pub origin: usize,
    pub enabled: bool,
    /// Modifiers held when the overview opened; releasing one of them switches.
    pub hold: u32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Cards {
    pub grid: WorkspaceGrid,
    pub workspaces: [usize; WORKSPACES],
    pub count: usize,
}

impl Cards {
    pub fn new(bounds: Rect, scale: f64, occupied: impl Iterator<Item = usize>) -> Option<Self> {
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

    pub fn hit(self, point: (i32, i32)) -> Option<usize> {
        self.grid.hit(point).map(|slot| self.workspaces[slot])
    }
}

#[derive(Default)]
pub struct Overview {
    pub session: Option<Session>,
    pub output: Option<usize>,
    pub enabled: bool,
    pub pointer: Interact,
    pub buttons: u16,
    pub cards: Option<Cards>,
    pub entry: Fade,
    pub previous: Option<usize>,
    pub scene_mix: Fade,
    pub selection: [Fade; WORKSPACES],
    pub hover: [Fade; WORKSPACES],
    pub press: [Fade; WORKSPACES],
    pub now: u64,
    pub chrome: chrome::Chrome,
    /// Closing while a frame was drawn left the pointer to route again.
    pub repoint: bool,
}

impl Overview {
    pub fn visible(&self) -> bool {
        self.session.is_some() || self.entry.value(self.now) > 0.0
    }

    pub fn animating(&self) -> bool {
        self.entry.running(self.now)
            || self.scene_mix.running(self.now)
            || self.feedback().any(|fade| fade.running(self.now))
    }

    pub fn feedback(&self) -> impl Iterator<Item = &Fade> {
        self.selection.iter().chain(&self.hover).chain(&self.press)
    }

    pub fn amount(&self) -> f32 {
        self.entry.value(self.now)
    }

    /// Output rectangle covered by Overview this frame (`amount() > 0.0` and unlocked).
    pub fn coverage(&self, outputs: &[Output], locked: bool) -> Option<Rect> {
        if locked || self.amount() <= 0.0 {
            return None;
        }

        let bounds = outputs.get(self.output?)?.canvas;
        (bounds.w > 0 && bounds.h > 0).then_some(bounds)
    }

    /// The workspace that fades out below the blur, and how much of it is left.
    pub fn outgoing(&self) -> Option<(usize, f32)> {
        let weight = self.scene_mix.value(self.now);
        self.previous.zip((weight > 0.0).then_some(weight))
    }

    /// Whether the whole monitor changes with the time, not only the feedback of cards.
    pub fn fading(&self) -> bool {
        self.entry.running(self.now) || self.scene_mix.running(self.now)
    }

    /// Where the feedback of the cards is.
    pub fn feedback_area(&self) -> Option<Rect> {
        let area = self.cards?.grid.bounds();

        Some(Rect::new(area.x, area.y, area.width, area.height))
    }

    pub fn pixels(&self) -> Option<(Rect, &[u8], u64)> {
        self.cards?;
        self.chrome.pixels()
    }
}

#[cfg(feature = "unit-tests")]
impl Overview {
    /// The time of the last step.
    pub fn now(&self) -> u64 {
        self.now
    }
}
