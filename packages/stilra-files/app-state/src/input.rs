//! Input, marquee, dialog drag, column gesture, and header pointer-feedback state.

pub mod enabled;
pub mod header;

use std::collections::HashSet;

use files_core::{Column, EntryId};
use files_dialogs::{
    Target as OpsTarget, flash::TargetHit as FlashTargetHit, layout::HeaderButton,
};
use files_picker::Target as PickerTarget;
use files_view::theme::Animations;
use stilra_app::{
    ui::{
        Rect, RegionSelection,
        interact::PointerFeedback,
        widgets::{ColumnDrag, ModalDrag},
    },
    wl::{KeyMods, cursor_shapes::wp_cursor_shape_device_v1::Shape},
};

pub use header::{HeaderAmounts, paint_header};

#[derive(Default, PartialEq, Eq, Clone, Copy)]
pub enum Navigation {
    #[default]
    Pointer,
    Keyboard,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MarqueeMode {
    Replace,
    Add,
    Toggle,
}

pub struct Marquee {
    pub region: RegionSelection,
    /// Where the drag began, its y in list content, so scrolling stretches the rectangle.
    pub start: (i32, i32),
    /// The whole rectangle in list content, also the part scrolled out of view.
    pub content: Rect,
    pub scroll_due: Option<u64>,
    pub before: HashSet<EntryId>,
    pub mode: MarqueeMode,
    pub active: bool,
}

impl Marquee {
    #[inline]
    pub fn rect(&self) -> Option<Rect> {
        self.region
            .rect()
            .map(|area| Rect::new(area.x, area.y, area.width.max(1), area.height.max(1)))
    }
}

pub enum DetailsGesture {
    Resize(ColumnDrag<4>),
    Sort(Column),
    Cancelled,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DialogOwner {
    Network,
    Picker,
    Flash,
    Archive,
    Sheet,
}

#[derive(Default)]
pub struct DialogMovement {
    pub owner: Option<DialogOwner>,
    pub drag: ModalDrag,
    pub card: Rect,
    pub heading: Rect,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FeedbackAction {
    Header(HeaderButton),
    Picker(PickerTarget),
    Operation(OpsTarget),
    Flash(FlashTargetHit),
    Row(usize),
    View(usize),
    Path,
    Sidebar(Rect),
}

impl FeedbackAction {
    #[inline]
    pub fn release_activates(self) -> bool {
        matches!(
            self,
            Self::Header(_)
                | Self::Picker(_)
                | Self::Operation(_)
                | Self::Flash(
                    FlashTargetHit::Pick(_)
                        | FlashTargetHit::Confirm(_)
                        | FlashTargetHit::Done(_)
                        | FlashTargetHit::Cancel
                )
        )
    }
}

#[derive(Default)]
pub struct HeaderFeedback {
    pub tint: PointerFeedback<FeedbackAction>,
    pub needs_frame: bool,
    pub overlay_needs_frame: bool,
    pub sidebar_needs_frame: bool,
    pub details_shape: Option<Shape>,
    /// Eased enabled state per header button; `None` until the first paint.
    pub enabled: enabled::EnabledEases,
}

impl HeaderFeedback {
    /// Pointer tints and eased enabled amounts for the header buttons.
    pub fn tints(
        &mut self,
        now: u64,
        animations: Animations,
        enabled: [bool; 6],
    ) -> ([f32; 6], [f32; 6]) {
        let animate = animations == Animations::On;
        let (amounts, easing) = self.enabled.advance(enabled, now, animate);
        self.needs_frame = easing
            || animate
                && self.tint.moving(now, |key| {
                    matches!(key, FeedbackAction::Header(_) | FeedbackAction::View(_))
                });
        self.overlay_needs_frame = animate
            && self.tint.moving(now, |key| {
                matches!(
                    key,
                    FeedbackAction::Picker(_)
                        | FeedbackAction::Operation(_)
                        | FeedbackAction::Flash(_)
                )
            });
        self.sidebar_needs_frame = animate
            && self
                .tint
                .moving(now, |key| matches!(key, FeedbackAction::Sidebar(_)));
        let sample = if animate { now } else { u64::MAX };

        (
            HeaderButton::ALL
                .map(|button| self.tint.amount(FeedbackAction::Header(button), sample)),
            amounts,
        )
    }
}

#[derive(Default)]
pub struct Input {
    pub dialog: DialogMovement,
    pub mods: KeyMods,
    pub at: (i32, i32),
    pub last_click: Option<(EntryId, u64, u32)>,
    pub header_click: Option<u32>,
    pub details_gesture: Option<DetailsGesture>,
    pub sidebar_drag: Option<f64>,
    pub divider_active: Option<usize>,
    pub marquee: Option<Marquee>,
    pub sidebar_focused: bool,
    pub sidebar_cursor: usize,
    pub sidebar_action: bool,
    pub scroll_feed: stilra_app::ScrollFeed,
    pub keyboard_active: bool,
    pub navigation: Navigation,
    pub header_feedback: HeaderFeedback,
}

impl Input {
    #[inline]
    pub fn keyboard_navigation(&self) -> bool {
        self.keyboard_active && self.navigation == Navigation::Keyboard
    }

    #[inline]
    pub fn position(&self) -> (i32, i32) {
        self.at
    }

    #[inline]
    pub fn leave_sidebar(&mut self) -> bool {
        self.sidebar_action = false;
        std::mem::take(&mut self.sidebar_focused)
    }

    #[inline]
    pub fn begin_filter(
        &mut self,
        filter: &mut files_view::filter::Filter,
        list: &files_view::list::List,
    ) -> bool {
        let repaint = self.leave_sidebar();
        filter.begin(list);
        repaint
    }

    pub fn grip_motion(&mut self, event: stilra_app::wl::PointerEvent) -> Option<f64> {
        let offset = self.sidebar_drag?;
        match event {
            stilra_app::wl::PointerEvent::Move { x, .. } => Some(x + offset),
            stilra_app::wl::PointerEvent::Leave => {
                self.release_grip();
                None
            }
            stilra_app::wl::PointerEvent::Button {
                button: stilra_app::wl::BUTTON_LEFT,
                pressed: false,
                x,
                ..
            } => {
                self.release_grip();
                Some(x + offset)
            }
            _ => None,
        }
    }

    #[inline]
    pub fn release_grip(&mut self) {
        self.sidebar_drag = None;
    }

    #[inline]
    pub fn take_double_click(
        &mut self,
        id: EntryId,
        generation: u64,
        now: u32,
        within_threshold: impl FnOnce(u32, u32) -> bool,
    ) -> bool {
        self.last_click
            .take()
            .is_some_and(|(previous, prev_gen, time)| {
                previous == id && prev_gen == generation && within_threshold(time, now)
            })
    }
}
