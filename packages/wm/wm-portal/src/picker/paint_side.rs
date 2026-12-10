//! Settings rows and their anchored menus.
use super::{
    hit::Hit,
    layout::Layout,
    model::{Model, STREAM_SIZES, Setting, Tab, Zone},
    paint::View,
    ui::painter::Painter,
};

use stilra_ui::interact::State;
use stilra_ui::widgets::Dropdown;

impl Model {
    /// Settings the current choice offers, in focus order.
    pub fn visible_settings(&self) -> &'static [Setting] {
        use Setting::*;

        let rows: &[Setting] = if self.tab == Tab::Windows {
            &[HideCursor, FrameRate, OnResize, Switchable, Remember]
        } else {
            &[StreamSize, HideCursor, FrameRate, Switchable, Remember]
        };

        &rows[..4 + usize::from(self.context.remember)]
    }
}

impl Setting {
    pub fn choices(self) -> &'static [&'static str] {
        match self {
            Self::StreamSize => &STREAM_SIZES,
            Self::FrameRate => &["Auto", "30 fps", "60 fps", "120 fps"],
            Self::OnResize => &["Fit", "Follow window"],
            Self::Remember => &["This time", "While app runs", "Until I revoke"],
            Self::HideCursor | Self::Switchable => &[],
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::StreamSize => "Stream size",
            Self::HideCursor => "Hide cursor",
            Self::FrameRate => "Max frame rate",
            Self::OnResize => "On resize",
            Self::Switchable => "Switch source later",
            Self::Remember => "Remember choice",
        }
    }

    pub(super) fn value(self, model: &Model) -> usize {
        match self {
            Self::StreamSize => model.settings.stream_size,
            Self::FrameRate => model.settings.frame_rate,
            Self::OnResize => usize::from(model.settings.resize),
            Self::Remember => model.remember as usize,
            Self::HideCursor => usize::from(model.settings.hide_cursor),
            Self::Switchable => usize::from(model.settings.switchable),
        }
    }

    fn set(self, model: &mut Model, option: usize) {
        match self {
            Self::StreamSize => model.settings.stream_size = option,
            Self::FrameRate => model.settings.frame_rate = option,
            Self::OnResize => model.settings.resize = option != 0,
            Self::Remember => model.remember = option as u32,
            Self::HideCursor => model.settings.hide_cursor = option != 0,
            Self::Switchable => model.settings.switchable = option != 0,
        }
    }
}

pub fn activate(model: &mut Model, slot: usize) {
    let Some(&setting) = model.visible_settings().get(slot) else {
        return;
    };

    model.option_focus = slot;
    model.zone = Zone::Options;
    let value = setting.value(model);

    if setting.choices().is_empty() {
        setting.set(model, 1 - value);
        model.dropdown = None;
    } else if model.dropdown == Some(slot) {
        model.dropdown = None;
    } else {
        model.dropdown = Some(slot);
        model.dropdown_focus = value;
    }
}

pub fn choose(model: &mut Model, option: usize) {
    if let Some(slot) = model.dropdown.take()
        && let Some(&setting) = model.visible_settings().get(slot)
        && option < setting.choices().len()
    {
        setting.set(model, option);
    }
}

pub fn active_menu(model: &Model, layout: &Layout) -> Option<(Setting, Dropdown)> {
    let slot = model.dropdown?;
    let setting = *model.visible_settings().get(slot)?;

    Some((setting, dropdown(layout, slot, setting)))
}

fn dropdown(layout: &Layout, slot: usize, setting: Setting) -> Dropdown {
    layout
        .popup
        .wide_dropdown(slot as i32, setting.choices().len(), layout.dropdown_bounds)
}

pub fn paint(painter: &mut Painter<'_>, view: &View<'_>) {
    let model = view.model;
    let popup = view.layout.popup;
    let mut brush = painter.brush();
    popup.paint(&mut brush);

    for (slot, &setting) in model.visible_settings().iter().enumerate() {
        let row = slot as i32;
        let state = State {
            focus: view.keyboard_navigation()
                && model.zone == Zone::Options
                && model.option_focus == slot
                && model.dropdown.is_none(),
            selected: model.dropdown == Some(slot),
            ..State::default()
        };

        let tint = view.tint(Hit::Setting(slot));
        let popup = popup.row_feedback(tint);
        let value = setting.value(model);
        let choices = setting.choices();

        if choices.is_empty() {
            popup.switch(&mut brush, row, setting.label(), value != 0, state);
        } else {
            popup.label(
                &mut brush,
                row,
                setting.label(),
                State {
                    focus: false,
                    ..state
                },
            );
            dropdown(view.layout, slot, setting).paint_feedback(
                &mut brush,
                choices[value],
                state,
                Some(tint),
            );
        }
    }

    if let Some((setting, menu)) = active_menu(model, view.layout) {
        menu.paint_menu_feedback(
            &mut brush,
            setting.value(model),
            |option| State {
                focus: view.keyboard_navigation() && model.dropdown_focus == option,
                ..State::default()
            },
            |option| setting.choices()[option],
            |option| Some(view.tint(Hit::Option(option))),
        );
    }
}
