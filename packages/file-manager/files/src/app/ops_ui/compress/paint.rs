use files_ops::compress::ArchiveFormat;
use stilra_sys::time::monotonic_ns;

use stilra_app::ui::{
    Brush, IconKind, Rect,
    interact::State,
    text::Style,
    widgets::{Button, Checkbox, Dropdown, Kind, Modal, TextField},
};

use super::{
    super::{super::layout::Layout, Layer, Operations, Target},
    CompressEdit, Focus,
};

/// Width of the label column; controls start one 8 px gap after it.
const LABEL: i32 = 64;
/// The suffix trigger beside the name field; its list has exactly the same x and width.
const SUFFIX: i32 = 96;
const NOTE: Style = Style::new(12, 450);

/// Summary line, gap, name row, gap and the reserved note line.
const SUMMARY: i32 = 20;
const FIELD_TOP: i32 = SUMMARY + 12;
const FIELD: i32 = 32;
const NOTE_TOP: i32 = FIELD_TOP + FIELD + 4;
const CONTENT: i32 = NOTE_TOP + 16;

/// Row positions shared by painting and hit testing.
pub(super) struct Geometry {
    modal: Modal,
    pub name: Rect,
    pub suffix: Rect,
    pub encrypt: Rect,
    pub password: Rect,
    pub confirm: Rect,
    note: Rect,
    /// Cancel, then the trailing primary Compress.
    pub actions: [Rect; 2],
    list: Rect,
}

impl Geometry {
    pub fn new(layout: Layout, edit: &CompressEdit) -> Self {
        let list = layout.list.area();
        let height = if edit.passwords.is_some() {
            CONTENT + 92
        } else {
            CONTENT
        };
        let modal = Modal::new(list, Modal::WIDTH, 1, height);
        let content = modal.content();
        let control = |offset, height| {
            Rect::new(
                content.x + LABEL + 8,
                content.y + offset,
                content.width - LABEL - 8,
                height,
            )
        };

        let row = control(FIELD_TOP, FIELD);

        Self {
            modal,
            name: Rect::new(row.x, row.y, row.width - SUFFIX - 4, row.height),
            suffix: Rect::new(row.right() - SUFFIX, row.y, SUFFIX, row.height),
            note: control(NOTE_TOP, 16),
            encrypt: modal.title().place(120, 24, 1., 0.5),
            password: control(CONTENT + 4, FIELD),
            confirm: control(CONTENT + 4 + FIELD + 8, FIELD),
            actions: modal.buttons(),
            list,
        }
    }

    /// One dropdown drives both trigger and list, so their edges cannot drift apart.
    fn menu(&self) -> Dropdown {
        Dropdown::new(self.suffix, ArchiveFormat::ALL.len()).in_menu(self.list)
    }

    /// The open list's rectangle.
    pub fn menu_area(&self) -> Rect {
        self.menu()
            .menu_area()
            .expect("in_menu dropdown has a list")
    }

    pub fn format_hit(&self, x: i32, y: i32) -> Option<usize> {
        self.menu()
            .options(0)
            .find(|(_, area)| area.contains(x, y))
            .map(|(index, _)| index)
    }
}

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

        geometry.modal.paint(brush, "Compress");
        let content = geometry.modal.content();
        let detail = Rect::new(content.x, content.y, content.width, SUMMARY);
        brush.label_left(&edit.summary, Modal::BODY, detail, theme.text2);

        let label = |brush: &mut Brush, control: Rect, text: &str, ink| {
            let area = Rect::new(control.x - LABEL - 8, control.y, LABEL, control.height);
            brush.label_left(text, Modal::BODY, area, ink);
        };

        label(brush, geometry.name, "Name", theme.text2);
        TextField::new(geometry.name)
            .style(Style::new(14, 400))
            .paint(brush, &edit.name, edit.focus == Focus::Name);
        paint_note(brush, geometry.note, edit);

        paint_passwords(brush, &geometry, edit, tint(Target::CompressEncrypt));
        let keyboard = |focus| edit.keyboard && edit.focus == focus;
        geometry
            .menu()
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

        let enabled = State {
            disabled: !edit.valid(),
            ..State::default()
        };

        let now = monotonic_ns();

        for (index, (text, kind, state, focus)) in [
            ("Cancel", Kind::Secondary, State::default(), Focus::Cancel),
            ("Compress", Kind::Primary, enabled, Focus::Create),
        ]
        .into_iter()
        .enumerate()
        {
            Button::new(geometry.actions[index], text)
                .kind(kind)
                .radius(8)
                .focus_gap(0)
                .focus_amount(edit.ring[focus as usize].amount(now))
                .pointer_tint(tint(Target::CompressAction(index)))
                .paint(brush, state);
        }

        if edit.menu {
            paint_formats(brush, &geometry, edit, tint);
        }
    }
}

fn paint_passwords(brush: &mut Brush, geometry: &Geometry, edit: &CompressEdit, tint: f32) {
    Checkbox::new(geometry.encrypt, edit.passwords.is_some())
        .label("Encrypt ZIP")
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
        ("Confirm", geometry.confirm, &fields.confirm, Focus::Confirm),
    ] {
        let label = Rect::new(geometry.modal.content().x, area.y, LABEL, area.height);
        brush.label_left(name, Modal::BODY, label, brush.theme.text2);
        TextField::new(area)
            .password(true)
            .error(focus == Focus::Confirm && error.is_some())
            .paint(brush, field, edit.focus == focus);
    }
    let area = geometry.confirm;
    let note = Rect::new(area.x, area.bottom() + 4, area.width, 16);
    brush.label_left(
        error.unwrap_or("AES-256 · File names stay visible"),
        NOTE,
        note,
        brush.theme.text2,
    );
}

/// Reserved line under the name: an invalid name or the number it will take.
fn paint_note(brush: &mut Brush, row: Rect, edit: &CompressEdit) {
    let theme = brush.theme;

    let (icon, text, ink) = match (&edit.renamed, edit.name_valid()) {
        (_, false) => (
            IconKind::Close,
            "Enter an archive name".to_owned(),
            theme.text2,
        ),
        (Some(free), true) => (
            IconKind::Plus,
            format!("Saved as {free}"),
            theme.accent_text,
        ),
        (None, true) => return,
    };

    brush
        .painter
        .file_symbol(icon, Rect::new(row.x, row.y, 16, 16), 12, ink);
    brush.label_left(
        &text,
        NOTE,
        Rect::new(row.x + 20, row.y, row.width - 20, 16),
        ink,
    );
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
