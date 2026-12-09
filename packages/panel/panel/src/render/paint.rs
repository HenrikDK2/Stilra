#[path = "../rail/paint/app_menu.rs"]
mod app_menu;
#[path = "../dashboard/paint/calendar.rs"]
mod calendar;
#[path = "../dashboard/paint/card.rs"]
mod card;
#[path = "../rail/paint/clock.rs"]
mod clock;
#[path = "../dashboard/paint/detail.rs"]
mod detail;
#[path = "../rail/paint/dock_icon.rs"]
mod dock_icon;
#[path = "../dashboard/paint/drawer.rs"]
mod drawer;
#[path = "../rail/paint/tray.rs"]
mod tray;

pub use card::CardView;
pub use clock::paint_clock;
pub use drawer::Marks;
#[path = "../dashboard/paint/live.rs"]
mod live;
#[path = "../status/paint/status.rs"]
mod status;
use crate::{
    Content,
    providers::Workspace,
    text::Style,
    widgets::{Colors, Kind, Rail, Widget},
};

use stilra_color::Rgba;
use stilra_raster::IconKind;
use stilra_ui::{
    Brush, Rect, Text, Theme,
    interact::State,
    widgets::{Button, DockMark},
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

pub struct Painter<'a> {
    ui: stilra_ui::Painter<'a>,
    clip: Rect,
    scale: stilra_ui::Scale,
    height: i32,
}

impl<'a> Painter<'a> {
    pub fn clip_to(&mut self, bounds: Rect) {
        self.ui.set_clip(self.clip.intersection(bounds));
    }

    pub fn new(
        pixels: &'a mut [u32],
        width: i32,
        height: i32,
        scale: stilra_ui::Scale,
        clip: Rect,
        shapes: &'a mut Shapes,
    ) -> Self {
        Self {
            ui: stilra_ui::Painter::new(pixels, (width, height), scale, shapes).with_clip(clip),
            clip,
            scale,
            height,
        }
    }

    /// Paint bundle for toolkit widgets over this surface.
    pub(crate) fn brush<'b>(&'b mut self, text: &'b mut Text, theme: &'b Theme) -> Brush<'b, 'a> {
        self.ui.widgets(text, theme)
    }

    /// Filled rounded rectangle, or a ring `stroke` pixels wide when positive.
    fn round(&mut self, rect: Rect, radius: i32, rgba: Rgba, stroke: i32) {
        if stroke > 0 {
            self.ui.ring(rect, radius, stroke, rgba);
        } else {
            self.ui.fill(rect, radius, rgba);
        }
    }

    /// Glyph for widget `index`; each widget keeps its rasters across frames.
    fn icon(&mut self, index: usize, kind: IconKind, rect: Rect, size: i32, color: Rgba) {
        self.ui.glyph(index, kind, rect, size, color);
    }

    fn decoration(
        &mut self,
        index: usize,
        widget: &Widget,
        colors: &Colors,
        radius: i32,
        drawer_open: bool,
    ) {
        let rect = widget.rect;

        match widget.kind {
            Kind::Cell(Workspace::Occupied | Workspace::Urgent) => self.round(
                Rect::new(rect.x + rect.width - 10, rect.y + 6, 4, 4),
                2,
                colors.detail,
                0,
            ),
            Kind::Cell(Workspace::Empty) => self.round(rect, radius, colors.outline, 1),
            Kind::Dock(windows) => DockMark::new(rect, windows.count)
                .minimized(windows.minimized)
                .focused(windows.focused)
                .paint(&mut self.ui, colors.icon, colors.detail),
            Kind::Status(indicator) => {
                self.status_cell(index, rect, indicator, colors, drawer_open);
            }
            _ => {}
        }
    }

    pub fn rail(
        &mut self,
        rail: &Rail,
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
        let glass = Rect::new(0, 0, RAIL_WIDTH, self.height);
        self.brush(&mut content.text, theme).rail_glass(glass);

        if rail.separator.width > 0 {
            self.round(rail.separator, 0, theme.separator, 0);
        }

        self.round(rail.indicator_line, 0, theme.separator, 0);

        for (i, widget) in rail.widgets.iter().enumerate() {
            let mut widget = *widget;

            if matches!(widget.kind, Kind::Dock(_)) {
                let Some(rect) = dock_tile_rect(preview, i - rail.dock_start(), widget.rect) else {
                    continue;
                };

                widget.rect = rect;
            }

            if widget.invisible() || !self.clip.intersects(widget.paint_bounds()) {
                continue;
            }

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

            let rect = widget.rect;
            let glow =
                launching.and_then(|(launches, now)| launches.glow(&rail.app_at(i)?.key, now));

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
                Kind::Status(_) | Kind::Layout(_) | Kind::Tray(_) | Kind::Clock
            );

            let tile = rail_tile(rect, colors.fill, (radius, indicator), self.scale);
            let tile = tile.pointer_tint(rail.pointer.amount(i, rail.pointer_sample));
            let state = State {
                focus: rail.focus.current() == Some(i),
                ..State::default()
            };

            let mut brush = self.brush(&mut content.text, theme);
            tile.backdrop(&mut brush, state);

            if indicator {
                tile.hover(&mut brush, state);
            }

            self.app_icon(
                rail,
                (
                    i,
                    rect.offset(0, glow.as_ref().map_or(0, |glow| glow.icon_y())),
                ),
                (&mut content.icons, &mut content.text),
                (theme, colors.icon),
                launching.map(|(launches, _)| launches),
            );

            if let Kind::Tray(id) = widget.kind {
                self.tray_icon(
                    content.services.tray.as_ref(),
                    (&mut content.icons, &mut content.text),
                    id,
                    rect,
                    &colors,
                );
            }

            self.decoration(i, &widget, &colors, radius, drawer_open);

            self.live_chip(&mut content.text, theme, &widget, rail.live_open);

            let mut brush = self.brush(&mut content.text, theme);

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

        self.dock_insert(content, preview);
    }

    fn dock_insert(&mut self, content: &mut Content, preview: &crate::dock_drop::Preview) {
        if let Some(bounds) = preview.ghost.filter(|bounds| self.clip.intersects(*bounds))
            && let Some(art) = &preview.art
        {
            stilra_ui::widgets::insert_ghost(
                &mut self.brush(&mut content.text, &content.config.theme),
                bounds,
                &mut content.icons,
                &art.icon,
                art.pixels.as_ref(),
                art.show_add_badge,
            );
        }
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
            brush.label(numbers[number - 1], Style::Workspace, rect, colors.text);
        }
        Kind::Clock => {
            let hour = if clock12 {
                &clock.hour12
            } else {
                &clock.hour24
            };
            paint_clock(brush, rail.compact, rect, hour, &clock.minute, colors);
        }
        Kind::Layout(layout) => brush.label(layout.as_str(), Style::Caption, rect, colors.text),
        _ => {}
    }
}
