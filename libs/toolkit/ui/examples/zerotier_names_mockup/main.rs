//! Standalone native mockups of nicknames on the ZeroTier member list: names
//! and their source, inline rename, empty and invalid names, Reset name, and
//! keyboard focus. Fixtures only; not production code. Built from existing
//! widgets (`Row`, `TextField`, `KeyHint`, `Menu`); no new element is needed.
//! `cargo run -p stilra-ui --example zerotier_names_mockup -- <output-dir>`
mod frost;
mod png;
mod popover;
mod scenes;

use popover::{Footer, Member, Page, Presence};
use std::path::{Path, PathBuf};
use stilra_ui::{
    Brush, Painter, Rect, Rgba, Scale, Shapes, Text, TextEdit, Theme,
    text::Style,
    widgets::{Menu, PopupItem},
};

const CAPTION: i32 = 44;
const MARGIN: i32 = 28;

const MEMBERS: [Member; 5] = [
    Member {
        name: "Mum’s laptop",
        source: "Nickname",
        ip: "10.147.17.23",
        presence: Presence::Online,
    },
    Member {
        name: "Studio PC",
        source: "Directory",
        ip: "10.147.17.31",
        presence: Presence::Online,
    },
    Member {
        name: "ANNS-PC",
        source: "NetBIOS",
        ip: "10.147.17.40",
        presence: Presence::Unreachable,
    },
    Member {
        name: "Ann’s MacBook Pro",
        source: "Bonjour",
        ip: "10.147.17.52",
        presence: Presence::Online,
    },
    Member {
        name: "4a2f9c",
        source: "ID",
        ip: "10.147.17.77",
        presence: Presence::Unknown,
    },
];

/// A member list with `name` and `source` swapped into one row.
fn members<'a>(row: usize, name: &'a str, source: &'a str) -> [Member<'a>; 5] {
    let mut list = MEMBERS;
    list[row].name = name;
    list[row].source = source;
    list
}

struct MenuAt {
    row: usize,
    hover: usize,
    reset: bool,
}

struct Panel<'a> {
    caption: &'a str,
    page: Page<'a>,
    menu: Option<MenuAt>,
}

const RENAME: [(&str, &str); 3] = [
    ("Rename", "F2"),
    ("Reset name", ""),
    ("Copy virtual IP", ""),
];

fn item(reset: bool) -> impl Fn(usize) -> PopupItem<'static> {
    move |index| {
        let (label, key) = RENAME[index];
        let mut item = PopupItem::new(label).shortcut(key);
        item.section = index == 2;
        item.enabled = index != 1 || reset;
        item
    }
}

fn render(out: &Path, name: &str, title: &str, panels: &[Panel<'_>]) {
    let areas: Vec<Rect> = panels
        .iter()
        .enumerate()
        .map(|(index, panel)| {
            let width = popover::WIDTH + 2 * popover::SHADOW;
            let x = MARGIN + index as i32 * (width + MARGIN);
            Rect::new(
                x,
                CAPTION + MARGIN,
                width,
                popover::height(&panel.page) + 2 * popover::SHADOW,
            )
        })
        .collect();
    let width =
        (MARGIN + areas.len() as i32 * (popover::WIDTH + 2 * popover::SHADOW + MARGIN)).max(980);
    let height = CAPTION + 2 * MARGIN + 28 + areas.iter().map(|a| a.height).max().unwrap_or(0);
    for (suffix, scale) in [("1x", Scale::ONE), ("2x", Scale::from_integer(2))] {
        let theme = Theme::default();
        let mut text = Text::new("Inter", "monospace");
        let mut shapes = Shapes::default();
        let physical = (
            scale.physical(width) as usize,
            scale.physical(height) as usize,
        );
        let mut pixels = vec![0u32; physical.0 * physical.1];
        {
            let mut painter = Painter::new(&mut pixels, (width, height), scale, &mut shapes);
            painter.fill(
                Rect::new(0, 0, width, height),
                0,
                Rgba::opaque(0x0b, 0x0c, 0x0f),
            );
            frost::wallpaper(
                &mut painter,
                &theme,
                Rect::new(0, CAPTION, width, height - CAPTION),
            );
        }
        for area in &areas {
            frost::blur(
                &mut pixels,
                physical.0,
                area.scaled(scale),
                scale.physical(12) as usize,
            );
        }
        shapes.begin_frost(theme.frost);
        {
            let mut painter = Painter::new(&mut pixels, (width, height), scale, &mut shapes);
            let mut brush = painter.widgets(&mut text, &theme);
            brush.label_left(
                title,
                Style::new(13, 600),
                Rect::new(MARGIN, 0, width - 2 * MARGIN, CAPTION),
                Rgba::opaque(0xe6, 0xe8, 0xec),
            );
            for (panel, area) in panels.iter().zip(&areas) {
                brush.painter.set_clip(*area);
                popover::paint(&mut brush, *area, &panel.page);
                brush.painter.set_clip(Rect::new(0, 0, width, height));
                label(&mut brush, panel.caption, *area);
            }
        }
        for (panel, area) in panels.iter().zip(&areas) {
            let Some(at) = &panel.menu else { continue };
            let visible = area.inset(popover::SHADOW);
            let anchor = popover::member_row(visible, at.row);
            let size = Menu::popup_size(&mut text, scale, RENAME.len(), item(at.reset));
            let place = Rect::new(anchor.x + 150, anchor.y + 22, size.0, size.1);
            frost::blur(
                &mut pixels,
                physical.0,
                place.scaled(scale),
                scale.physical(12) as usize,
            );
            let mut painter = Painter::new(&mut pixels, (width, height), scale, &mut shapes);
            let mut brush = painter.widgets(&mut text, &theme);
            let mut menu = Menu::popup();
            menu.popup_tint(at.hover, 1.);
            menu.paint_popup(&mut brush, place, None, RENAME.len(), item(at.reset));
        }
        let path = out.join(format!("{name}-{suffix}.png"));
        png::write(&path, physical, &pixels).expect("write png");
        println!("{}", path.display());
    }
}

fn label(brush: &mut Brush, caption: &str, area: Rect) {
    for (line, text) in caption.split('\n').enumerate() {
        let band = Rect::new(area.x, area.bottom() + 4 + 18 * line as i32, area.width, 18);
        brush.label_left(
            text,
            Style::new(12, 400),
            band,
            Rgba::opaque(0xa9, 0xae, 0xb8),
        );
    }
}

fn page<'a>(members: &'a [Member<'a>]) -> Page<'a> {
    Page {
        members,
        hover: None,
        focus: None,
        editing: None,
        footer: Footer::None,
    }
}

fn main() {
    scenes::all();
}
