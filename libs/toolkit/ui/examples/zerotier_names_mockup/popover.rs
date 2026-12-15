//! The ZeroTier network page as the panel paints it, with the proposed
//! member-row additions. Geometry matches `panel/src/zerotier/paint.rs`:
//! `ServiceCard` rows of 36, a 44 sub-header, a 388 wide card.
use stilra_ui::{
    Brush, IconKind as I, Rect, TextEdit,
    interact::State,
    text::Style,
    widgets::{Button, Disclosure, KeyHint, PropertyRow, Row, TextField},
};

pub const WIDTH: i32 = 388;
pub const ROW: i32 = 36;
const SUBHEADER: i32 = 44;
const BOTTOM: i32 = 8;
// Status, address, the collapsed IDs disclosure, then the section heading.
const FIRST: i32 = 4;
pub const SHADOW: i32 = 3;
const RADIUS: i32 = 12;

#[derive(Clone, Copy, PartialEq)]
pub enum Presence {
    Online,
    Unreachable,
    Unknown,
}

#[derive(Clone, Copy)]
pub struct Member<'a> {
    pub name: &'a str,
    /// Where the name came from, shown quietly after it.
    pub source: &'a str,
    pub ip: &'a str,
    pub presence: Presence,
}

pub enum Footer<'a> {
    None,
    /// Keys to rename; shown while a row has keyboard focus.
    Hint(&'a str),
    /// While editing: the keys and what an empty name does.
    Editing(&'a str),
    Error(&'a str),
}

pub struct Page<'a> {
    pub members: &'a [Member<'a>],
    pub hover: Option<usize>,
    pub focus: Option<usize>,
    pub editing: Option<(usize, &'a TextEdit, bool)>,
    pub footer: Footer<'a>,
}

pub fn height(page: &Page) -> i32 {
    SUBHEADER + ROW * (FIRST + page.members.len() as i32 + 1) + BOTTOM
}

pub fn row(area: Rect, index: i32) -> Rect {
    Rect::new(
        area.x + 12,
        area.y + SUBHEADER + ROW * index,
        area.width - 24,
        ROW,
    )
}

pub fn member_row(area: Rect, member: usize) -> Rect {
    row(area, FIRST + member as i32)
}

const NOTE: Style = Style::new(12, 400);

pub fn paint(brush: &mut Brush, area: Rect, page: &Page) {
    let visible = area.inset(SHADOW);
    brush.shadowed_panel_glass(visible, RADIUS, SHADOW, brush.theme.panel_detail());
    let clip = brush.painter.clip();
    brush.painter.set_clip(clip.intersection(visible));
    subheader(brush, visible, "Studio");
    let area = visible;
    let t = brush.theme;
    let status = PropertyRow::value(row(area, 0), "Authorized", 200)
        .positive(true)
        .value_style(Style::new(13, 500));
    status.paint(brush, State::default());
    brush.label_left(
        "This device",
        Style::new(14, 600),
        row(area, 0).inset(6),
        t.text1,
    );
    PropertyRow::new(row(area, 1), "My virtual IP", "10.147.17.5", 201)
        .icon(I::Plug)
        .value_style(Style::new(14, 500))
        .ink(t.text1)
        .paint(brush, State::default());
    let ids = row(area, 2);
    Disclosure::new(
        Rect::new(ids.x + 4, ids.y, ids.width - 8, ids.height),
        "Network and device IDs",
        false,
    )
    .paint(brush, State::default());
    group(
        brush,
        row(area, 3),
        &format!("Other members ({})", page.members.len()),
        "Live",
    );
    for (index, member) in page.members.iter().enumerate() {
        let rect = member_row(area, index);
        match page.editing {
            Some((editing, edit, error)) if editing == index => {
                editor(brush, rect, member, edit, error)
            }
            _ => member_line(
                brush,
                rect,
                member,
                State {
                    hover: page.hover == Some(index),
                    focus: page.focus == Some(index),
                    ..State::default()
                },
                index,
            ),
        }
    }
    footer(
        brush,
        row(area, FIRST + page.members.len() as i32),
        &page.footer,
    );
    brush.painter.set_clip(clip);
}

fn subheader(brush: &mut Brush, area: Rect, title: &str) {
    let back = Rect::new(area.x + 8, area.y + 8, 32, 32);
    Button::glyph(back, I::ChevronLeft, 195, 18).paint(brush, State::default());
    let rect = Rect::new(back.right(), back.y, area.width - 56, 32);
    brush.label_left(title, Style::new(16, 600), rect, brush.theme.text1);
    brush.separator(Rect::new(
        area.x + 12,
        back.bottom() + 2,
        area.width - 24,
        1,
    ));
}

fn group(brush: &mut Brush, rect: Rect, title: &str, note: &str) {
    let area = rect.inset(6);
    let style = Style::new(14, 600);
    let left = area.x + brush.text.measure(title, style) + 12;
    brush.label_left(title, style, area, brush.theme.text1);
    let mut right = area.right();
    let space = Rect::from_edges(left, area.y, right, area.bottom());
    brush.label_right(note, NOTE, space, brush.theme.text2);
    right -= brush.text.measure(note, NOTE) + 12;
    brush.separator(Rect::new(left, area.center().1, right - left, 1));
}

/// A member row: the panel's `Row::choice`, a presence dot on its icon, the
/// source of the name after it, and the address on the right.
fn member_line(brush: &mut Brush, rect: Rect, member: &Member, state: State, slot: usize) {
    let (name, note) = (Style::new(14, 400), Style::new(13, 400));
    let ip = brush.text.measure(member.ip, note).min(rect.width / 2 - 24) + 4;
    let source = brush.text.measure(member.source, NOTE) + 8;
    // The name gets what the address and the source leave; the source follows
    // the name as drawn, so a truncated name still keeps it in view.
    let room = rect.width - 28 - (ip + 18) - source;
    Row::choice(rect, member.name, 200 + slot)
        .style(name)
        .leading_icon(Some(I::Monitor))
        .leading_insets(12, 28)
        .trailing_icon(Some(I::ChevronRight))
        .reserve_right(ip + 18 + source)
        .paint(brush, state);
    let value = Rect::new(rect.right() - 32 - ip, rect.y, ip, rect.height);
    brush.label_right(member.ip, note, value, brush.theme.text2);
    let start = rect.x + 28 + brush.text.measure(member.name, name).min(room) + 8;
    let space = Rect::from_edges(start, rect.y, value.x - 4, rect.bottom());
    brush.label_left(member.source, NOTE, space, brush.theme.text2);
    dot(brush, rect, member.presence);
}

fn dot(brush: &mut Brush, rect: Rect, presence: Presence) {
    let t = brush.theme;
    let (fill, ring) = match presence {
        Presence::Online => (t.positive(), true),
        Presence::Unreachable => (t.error_text(), true),
        Presence::Unknown => (t.text2, false),
    };
    let center = (rect.x + 12 + 7, rect.y + 25);
    let disc = Rect::new(center.0 - 4, center.1 - 4, 8, 8);
    brush.painter.fill(disc.inset(-2), 6, t.panel_detail());
    if ring {
        brush.painter.fill(disc, 4, fill);
    } else {
        brush.painter.ring(disc, 4, 1, fill);
    }
}

/// Inline rename: the field takes the name's place, the icon stays.
fn editor(brush: &mut Brush, rect: Rect, member: &Member, edit: &TextEdit, error: bool) {
    Row::choice(rect, "", 230)
        .leading_icon(Some(I::Monitor))
        .leading_insets(12, 28)
        .paint(brush, State::default());
    dot(brush, rect, member.presence);
    let field = Rect::from_edges(rect.x + 28, rect.y + 2, rect.right() - 4, rect.bottom() - 2);
    TextField::new(field).error(error).paint(brush, edit, true);
}

fn footer(brush: &mut Brush, rect: Rect, footer: &Footer) {
    let t = brush.theme;
    let area = rect.inset(6);
    match footer {
        Footer::None => {}
        Footer::Hint(text) => {
            let key = Rect::new(
                area.x,
                area.y + 6,
                KeyHint::width(brush, "F2", "Rename"),
                KeyHint::HEIGHT,
            );
            KeyHint::new(key, "F2", "Rename").paint(brush);
            brush.label_left(
                text,
                NOTE,
                Rect::from_edges(key.right() + 10, area.y, area.right(), area.bottom()),
                t.text2,
            );
        }
        Footer::Editing(text) => {
            let mut x = area.x;
            for (key, verb) in [("↵", "Save"), ("Esc", "Cancel")] {
                let rect = Rect::new(
                    x,
                    area.y + 6,
                    KeyHint::width(brush, key, verb),
                    KeyHint::HEIGHT,
                );
                KeyHint::new(rect, key, verb).paint(brush);
                x = rect.right() + 6;
            }
            brush.label_left(
                text,
                NOTE,
                Rect::from_edges(x + 4, area.y, area.right(), area.bottom()),
                t.text2,
            );
        }
        Footer::Error(text) => brush.label_left(text, Style::new(13, 400), area, t.error_text()),
    }
}
