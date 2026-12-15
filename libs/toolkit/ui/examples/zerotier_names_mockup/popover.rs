//! The ZeroTier network page as the panel paints it, with the proposed
//! member-row additions. Geometry matches `panel/src/zerotier/paint.rs`:
//! `ServiceCard` rows of 36, a 44 sub-header, a 388 wide card.
use stilra_ui::{
    Brush, IconKind as I, Rect, TextEdit,
    interact::State,
    text::Style,
    widgets::{Button, DeviceRow, Disclosure, Presence as Dot, PropertyRow},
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

pub struct Page<'a> {
    pub members: &'a [Member<'a>],
    pub hover: Option<usize>,
    pub focus: Option<usize>,
    /// Row being renamed, its edit state and the discovered name shown while empty.
    pub editing: Option<(usize, &'a TextEdit, &'a str)>,
}

pub fn height(page: &Page) -> i32 {
    SUBHEADER + ROW * (FIRST + page.members.len() as i32) + BOTTOM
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

fn member_line(brush: &mut Brush, rect: Rect, member: &Member, state: State, slot: usize) {
    DeviceRow::new(rect, member.name, 200 + slot)
        .source(member.source)
        .address(Some(member.ip))
        .presence(match member.presence {
            Presence::Online => Dot::Online,
            Presence::Unreachable => Dot::Unreachable,
            Presence::Unknown => Dot::Unknown,
        })
        .paint(brush, state, State::default());
}

fn editor(brush: &mut Brush, rect: Rect, member: &Member, edit: &TextEdit, discovered: &str) {
    let presence = match member.presence {
        Presence::Online => Dot::Online,
        Presence::Unreachable => Dot::Unreachable,
        Presence::Unknown => Dot::Unknown,
    };
    DeviceRow::edit(brush, rect, 230, presence, edit, discovered);
}
