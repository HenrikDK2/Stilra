use files_ops::compress::ArchiveFormat;
use stilra_sys::time::monotonic_ns;

use stilra_app::ui::{
    Brush, IconKind, Rect, Text,
    interact::State,
    text::Style,
    widgets::{Checkbox, DialogActions, DialogHeading, FormRow, Modal, TextField},
};

use super::{
    super::{super::layout::Layout, Layer, Operations, Target},
    CompressEdit, Focus,
};

use super::geometry::Geometry;
const NOTE: Style = Modal::DETAIL;

impl Operations {
    pub(in super::super) fn compress_target(
        &self,
        layout: Layout,
        x: i32,
        y: i32,
    ) -> Option<Target> {
        let edit = self.compress.as_ref()?;

        let geometry = Geometry::new(layout, edit);

        if edit.menu {
            return geometry.format_hit(x, y).map(Target::CompressFormat);
        }

        if geometry.encrypt.contains(x, y) && edit.format == ArchiveFormat::Zip {
            return Some(Target::CompressEncrypt);
        }

        geometry
            .actions
            .iter()
            .position(|area| area.contains(x, y))
            .filter(|&index| index == 0 || edit.valid())
            .map(Target::CompressAction)
            .or_else(|| {
                (edit.passwords.is_none() && geometry.suffix.contains(x, y))
                    .then_some(Target::CompressSuffix)
            })
    }

    pub(in super::super) fn paint_compress(
        &self,
        brush: &mut Brush,
        layout: Layout,
        layer: Layer,
        tint: &impl Fn(Target) -> f32,
    ) {
        let Some(edit) = &self.compress else {
            return;
        };

        let geometry = Geometry::new(layout, edit);
        let theme = brush.theme;

        if layer.scrim() {
            Modal::paint_scrim(brush, geometry.list);
        }

        if !layer.card() {
            return;
        }

        geometry.modal.paint_card(brush);
        paint_summary(brush, &geometry, edit);
        for (area, label) in [(geometry.name, "Archive name"), (geometry.suffix, "Format")] {
            brush.label_left(
                label,
                Modal::BODY,
                Rect::new(area.x, area.y - 24, area.width, 20),
                theme.text1,
            );
        }
        TextField::new(geometry.name)
            .error(!edit.name_valid())
            .style(Style::new(14, 400))
            .paint(brush, &edit.name, edit.focus == Focus::Name);
        paint_note(brush, geometry.note, edit);

        paint_passwords(brush, &geometry, edit, tint(Target::CompressEncrypt));
        let keyboard = |focus| edit.keyboard && edit.focus == focus;
        geometry
            .trigger()
            .selected_amount(edit.open.amount(monotonic_ns()))
            .paint_feedback(
                brush,
                &format!(".{}", edit.format.suffix()),
                State {
                    disabled: edit.passwords.is_some(),
                    selected: edit.menu,
                    focus: keyboard(Focus::Format),
                    ..State::default()
                },
                Some(tint(Target::CompressSuffix)),
            );

        let now = monotonic_ns();
        let rings =
            [Focus::Cancel, Focus::Create].map(|focus| edit.ring[focus as usize].amount(now));
        DialogActions::new("Compress")
            .enabled(edit.valid())
            .focus_rings(Some(rings))
            .pointer_tint([0, 1].map(|index| tint(Target::CompressAction(index))))
            .paint_in(brush, geometry.actions);

        if edit.menu {
            paint_formats(brush, &geometry, edit, tint);
        }
    }
}

fn paint_summary(brush: &mut Brush, geometry: &Geometry, edit: &CompressEdit) {
    let mut row = geometry.modal.title();
    row.height = 44;
    if edit.menu {
        row.width = geometry.name.width;
    }
    // Leave room for DialogHeading's 36 px icon and 12 px gap.
    let summary = subtitle(brush.text, edit, row.width - 48);
    DialogHeading::new(IconKind::Archive, "Create archive", &summary).paint(brush, row);
}

