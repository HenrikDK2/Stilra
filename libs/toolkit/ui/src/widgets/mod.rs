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

mod avatar;
mod badge;
mod banner;
mod breadcrumb;
mod brush;
mod button;
mod calendar_day;
mod capacity;
mod checkbox;
mod choice;
mod clock;
mod confirm;
mod credential;
mod crop_frame;
mod destination_dialog;
mod dialog;
mod dialog_controls;
mod dialog_form;
mod disclosure;
mod dock_mark;
mod drag_feedback;
mod dropdown;
mod feedback;
mod film_preview;
mod form;
mod icon_disc;
mod image_view;
mod indicator;
mod insert_gap;
mod key_hint;
mod level_row;
mod loupe;
mod menu;
mod modal;
mod notification;
pub use menu::{
    HoverClock, Menu, MenuAction, MenuItem, MenuPage, MenuRows, MenuStack, OpenSubmenu, PopupIcon,
    PopupItem, SubmenuIntent,
};

mod picker;
mod scroll_window;
pub use scroll_window::ScrollWindow;
mod preview_tile;
mod pulse_glow;
mod readings;
mod row;
mod section_list;
mod settings_group;
mod settings_popover;
mod settings_tile;
pub mod sign_in;
mod slider;
mod status_chip;
mod text_field;
mod toggle;
mod toolbar;
mod tooltip;
mod views;
#[cfg(feature = "icons")]
mod window_previews;
mod workspace_overview;
mod workspace_preview;

pub use avatar::Avatar;
pub use badge::Badge;
pub use banner::{Banner, BannerColors, BannerLayout, BannerLine, Tone};
pub use breadcrumb::{Breadcrumb, Crumb};
pub use brush::{Brush, Widgets};
pub use button::{BUTTON, Button, Kind};
pub use calendar_day::CalendarDay;
pub use capacity::{capacity_bar, capacity_outline};
pub use checkbox::Checkbox;
pub use choice::{Segmented, Tab, Tabs, segments};
pub use clock::Clock;
pub use confirm::{ConfirmDialog, Decision};
pub use credential::CredentialDialog;
pub use crop_frame::CropFrame;
pub use destination_dialog::DestinationDialog;
pub use dialog::{DialogFrame, progress_bar};
pub use dialog_controls::{DialogActions, DialogHeading};
pub use dialog_form::FormRow;
pub use disclosure::Disclosure;
pub use dock_mark::DockMark;
#[cfg(feature = "icons")]
pub use drag_feedback::insert_ghost;
pub use drag_feedback::{drag_icon, drop_highlight, selection_marquee};
pub use dropdown::{Dropdown, DropdownSearch};
pub use form::{FormNotice, LabeledInput, OperationProgress};
pub use loupe::{CELLS, Loupe};

pub use modal::Modal;

pub use feedback::FeedbackCard;
pub use icon_disc::IconDisc;
pub use indicator::Indicator;
pub use insert_gap::InsertGap;
pub use key_hint::KeyHint;
pub use level_row::LevelRow;
pub use notification::{APP as NOTICE_APP, BODY as NOTICE_BODY, TITLE as NOTICE_TITLE};
pub use notification::{Action as NoticeAction, Art as NoticeArt, Body as NoticeBody};
pub use notification::{
    NotificationCard, more_card, paint_action, paint_body_line, timer_fill, wrap_body,
};

pub use image_view::{
    Control as ImageControl, ImageInput, ImageMotion, ImageSource, ImageView,
    Layout as ImageLayout, Picture, TransitionStyle,
};

pub use picker::PickerList;
pub use preview_tile::PreviewTile;
pub use pulse_glow::PulseGlow;
pub use readings::{Reading, paint_readings};
pub use row::{Leading, Row};
pub use section_list::SectionList;
pub use settings_group::SettingsGroup;
pub use settings_popover::SettingsPopover;
pub use settings_tile::SettingsTile;
pub use slider::Slider;
pub use status_chip::StatusChip;
pub use text_field::TextField;
pub use toggle::Toggle;
pub use toolbar::Toolbar;
pub use tooltip::Tooltip;
pub use views::{
    ColumnDrag, ColumnHeading, ColumnLayout, ListColumns, column_dividers, column_headers,
};

pub use views::{CAPTION_INSET, CAPTION_LINE, CAPTION_PAD, CAPTION_STYLE, COLLAPSED_LINES};
pub use views::{GridItem, GridView, ItemClick, ItemPreview, ItemSelection, ListView};
pub use views::{caption_overhang, wrap_lines};
pub(crate) use views::{paint_caption_line, paint_pill};
#[cfg(feature = "icons")]
pub use window_previews::{PreviewAction, WindowPreviews};
pub use workspace_overview::WorkspaceGrid;
pub use workspace_preview::WorkspacePreview;
