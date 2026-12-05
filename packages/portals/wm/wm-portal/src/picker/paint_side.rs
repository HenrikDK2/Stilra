//! Right column: what the app sees, source facts and stream options.
use super::{
    hit::Hit,
    images::Subject,
    model::{Choice, FRAME_RATES, STREAM_SIZES, Setting, Zone, ultrawide_name},
    paint::View,
    ui::{
        painter::{Painter, State},
        widgets::{BODY, SMALL},
    },
};

use stilra_ui::Rect;

pub fn side(painter: &mut Painter<'_>, view: &View<'_>) {
    let layout = view.layout;
    let theme = painter.theme;

    painter.fill(layout.preview, 10, theme.off);

    let subject = match &view.model.choice {
        Some(Choice::Window(handle)) => Some(Subject::Window(*handle)),
        Some(Choice::Output(name) | Choice::Ultrawide(name, _)) => {
            Some(Subject::Output(name.clone()))
        }
        Some(Choice::Region(_)) | None => None,
    };

    if let Some(image) = subject
        .as_ref()
        .and_then(|subject| view.images.get(subject))
    {
        let scale = (layout.preview.width as f32 / image.width as f32)
            .min(layout.preview.height as f32 / image.height as f32);
        let size = (
            (image.width as f32 * scale) as i32,
            (image.height as f32 * scale) as i32,
        );
        let at = layout.preview.place(size.0, size.1, 0.5, 0.5);
        let output_scale = painter.scale();

        painter.canvas.blit(
            &image.pixels,
            image.width,
            image.height,
            at.scaled(output_scale).raster(),
        );
    }

    let caption = format!("What {} sees", view.model.context.app_label());
    let width = painter.text.measure(&caption, SMALL) + 20;

    painter.chip(
        Rect::new(layout.preview.x + 8, layout.preview.y + 8, width, 22),
        &caption,
        theme.text1,
    );

    let (source, size, color) = facts(view);
    let rows = [("Source", source), ("Size", size), ("Color", color)];

    for (row, (label, value)) in rows.iter().enumerate() {
        painter.row(layout.kv.offset(0, row as i32 * 20), label, value);
    }

    for (slot, (setting, rect)) in layout.settings.iter().enumerate() {
        let state = State {
            hover: view.hovered(Hit::Setting(slot)),
            focus: view.model.zone == Zone::Options && view.model.focus == slot,
            ..State::default()
        };

        setting_row(painter, view, *setting, *rect, state);
    }

    if let Some((_, last)) = layout.settings.last() {
        painter.label(
            "Notifications hidden · change in panel",
            SMALL,
            last.x,
            last.bottom() + 10,
            theme.text3,
        );
    }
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

    painter.label(
        label,
        BODY,
        rect.x,
        rect.y + (rect.height - BODY.line()) / 2,
        theme.text1,
    );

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

    match value {
        Some(value) => {
            let box_rect = Rect::new(rect.right() - 120, rect.y + 3, 120, rect.height - 6);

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
