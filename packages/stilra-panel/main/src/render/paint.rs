#[path = "../rail/paint/app_menu.rs"]
mod app_menu;
#[path = "../dashboard/paint/calendar.rs"]
mod calendar;
#[path = "../dashboard/paint/card.rs"]
mod card;
#[path = "../dashboard/paint/detail.rs"]
mod detail;
#[path = "../dashboard/paint/drawer.rs"]
mod drawer;
#[path = "../dashboard/paint/live.rs"]
mod live;
#[path = "../rail/paint/tray.rs"]
mod tray;

use crate::{
    Content,
    providers::Workspace,
    text::Style,
    widgets::{Colors, Kind, Rail, Widget},
};
pub use app_menu::app_menu;
pub use calendar::calendar_popup;
pub use card::{CardView, card};
pub use detail::{app_tip, detail};
pub use drawer::{Marks, drawer};
pub use live::live_popover;

use stilra_color::Rgba;
use stilra_raster::IconKind;
use stilra_ui::{
    Brush, Painter, Rect,
    interact::State,
    widgets::{Badge, Button, Clock, DockMark, Reading},
};

/// Rail width in logical pixels; also its exclusive zone.
pub const RAIL_WIDTH: i32 = 72;

pub use stilra_ui::Shapes;

fn rail_tile(
    rect: Rect,
    fill: Rgba,
    (radius, flat): (i32, bool),
    scale: stilra_ui::Scale,
) -> Button<'static> {
    let tile = Button::tile(symmetric_tile(rect, scale), fill);

    if flat {
        tile.radius(8).focus_gap(0)
    } else {
        tile.radius(radius)
    }
}

/// Nudges a tile centred in the rail by at most one logical pixel so its physical side
/// gaps match between the screen edge and the inner border line.
///
/// The rail is [`RAIL_WIDTH`] wide but its last column is the border line, so an item
/// centred in 72 sits one pixel off-centre in the visible 71; at 1.15 rounding adds
/// more. Items that are not centred are returned unchanged.
pub(crate) fn symmetric_tile(rect: Rect, scale: stilra_ui::Scale) -> Rect {
    if (rect.x - (RAIL_WIDTH - rect.right())).abs() > 1 {
        return rect;
    }

    let line = scale.physical_span(RAIL_WIDTH - 1, 1).0;
    let mut best = (i32::MAX, i32::MAX, rect);

    for dx in -1..=1 {
        for dw in -1..=1 {
            let candidate = Rect::new(rect.x + dx, rect.y, rect.width + dw, rect.height);
            let (x, width) = scale.physical_span(candidate.x, candidate.width);
            let key = ((x - (line - (x + width))).abs(), dx.abs() + dw.abs());

            if key < (best.0, best.1) {
                best = (key.0, key.1, candidate);
            }
        }
    }

    best.2
}

pub(crate) fn dock_tile_rect(
    preview: &crate::dock_drop::Preview,
    index: usize,
    rect: Rect,
) -> Option<Rect> {
    (preview.gap.source() != Some(index)).then(|| rect.offset(0, preview.gap.offset(index)))
}

fn decoration(
    painter: &mut Painter,
    index: usize,
    widget: &Widget,
    colors: &Colors,
    drawer_open: bool,
) {
    let rect = widget.rect;

    match widget.kind {
        Kind::Cell(Workspace::Occupied | Workspace::Urgent) => Badge::dot(
            painter,
            Rect::new(rect.x + rect.width - 10, rect.y + 6, 4, 4),
            colors.detail,
        ),
        Kind::Dock(windows) => DockMark::new(rect, windows.count)
            .minimized(windows.minimized)
            .focused(windows.focused)
            .paint(painter, colors.icon, colors.detail),
        Kind::ZeroTier { .. } => Reading::new(IconKind::ZeroTier, index, None).paint_icon(
            painter,
            rect,
            crate::widgets::status::GLYPH,
            [colors.icon, colors.detail],
        ),
        Kind::Status(indicator) => {
            let glyph = match indicator.icon {
                IconKind::ChevronRight if drawer_open => IconKind::ChevronLeft,
                other => other,
            };
            let size = if matches!(glyph, IconKind::BatteryExternal { .. }) {
                21
            } else {
                crate::widgets::status::GLYPH
            };
            let percent = indicator.percent.map(|v| v.min(100) as u8);
            Reading::new(glyph, index, percent).paint_icon(
                painter,
                rect,
                size,
                [colors.icon, colors.detail],
            );
            if indicator.badge.is_some() {
                Badge::attention(painter, rect, colors.detail);
            }
        }
        _ => {}
    }
}

fn rail_colors(
    widget: &Widget,
    theme: &stilra_ui::Theme,
    drawer: Option<crate::drawer::View>,
    calendar_open: bool,
) -> Colors {
    let drawer_open = drawer == Some(crate::drawer::View::Dashboard);
    let mut colors = widget.colors(theme);

    let chevron = matches!(
        widget.kind,
        Kind::Status(indicator) if indicator.icon == IconKind::ChevronRight
    );

    if (matches!(widget.kind, Kind::Clock) && calendar_open) || (chevron && drawer_open) {
        colors.fill = theme.soft;
    }

    if let (Kind::Status(indicator), Some(crate::drawer::View::Section(control))) =
        (widget.kind, drawer)
        && crate::popup::Control::from_icon(indicator.icon) == Some(control)
    {
        colors.fill = theme.occupied;
    }

    colors
}