pub(super) fn subtitle(text: &mut Text, edit: &CompressEdit, width: i32) -> String {
    let (source, size) = &edit.summary;
    let suffix = size.as_deref().unwrap_or_default();
    let room = (width - text.measure(suffix, Modal::BODY) - 4).max(0);
    let mut summary = text.ellipsize(source, Modal::BODY, room);
    summary.push_str(suffix);
    summary
}

fn paint_passwords(brush: &mut Brush, geometry: &Geometry, edit: &CompressEdit, tint: f32) {
    Checkbox::new(geometry.encrypt, edit.passwords.is_some())
        .label("Encrypt with a password")
        .check_amount(edit.checked.amount(monotonic_ns()))
        .pointer_tint(tint)
        .paint(
            brush,
            State {
                disabled: edit.format != ArchiveFormat::Zip,
                focus: edit.keyboard && edit.focus == Focus::Encrypt,
                ..State::default()
            },
        );

    if edit.format != ArchiveFormat::Zip {
        let c = geometry.modal.content();
        brush.label_right(
            "ZIP only",
            NOTE,
            Rect::new(
                geometry.encrypt.right(),
                geometry.encrypt.y,
                c.width - geometry.encrypt.width,
                geometry.encrypt.height,
            ),
            brush.theme.text2,
        );
    }
    let Some(fields) = &edit.passwords else {
        return;
    };
    let error = fields.error();
    for (name, area, field, focus) in [
        (
            "Password",
            geometry.password,
            &fields.password,
            Focus::Password,
        ),
        (
            "Confirm password",
            geometry.confirm,
            &fields.confirm,
            Focus::Confirm,
        ),
    ] {
        let label = Rect::new(area.x, area.y - 24, area.width, 20);
        brush.label_left(name, Modal::BODY, label, brush.theme.text1);
        TextField::new(area)
            .password(true)
            .error(
                field.value().len() > super::PASSWORD_BYTES
                    || (focus == Focus::Confirm && error.is_some()),
            )
            .paint(brush, field, edit.focus == focus);
    }
    let area = geometry.confirm;
    let note = Rect::new(
        geometry.password.x,
        area.bottom() + 8,
        geometry.modal.content().width,
        20,
    );
    brush.label_left(
        error.unwrap_or("AES-256 encrypts contents. File names stay visible."),
        NOTE,
        note,
        if error.is_some() {
            brush.theme.error_text()
        } else {
            brush.theme.text2
        },
    );
}

/// Reserved line under the name: an invalid name or the number it will take.
fn paint_note(brush: &mut Brush, row: Rect, edit: &CompressEdit) {
    let theme = brush.theme;

    let (icon, text, ink) = match (&edit.renamed, edit.name_valid()) {
        (_, false) => (
            IconKind::Close,
            "Enter a valid archive name".to_owned(),
            theme.error_text(),
        ),
        (Some(free), true) => (
            IconKind::Plus,
            format!("Saved as {free}"),
            theme.accent_text,
        ),
        (None, true) => return,
    };

    FormRow::new(row).paint_note(brush, icon, &text, ink);
}

/// The format list: just the suffixes, the current one checked.
fn paint_formats(
    brush: &mut Brush,
    geometry: &Geometry,
    edit: &CompressEdit,
    tint: &impl Fn(Target) -> f32,
) {
    let menu = geometry.menu();
    let all = ArchiveFormat::ALL;
    let selected = all
        .iter()
        .position(|&format| format == edit.format)
        .unwrap_or(0);
    let labels: Vec<String> = all
        .iter()
        .map(|format| format!(".{}", format.suffix()))
        .collect();

    menu.paint_menu_feedback(
        brush,
        selected,
        |index| State {
            focus: edit.keyboard && index == selected,
            ..State::default()
        },
        |index| labels[index].as_str(),
        |index| Some(tint(Target::CompressFormat(index))),
    );
}
