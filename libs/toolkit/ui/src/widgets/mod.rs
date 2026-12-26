//! Widget building blocks. Each is a small value built from a rectangle and
//! its data, then painted with a [`Brush`] and the interaction [`State`] it
//! is in. They hold no state of their own: hover, press and focus live in
//! [`Interact`](crate::interact::Interact) and [`Focus`](crate::interact::Focus).
//!
//! ```
//! use stilra_ui::{Theme, Painter, Rect, Shapes, Text, interact::State};
//! use stilra_ui::widgets::{Button, Toggle};
//!
//! let theme = Theme::default();
//! let mut text = Text::new("Inter", "Noto Sans Mono");
//! let mut shapes = Shapes::default();
//! let mut pixels = vec![0; 200 * 100];
//! let mut painter = Painter::new(&mut pixels, (200, 100), 1, &mut shapes);
//! let mut brush = painter.widgets(&mut text, &theme);
//!
//! let hovered = State { hover: true, ..State::default() };
//! Button::new(Rect::new(8, 8, 96, 32), "Share").primary().paint(&mut brush, hovered);
//! Toggle::new(Rect::new(8, 56, 36, 20), true).paint(&mut brush, State::default());
//! ```

pub use stilra_ui_controls::widgets::*;
pub use stilra_ui_dialogs::widgets::*;
pub use stilra_ui_lists::widgets::*;
pub use stilra_ui_previews::widgets::*;
mod drag_feedback;
mod film_preview;
mod menu;
/// Popup menus: pages, items, submenu stack and hover timing.
pub use menu::{
    HoverClock, Menu, MenuAction, MenuItem, MenuPage, MenuRows, MenuStack, OpenSubmenu, PopupIcon,
    PopupItem, SubmenuIntent,
};
mod sparkline;
mod views;
#[cfg(feature = "icons")]
/// Ghost of an item being inserted while dragging.
pub use drag_feedback::insert_ghost;
/// Drag icon, drop highlight and selection marquee.
pub use drag_feedback::{drag_icon, drop_highlight, selection_marquee};
/// Compact trend chart with gaps for missing samples.
pub use sparkline::{Sparkline, SparklineStrip, SparklineTrend};
/// Single-line text input with caret and selection.
pub use stilra_ui_core::widgets::TextField;
pub(crate) use stilra_ui_core::widgets::paint_pill;
pub use stilra_ui_core::widgets::{Banner, BannerColors, BannerLayout, BannerLine, Tone};
pub use stilra_ui_core::widgets::{Brush, Widgets, WorkspaceGrid};
pub use stilra_ui_core::widgets::{CAPTION_INSET, CAPTION_LINE, CAPTION_PAD, CAPTION_STYLE};
pub use stilra_ui_core::widgets::{COLLAPSED_LINES, caption_overhang, wrap_lines};
/// List columns: headings, layout, drag and dividers.
pub use views::{
    ColumnDrag, ColumnHeading, ColumnLayout, ListColumns, column_dividers, column_headers,
};
/// Grid and list views with item selection, click and preview types.
pub use views::{
    GridItem, GridView, ITEM_ICON_INSET, ItemClick, ItemPreview, ItemSelection, ListView,
};
