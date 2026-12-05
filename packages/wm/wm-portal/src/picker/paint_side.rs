//! Right column: what the app sees, source facts and stream options.
use super::{
    hit::Hit,
    images::{Subject, show_image},
    model::{Choice, FRAME_RATES, STREAM_SIZES, Setting, Zone, ultrawide_name},
    paint::View,
    ui::{
        painter::{Painter, State},
        widgets::SMALL,
    },
};

use stilra_ui::Rect;

pub fn side(painter: &mut Painter<'_>, view: &View<'_>) {
    let layout = view.layout;

    if layout.preview.height > 0 {
        preview(painter, view);
    }

    if layout.kv.height > 0 {
        let (source, size, color) = facts(view);
        let rows = [("Source", source), ("Size", size), ("Color", color)];

        for (row, (label, value)) in rows.iter().enumerate() {
            painter.row(layout.kv.offset(0, row as i32 * 20), label, value);
        }
    }

    for (slot, (setting, rect)) in layout.settings.iter().enumerate() {
        let state = State {
            hover: view.hovered(Hit::Setting(slot)),
            focus: view.model.zone == Zone::Options && view.model.focus == slot,
            ..State::default()
        };

        setting_row(painter, view, *setting, *rect, state);
    }
}

fn preview(painter: &mut Painter<'_>, view: &View<'_>) {
    let preview = view.layout.preview;

    let subject = match &view.model.choice {
        Some(Choice::Window(handle)) => Some(Subject::Window(*handle)),
        Some(Choice::Output(name) | Choice::Ultrawide(name, _)) => {
            Some(Subject::Output(name.clone()))
        }
        Some(Choice::Region(_)) | None => None,
    };

    let image = subject
        .as_ref()
        .and_then(|subject| view.images.get(subject));
    show_image(painter, image, preview);
    let caption = format!("What {} sees", view.model.context.app_label());
    let caption = painter.text.ellipsize(&caption, SMALL, preview.width - 36);
    let width = painter.text.measure(&caption, SMALL) + 20;

    painter.chip(
        Rect::new(preview.x + 8, preview.y + 8, width, 22),
        &caption,
        painter.theme.text1,
    );
}

fn setting_row(
    painter: &mut Painter<'_>,
    view: &View<'_>,
    setting: Setting,
    rect: Rect,
    state: State,
) {
    let theme = painter.theme;
    let settings = &view.model.settings;

    let label = match setting {
        Setting::StreamSize => "Stream size",
        Setting::HideCursor => "Hide cursor",
        Setting::FrameRate => "Max frame rate",
        Setting::OnResize => "On resize",
        Setting::Switchable => "Switch source later",
    };

    let value = match setting {
        Setting::StreamSize => Some(STREAM_SIZES[settings.stream_size].to_owned()),
        Setting::FrameRate => {
            Some(FRAME_RATES[settings.frame_rate].map_or("Auto".into(), |fps| format!("{fps} fps")))
        }
        Setting::OnResize => Some(
            if settings.resize {
                "Follow window"
            } else {
                "Fit"
            }
            .to_owned(),
        ),
        Setting::HideCursor | Setting::Switchable => None,
    };

    let control_width = if value.is_some() {
        (rect.width / 2).min(120)
    } else {
        36
    };
    let label = painter
        .text
        .ellipsize(label, SMALL, rect.width - control_width - 6);
    painter.label(
        &label,
        SMALL,
        rect.x,
        rect.y + (rect.height - SMALL.line()) / 2,
        theme.text1,
    );

    match value {
        Some(value) => {
            let control_x = rect.right() - control_width;
            let box_rect = Rect::new(control_x, rect.y + 1, control_width, rect.height - 2);
            let value = painter.text.ellipsize(&value, SMALL, control_width - 6);

            painter.fill(box_rect, 8, theme.card);
            painter.ring(box_rect, 8, 1, theme.border);
            painter.label_centered(&value, SMALL, box_rect, theme.text1);

            if state.focus {
                painter.focus_ring(box_rect, 8);
            }
        }
        None => {
            let on = if setting == Setting::HideCursor {
                settings.hide_cursor
            } else {
                settings.switchable
            };

            painter.toggle(
                Rect::new(rect.right() - 36, rect.y, 36, rect.height),
                on,
                state,
            );
        }
    }
}

/// Source title, size and color of the current choice.
fn facts(view: &View<'_>) -> (String, String, String) {
    let catalog = view.catalog;

    match &view.model.choice {
        Some(Choice::Window(handle)) => match catalog.toplevel(*handle) {
            Some(toplevel) => (
                toplevel.title.clone(),
                format!("{} × {}", toplevel.width, toplevel.height),
                "SDR".into(),
            ),
            None => ("—".into(), "—".into(), "—".into()),
        },
        Some(Choice::Output(name)) => match catalog.output(name) {
            Some(output) => (
                format!("Screen {name}"),
                format!("{} × {}", output.mode.width, output.mode.height),
                if output.mode.hdr { "HDR" } else { "SDR" }.into(),
            ),
            None => ("—".into(), "—".into(), "—".into()),
        },
        Some(Choice::Ultrawide(name, part)) => (
            format!("{name} · {}", ultrawide_name(*part)),
            "—".into(),
            "SDR".into(),
        ),
        Some(Choice::Region(source)) => (source.label(), "—".into(), "SDR".into()),
        None => ("Nothing selected".into(), "—".into(), "—".into()),
    }
}
