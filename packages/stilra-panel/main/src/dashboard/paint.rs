//! Painting of the dashboard, its cards and the calendar.

mod calendar;
mod card;
mod detail;
mod drawer;
mod live;

pub(crate) use calendar::calendar_popup;
pub(crate) use card::{CardView, card};
pub(crate) use detail::{app_tip, detail};
pub(crate) use drawer::{Marks, drawer};
pub(crate) use live::{live_chip, live_popover};
