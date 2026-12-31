//! Painting uses exactly the layout and indices used by input dispatch.
#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

#[cfg(test)]
use stilra_ui::Text;
use stilra_ui::{
    Brush, IconKind, Rect, Rgba, Scale,
    interact::State,
    text::Style,
    widgets::{Badge, Button, IconDisc, Tab},
};

#[cfg(test)]
pub(crate) use stilra_app::Size;
pub(crate) use task_core::format;
pub(crate) use task_metrics as metrics;
pub(crate) use task_views::{App, Dialog, Hit, Item, LEVELS, Layout, Menu, Process, Scope, level};
#[cfg(test)]
pub(crate) use task_views::{DEFAULT_SIZE, motion};

mod cards;
mod chrome;
mod footer;
mod frame;
mod overlay;
mod performance;
mod readings;
mod table;
#[cfg(test)]
mod tests;
pub use chrome::search;
#[cfg(test)]
use chrome::{ActionContent, action_content};
#[cfg(test)]
use frame::draw;
pub use frame::frame;
pub use performance::graph_regions;
pub use readings::{memory, percent, rate, write_memory, write_percent, write_rate};

const BODY: Style = Style::new(13, 400);
const SMALL: Style = Style::new(12, 400);
pub const UNAVAILABLE: &str = "—";

fn alpha(color: Rgba, alpha: u8) -> Rgba {
    Rgba { alpha, ..color }
}

fn scroll_thumb(brush: &mut Brush, app: &App, track: Rect, offset: i32, max: i32) {
    brush.scroll_thumb_opacity(track, offset, max, 0.48, app.motion.scroll_alpha);
}

fn inset(rect: Rect, left: i32, right: i32) -> Rect {
    Rect::new(
        rect.x + left,
        rect.y,
        (rect.width - left - right).max(0),
        rect.height,
    )
}

fn state(app: &App, target: Hit) -> State {
    State {
        hover: app.hover == target,
        pressed: app.pressed == target && app.hover == target,
        focus: app.focus == target,
        disabled: !app.enabled(target),
        ..State::default()
    }
}

fn symbol(brush: &mut Brush, kind: IconKind, area: Rect, size: i32, color: Rgba) {
    IconDisc::new(area, kind, 0)
        .fill(Rgba::TRANSPARENT)
        .size(size)
        .ink(color)
        .paint(brush);
}

fn tint(app: &App, target: Hit) -> f32 {
    let hover = app.hover == target;
    app.motion
        .tint(target, hover, hover && app.pressed == target)
}

fn tile(brush: &mut Brush, app: &App, target: Hit, area: Rect, fill: Rgba) {
    Button::tile(area, fill)
        .radius(8)
        .focus_gap(0)
        .pointer_tint(tint(app, target))
        .paint(brush, state(app, target));
}

fn tab(brush: &mut Brush, app: &App, target: Hit, area: Rect, label: &str, style: Style) {
    let selected = match target {
        Hit::Filter(i) => app.filter == i,
        Hit::TimeRange(i) => app.performance.range == i,
        _ => false,
    };
    Tab::new(area, label)
        .style(style)
        .selection_amount(app.motion.selection(target, selected))
        .pointer_tint(tint(app, target))
        .paint(
            brush,
            State {
                selected,
                ..state(app, target)
            },
        );
}

fn contents(brush: &mut Brush, app: &mut App, layout: &Layout) -> Rect {
    let clip = brush.painter.clip();
    if clip.y < layout.cards[0].y {
        chrome::titlebar(brush, app, layout);
    }
    cards::paint(brush, app, layout.cards);
    if clip.bottom() <= layout.cards[0].bottom() {
        overlay::paint(brush, app, layout);
        return Rect::default();
    }
    let mut tooltip = Rect::default();
    if app.performance.active {
        performance::paint(brush, app);
    } else {
        if clip.y < layout.header.y {
            chrome::toolbar(brush, app, layout);
        }
        tooltip = table::paint(brush, app, layout);
        if clip.bottom() > layout.footer.y {
            footer::footer(brush, app, layout);
        }
    }
    let page = if app.performance.active {
        Hit::Performance
    } else {
        Hit::Processes
    };
    let arrival = app.motion.selection(page, true);
    let top = layout.cards[0].bottom() + 6;
    let bounds = layout.bounds;
    brush.tint(
        Rect::new(0, top, bounds.width, bounds.height - top),
        0,
        alpha(brush.theme.popover, 68),
        1. - arrival,
    );
    overlay::paint(brush, app, layout);
    tooltip
}
