use files_ops::compress::ArchiveFormat;
use stilra_sys::time::monotonic_ns;

use stilra_app::ui::{
    Brush, IconKind, Rect,
    interact::State,
    text::Style,
    widgets::{Button, ButtonStrip, DialogCard, Dropdown, Kind, TextField},
};

use super::{
    super::{super::layout::Layout, Operations, Target},
    CompressEdit, Focus,
};

/// Width of the label column; controls start one 8 px gap after it.
const LABEL: i32 = 64;
/// The suffix trigger beside the name field; its list has exactly the same x and width.
const SUFFIX: i32 = 96;
const NOTE: Style = Style::new(12, 450);

/// Row positions shared by painting and hit testing.
pub(super) struct Geometry {
    card: DialogCard,
    pub name: Rect,
    pub suffix: Rect,
    note: Rect,
    pub actions: ButtonStrip,
    list: Rect,
}

impl Geometry {
    pub fn new(layout: Layout) -> Self {
        let list = layout.list.area();
        let card = DialogCard::centered(list, 420, 184);
        let control = |offset, height| {
            let row = card.row(offset, height);

            Rect::new(row.x + LABEL + 8, row.y, row.width - LABEL - 8, row.height)
        };

        let row = control(72, 32);

        Self {
            card,
            name: Rect::new(row.x, row.y, row.width - SUFFIX - 4, row.height),
            suffix: Rect::new(row.right() - SUFFIX, row.y, SUFFIX, row.height),
            note: control(108, 16),
            actions: ButtonStrip::new(card.footer(), 2).trailing(96),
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

        let geometry = Geometry::new(layout);

        if edit.menu {
            return geometry.format_hit(x, y).map(Target::CompressFormat);
        }

        geometry
            .actions
            .hit(x, y)
            .map(Target::CompressAction)
            .or_else(|| {
                geometry
                    .suffix
                    .contains(x, y)
                    .then_some(Target::CompressSuffix)
            })
    }

    pub(in super::super) fn paint_compress(
        &self,
        brush: &mut Brush,
        layout: Layout,
        tint: &impl Fn(Target) -> f32,
    ) {
        let Some(edit) = &self.compress else {
            return;
        };

        let geometry = Geometry::new(layout);
        let card = geometry.card;
        let theme = brush.theme;
        card.paint_scrim(brush);
        card.paint_bordered(brush);

        let title = card.row(12, 24);
        brush.label_left("Compress", Style::new(16, 650), title, theme.text1);
        let detail = card.row(40, 18);
        brush.label_left(&edit.summary, Style::new(13, 450), detail, theme.text2);

        let label = |brush: &mut Brush, control: Rect, text: &str, ink| {
            let area = Rect::new(control.x - LABEL - 8, control.y, LABEL, control.height);
            brush.label_left(text, Style::new(13, 450), area, ink);
        };

        label(brush, geometry.name, "Name", theme.text2);
        TextField::new(geometry.name)
            .style(Style::new(14, 500))
            .paint(brush, &edit.name, edit.focus == Focus::Name);
        paint_note(brush, geometry.note, edit);

        let keyboard = |focus| edit.keyboard && edit.focus == focus;
        geometry
            .menu()
            .selected_amount(edit.open.amount(monotonic_ns()))
            .paint_feedback(
                brush,
                &format!(".{}", edit.format.suffix()),
                State {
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
            Button::new(geometry.actions.button(index), text)
                .kind(kind)
                .focus_amount(edit.ring[focus as usize].amount(now))
                .pointer_tint(tint(Target::CompressAction(index)))
                .paint(brush, state);
        }

        if edit.menu {
            paint_formats(brush, &geometry, edit, tint);
        }
    }
}

/// Reserved line under the name: an invalid name or the number it will take.
fn paint_note(brush: &mut Brush, row: Rect, edit: &CompressEdit) {
    let theme = brush.theme;

    let (icon, text, ink) = match (&edit.renamed, edit.valid()) {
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
