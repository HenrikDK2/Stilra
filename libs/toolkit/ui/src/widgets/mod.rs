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
mod device_row;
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
/// Popup menus: pages, items, submenu stack and hover timing.
pub use menu::{
    HoverClock, Menu, MenuAction, MenuItem, MenuPage, MenuRows, MenuStack, OpenSubmenu, PopupIcon,
    PopupItem, SubmenuIntent,
};

mod picker;
mod scroll_window;
/// Scroll offset window over a fixed-height row list.
pub use scroll_window::{DetailList, ScrollWindow};
mod preview_tile;
mod property;
mod pulse_glow;
mod readings;
mod row;
mod section_list;
mod service_card;
mod settings_group;
mod settings_popover;
mod settings_tile;
pub mod sign_in;
mod slider;
mod sparkline;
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

/// Round user picture with an initials fallback.
pub use avatar::Avatar;
/// Small count or text pill on an icon corner.
pub use badge::Badge;
/// Inline status banner with tone, icon and lines.
pub use banner::{Banner, BannerColors, BannerLayout, BannerLine, Tone};
/// Path crumbs with truncation and hit areas.
pub use breadcrumb::{Breadcrumb, Crumb};
/// Painter bundle (text, theme, shapes) every widget paints with.
pub use brush::{Brush, Widgets};
/// Push button in primary, secondary and plain kinds.
pub use button::{BUTTON, Button, Kind};
/// Calendar day cell with a today accent and selection outline.
pub use calendar_day::CalendarDay;
/// Disk capacity bar and its outline.
pub use capacity::{capacity_bar, capacity_outline};
/// Check box with a mixed state.
pub use checkbox::Checkbox;
/// Segmented control and tab strip.
pub use choice::{Segmented, Tab, Tabs, segments};
/// Time and date lines drawn with a stable digit layout.
pub use clock::Clock;
/// Confirmation dialog body and its decision.
pub use confirm::{ConfirmDialog, Decision};
/// Credential prompt dialog with secret field and actions.
pub use credential::CredentialDialog;
/// Selection outline with resize handles and a pixel readout.
pub use crop_frame::CropFrame;
/// Destination chooser dialog for save and move flows.
pub use destination_dialog::DestinationDialog;
/// Dialog frame (title, content, footer) and progress bar.
pub use dialog::{DialogFrame, progress_bar};
/// Dialog heading and action button row.
pub use dialog_controls::{DialogActions, DialogHeading};
/// Label plus control row inside a dialog form.
pub use dialog_form::FormRow;
/// Expand and collapse chevron header.
pub use disclosure::{Disclosure, DisclosureMotion, TreeRow};
/// Dock running mark with minimized and focused states.
pub use dock_mark::DockMark;
#[cfg(feature = "icons")]
/// Ghost of an item being inserted while dragging.
pub use drag_feedback::insert_ghost;
/// Drag icon, drop highlight and selection marquee.
pub use drag_feedback::{drag_icon, drop_highlight, selection_marquee};
/// Dropdown selector with optional search.
pub use dropdown::{Dropdown, DropdownSearch};
/// Labeled input, form notice and operation progress.
pub use form::{FormNotice, LabeledInput, OperationProgress};
/// Magnifier with pixel grid and color readout.
pub use loupe::{CELLS, Loupe};

/// Modal surface geometry and shared dialog text styles.
pub use modal::{Modal, ModalDrag};

/// Feedback card with icon, title and detail.
pub use feedback::FeedbackCard;
/// Icon on a filled disc.
pub use icon_disc::IconDisc;
/// Status indicator icon with optional badge.
pub use indicator::Indicator;
/// Animated gap that opens where a dragged item will land.
pub use insert_gap::InsertGap;
/// Key glyph with the action it triggers.
pub use key_hint::KeyHint;
/// Icon, level track and value row.
pub use level_row::LevelRow;
/// Notification text styles.
pub use notification::{APP as NOTICE_APP, BODY as NOTICE_BODY, TITLE as NOTICE_TITLE};
/// Notification action, artwork and body types.
pub use notification::{Action as NoticeAction, Art as NoticeArt, Body as NoticeBody};
/// Notification card, more-card, action and body line painting.
pub use notification::{
    NotificationCard, more_card, paint_action, paint_body_line, timer_fill, wrap_body,
};

/// Image sequence view with zoom, transition and controls.
pub use image_view::{
    Control as ImageControl, ImageInput, ImageMotion, ImageSource, ImageView,
    Layout as ImageLayout, Picture, TransitionStyle,
};

/// A device with its name source, presence dot, copyable address and chevron.
pub use device_row::{DeviceRow, Presence};
/// Searchable result list for pickers.
pub use picker::PickerList;
/// Selectable thumbnail tile with one caption.
pub use preview_tile::PreviewTile;
/// Read-only property and feedback for copying its value.
pub use property::{CopyFeedback, PropertyRow};
/// Pulsing glow behind an attention target.
pub use pulse_glow::PulseGlow;
/// Compact icon and percentage readings.
pub use readings::{Reading, paint_readings};
/// Standard list row with leading art, title, note and trailing control.
pub use row::{Leading, Row};
/// Headed sections of rows with layout.
pub use section_list::SectionList;
/// Popover shell for quick settings.
pub use service_card::{ServiceCard, back_target, paint_back_heading, paint_group};
/// Rounded group of settings rows.
pub use settings_group::SettingsGroup;
pub use settings_popover::SettingsPopover;
/// Dashboard setting tile with artwork, title and detail.
pub use settings_tile::{SettingsTile, TransportLayout};
/// Horizontal slider with filled track.
pub use slider::Slider;
/// Compact trend chart with gaps for missing samples.
pub use sparkline::{Sparkline, SparklineStrip, SparklineTrend};
/// Compact live-status chip with dot, caption and count.
pub use status_chip::StatusChip;
/// Single-line text input with caret and selection.
pub use text_field::TextField;
/// On/off switch.
pub use toggle::Toggle;
/// Icon toolbar row.
pub use toolbar::Toolbar;
/// Hover tooltip bubble.
pub use tooltip::Tooltip;
/// List columns: headings, layout, drag and dividers.
pub use views::{
    ColumnDrag, ColumnHeading, ColumnLayout, ListColumns, column_dividers, column_headers,
};

/// Caption metrics shared by grid and list views.
pub use views::{CAPTION_INSET, CAPTION_LINE, CAPTION_PAD, CAPTION_STYLE, COLLAPSED_LINES};
/// Grid and list views with item selection, click and preview types.
pub use views::{GridItem, GridView, ItemClick, ItemPreview, ItemSelection, ListView};
/// Caption wrapping helpers.
pub use views::{caption_overhang, wrap_lines};
pub(crate) use views::{paint_caption_line, paint_pill};
#[cfg(feature = "icons")]
/// Window preview strip with close and select actions.
pub use window_previews::{PreviewAction, WindowPreviews};
/// Workspace overview grid.
pub use workspace_overview::WorkspaceGrid;
/// Miniature workspace with window outlines.
pub use workspace_preview::WorkspacePreview;
