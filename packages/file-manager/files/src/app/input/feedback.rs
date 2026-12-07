use stilra_app::{
    ui::{
        Brush, IconKind, Rect,
        interact::{PointerFeedback, PointerHit, State},
        widgets::{Button, Segmented},
    },
    wl::{BUTTON_LEFT, PointerEvent, cursor_shapes::wp_cursor_shape_device_v1::Shape},
};

use stilra_sys::time::monotonic_ns;

use crate::app::{App, layout::Layout, picker, theme::Animations};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Header(usize),
    Picker(picker::Target),
}

#[derive(Default)]
pub(in crate::app) struct HeaderFeedback {
    tint: PointerFeedback<Action>,
    pub needs_frame: bool,
    pub picker_needs_frame: bool,
    details_shape: Option<Shape>,
}

impl HeaderFeedback {
    pub fn tints(&mut self, now: u64, animations: Animations) -> [f32; 6] {
        let animate = animations == Animations::On;
        self.needs_frame = animate
            && self
                .tint
                .moving(now, |key| matches!(key, Action::Header(_)));
        self.picker_needs_frame = animate
            && self
                .tint
                .moving(now, |key| matches!(key, Action::Picker(_)));
        let sample = if animate { now } else { u64::MAX };

        std::array::from_fn(|index| self.tint.amount(Action::Header(index), sample))
    }

    fn picker_tint(
        &self,
        now: u64,
        animations: Animations,
    ) -> impl Fn(picker::Target) -> f32 + use<> {
        let tint = self.tint;

        let sample = if animations == Animations::On {
            now
        } else {
            u64::MAX
        };

        move |key| tint.amount(Action::Picker(key), sample)
    }
}

pub(in crate::app) fn paint_header(
    brush: &mut Brush,
    layout: Layout,
    (available, tints): ([bool; 3], [f32; 6]),
    view_toggle: &mut Segmented<[IconKind; 2]>,
    now: u64,
) {
    let icons = [
        IconKind::ChevronLeft,
        IconKind::ChevronRight,
        IconKind::ChevronUp,
        IconKind::Search,
        IconKind::Minus,
        IconKind::Close,
    ];

    for (index, icon) in icons.into_iter().enumerate() {
        let area = layout.header_button(index);

        let state = State {
            disabled: !available.get(index).copied().unwrap_or(true),
            ..State::default()
        };

        Button::icon(area, icon, 0)
            .radius(7)
            .pointer_tint(tints[index])
            .paint(brush, state);
    }

    let area = layout.header;
    brush.painter.line(
        Rect::new(area.x, area.bottom() - 1, area.width, 1),
        brush.theme.separator,
    );

    let toggle = layout.view_toggle();

    if toggle.intersects(brush.painter.clip()) {
        view_toggle.paint(brush, toggle, now);
    }
}

impl App {
    pub(in crate::app) fn picker_pointer_tint(
        &self,
        now: u64,
    ) -> impl Fn(picker::Target) -> f32 + use<> {
        self.input
            .header_feedback
            .picker_tint(now, self.settings.animations)
    }

    pub(in crate::app) fn header_paint_state(&mut self, now: u64) -> ([bool; 3], [f32; 6]) {
        (
            self.navigation_buttons(),
            self.input
                .header_feedback
                .tints(now, self.settings.animations),
        )
    }

    pub(in crate::app) fn header_button_enabled(&self, index: usize) -> bool {
        index >= 3 || self.navigation_buttons()[index]
    }

    pub(in crate::app) fn refresh_main_feedback(&mut self) {
        if self.seat.pointer_focus() == Some(super::super::window::Role::Main) {
            let (x, y) = self.seat.position();
            self.update_main_feedback(PointerEvent::Move { x, y });
        }
    }

    pub(super) fn update_main_feedback(&mut self, event: PointerEvent) -> (bool, bool) {
        if matches!(event, PointerEvent::Scroll { .. }) {
            return (false, false);
        }

        let point = event.position();
        let details = point.and_then(|(x, y)| self.details_cursor(x, y));

        let (action, shape) = point.map_or((None, Shape::Default), |(x, y)| {
            details.map_or_else(
                || self.main_pointer_target(x as i32, y as i32),
                |shape| (None, shape),
            )
        });
        let feedback = &mut self.input.header_feedback;
        let previous = feedback.tint.hovered();

        let now = monotonic_ns();

        let (changed, consumed, activated) = match event {
            PointerEvent::Button {
                button: BUTTON_LEFT,
                pressed,
                ..
            } => {
                let hit = action.map_or(PointerHit::None, PointerHit::Action);
                let (changed, activated) = feedback.tint.button(hit, pressed, now);
                (
                    changed,
                    pressed && action.is_some() || activated.is_some(),
                    activated,
                )
            }
            _ => (feedback.tint.track(action, now), false, None),
        };

        if changed {
            for target in [previous, action].into_iter().flatten() {
                match target {
                    Action::Header(_) => self.damage.add(self.layout.header),
                    Action::Picker(picker::Target::Footer(_) | picker::Target::Filter) => {
                        self.damage.add(self.layout.footer)
                    }
                    Action::Picker(_) => self.damage.add(self.layout.full),
                }
            }
        }

        if point.is_some() {
            self.seat.set_pointer_cursor(
                self.window.cursor_shapes.as_ref(),
                &self.window.shell.queue,
                shape,
            );

            if details != feedback.details_shape
                || details.is_some() && matches!(event, PointerEvent::Enter { .. })
            {
                let shape = details.unwrap_or(Shape::Default);
                self.trace
                    .emit(format_args!("files-details-cursor {shape:?}"));
            }
        }

        feedback.details_shape = details;

        (consumed, activated.is_some())
    }

    fn main_pointer_target(&mut self, x: i32, y: i32) -> (Option<Action>, Shape) {
        if self.seat.keyboard_focus() == Some(super::super::window::Role::Main)
            && self
                .focused_text_edit()
                .is_some_and(|(_, edit)| edit.pointer_over(x, y))
        {
            return (None, Shape::Text);
        }

        if self.menu.is_some() || self.flash.open() || self.ops.overlays_list() {
            return (None, Shape::Default);
        }

        if let Some(target) = self.picker_pointer_target(x, y) {
            return (
                target.map(Action::Picker),
                if target.is_some() {
                    Shape::Pointer
                } else {
                    Shape::Default
                },
            );
        }

        let header = (0..6).find(|&index| {
            self.layout.header_button(index).contains(x, y) && self.header_button_enabled(index)
        });
        let action = header.is_some()
            || self
                .view_toggle
                .hit(self.layout.view_toggle(), x, y)
                .is_some()
            || self.list.hit(self.layout, x, y).is_some()
            || self
                .sidebar
                .pointer_over_action(self.layout.sidebar, (x, y))
            || self.layout.path.contains(x, y);

        (
            header.map(Action::Header),
            if action {
                Shape::Pointer
            } else {
                Shape::Default
            },
        )
    }
}
