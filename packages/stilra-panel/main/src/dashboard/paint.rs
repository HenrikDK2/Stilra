//! Dashboard paint wrappers delegating to `panel-dashboard-ui` with `&mut Content::paint_context()`.
mod detail;

use crate::{
    Content,
    dashboard::{
        calendar::Calendar,
        details::Options,
        drawer::{self, Layout},
        live::Capture,
    },
    rail::widgets::{Kind, Widget},
};
use stilra_ui::{Painter, Rect, Text, Theme};

pub(crate) use detail::{app_tip, detail};
pub use panel_dashboard_ui::paint::{CardView, Marks};

#[inline]
pub fn drawer(
    painter: &mut Painter,
    content: &mut Content,
    layout: Layout,
    marks: Marks,
    view: (drawer::View, Rect),
) {
    let mut ctx = content.paint_context();
    panel_dashboard_ui::paint::drawer(painter, &mut ctx, layout, marks, view);
}

#[inline]
pub fn card(
    painter: &mut Painter,
    content: &mut Content,
    view: CardView,
    options: &Options,
    drawer: drawer::View,
) {
    let mut ctx = content.paint_context();
    panel_dashboard_ui::paint::card(painter, &mut ctx, view, options, drawer);
}

#[inline]
pub fn calendar_popup(
    painter: &mut Painter,
    content: &mut Content,
    calendar: &Calendar,
    rects: (Rect, Rect),
    sample: u64,
) {
    let mut ctx = content.paint_context();
    panel_dashboard_ui::paint::calendar_popup(painter, &mut ctx, calendar, rects, sample);
}

#[inline]
pub fn live_popover(
    painter: &mut Painter,
    content: &mut Content,
    rects: (Rect, Rect),
    capture: &mut Capture,
    sample: u64,
) {
    let mut ctx = content.paint_context();
    panel_dashboard_ui::paint::live_popover(painter, &mut ctx, rects, capture, sample);
}

#[inline]
pub(crate) fn live_chip(
    painter: &mut Painter,
    text: &mut Text,
    theme: &Theme,
    widget: &Widget,
    open: bool,
) {
    let Kind::Live(count) = widget.kind else {
        return;
    };
    panel_dashboard_ui::paint::live_chip(painter, text, theme, widget.rect, count, open);
}