pub fn rail(
    painter: &mut Painter,
    (rail, height): (&Rail, i32),
    content: &mut Content,
    drawer: Option<crate::drawer::View>,
    calendar_open: bool,
    (launching, preview): (
        Option<(&crate::desktop::Launches, std::time::Instant)>,
        &crate::dock_drop::Preview,
    ),
) {
    let drawer_open = drawer == Some(crate::drawer::View::Dashboard);
    let theme = &content.config.theme;
    // Flush with the screen edge: square glass, one border line on the inner edge.
    let glass = Rect::new(0, 0, RAIL_WIDTH, height);
    let mut brush = painter.widgets(&mut content.text, theme);
    brush.rail_glass(glass);

    if rail.separator.width > 0 {
        brush.separator(rail.separator);
    }

    brush.separator(rail.indicator_line);

    for (i, widget) in rail.widgets.iter().enumerate() {
        let mut widget = *widget;

        if matches!(widget.kind, Kind::Dock(_)) {
            let Some(rect) = dock_tile_rect(preview, i - rail.dock_start(), widget.rect) else {
                continue;
            };

            widget.rect = rect;
        }

        if widget.invisible() || !painter.clip().intersects(widget.paint_bounds()) {
            continue;
        }

        let mut colors = rail_colors(&widget, theme, drawer, calendar_open);
        let rect = widget.rect;
        let glow = launching.and_then(|(launches, now)| launches.glow(&rail.app_at(i)?.key, now));

        if let Some(glow) = &glow {
            colors.fill = glow.fill(colors.fill, theme);
        }

        let radius = match widget.kind {
            Kind::Dock(_) | Kind::Clock => 14,
            Kind::Live(_) => 16,
            Kind::Cell(_) => widget.rect.height / 2,
            _ => 8,
        };

        let indicator = matches!(
            widget.kind,
            Kind::Status(_) | Kind::Layout(_) | Kind::Tray(_) | Kind::Clock | Kind::ZeroTier { .. }
        );

        let tile = rail_tile(rect, colors.fill, (radius, indicator), painter.scale());
        let tile = tile.pointer_tint(rail.pointer.amount(i, rail.pointer_sample));
        let state = State {
            focus: rail.focus.current() == Some(i),
            ..State::default()
        };

        let mut brush = painter.widgets(&mut content.text, theme);
        tile.backdrop(&mut brush, state);

        if indicator {
            tile.hover(&mut brush, state);
        }

        if let Some(app) = rail.app_at(i) {
            let image = launching.and_then(|(launches, _)| launches.app_image(&app.key));
            let tile = rect.offset(0, glow.as_ref().map_or(0, |glow| glow.icon_y()));
            Badge::application(
                &mut brush,
                tile,
                &mut content.icons,
                (&app.key, image),
                i,
                colors.icon,
            );
        }

        if let Kind::Tray(id) = widget.kind {
            tray::tray_icon(
                painter,
                content.services.tray.as_ref(),
                (&mut content.icons, &mut content.text),
                id,
                rect,
                &colors,
            );
        }

        decoration(painter, i, &widget, &colors, drawer_open);

        live::live_chip(painter, &mut content.text, theme, &widget, rail.live_open);

        let mut brush = painter.widgets(&mut content.text, theme);

        rail_label(
            &mut brush,
            rail,
            i,
            &widget,
            &colors,
            (&content.clock, content.config.clock12),
        );

        if !indicator {
            tile.hover(&mut brush, state);
        }

        tile.focus(&mut brush, state);
    }

    dock_insert(painter, content, preview);
}

fn dock_insert(painter: &mut Painter, content: &mut Content, preview: &crate::dock_drop::Preview) {
    if let Some(bounds) = preview
        .ghost
        .filter(|bounds| painter.clip().intersects(*bounds))
        && let Some(art) = &preview.art
    {
        stilra_ui::widgets::insert_ghost(
            &mut painter.widgets(&mut content.text, &content.config.theme),
            bounds,
            &mut content.icons,
            &art.icon,
            art.pixels.as_ref(),
            art.show_add_badge,
        );
    }
}

fn rail_label(
    brush: &mut Brush,
    rail: &Rail,
    index: usize,
    widget: &Widget,
    colors: &Colors,
    (clock, clock12): (&stilra_app::ClockReading, bool),
) {
    let rect = widget.rect;

    match widget.kind {
        Kind::Cell(_) => {
            let numbers = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "0"];
            let number = rail.workspace_at(index).unwrap_or(1);
            if matches!(widget.kind, Kind::Cell(Workspace::Empty)) {
                Badge::new(rect, numbers[number - 1])
                    .style(Style::Workspace)
                    .outline(colors.outline)
                    .ink(colors.text)
                    .paint(brush);
            } else {
                brush.label(numbers[number - 1], Style::Workspace, rect, colors.text);
            }
        }
        Kind::Clock => {
            let hour = if clock12 {
                &clock.hour12
            } else {
                &clock.hour24
            };
            Clock::paint_tile(
                brush,
                rect,
                rail.compact,
                [hour, &clock.minute],
                [colors.text, colors.detail],
            );
        }
        Kind::Layout(layout) => brush.label(layout.as_str(), Style::Caption, rect, colors.text),
        _ => {}
    }
}
