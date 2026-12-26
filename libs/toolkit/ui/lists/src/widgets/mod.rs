use crate::Brush;
use stilra_ui_controls::widgets::{Button, DisclosureMotion, IconDisc, Kind, Toggle};
use stilra_ui_core::widgets::TextField;
use stilra_ui_dialogs::widgets::Modal;
mod breadcrumb;
mod device_row;
mod dropdown;
mod picker;
mod scroll_window;
/// Scroll offset window over a fixed-height row list.
pub use scroll_window::{DetailList, ScrollWindow};
mod property;
mod row;
mod section_list;
mod service_card;
mod settings_group;
mod settings_popover;
/// Path crumbs with truncation and hit areas.
pub use breadcrumb::{Breadcrumb, Crumb};
/// A device with its name source, presence dot, copyable address and chevron.
pub use device_row::{DeviceRow, Presence};
/// Dropdown selector with optional search.
pub use dropdown::{Dropdown, DropdownSearch};
/// Searchable result list for pickers.
pub use picker::PickerList;
/// Read-only property and feedback for copying its value.
pub use property::{CopyFeedback, PropertyRow};
/// Standard list row with leading art, title, note and trailing control.
pub use row::{Leading, Row};
/// Headed sections of rows with layout.
pub use section_list::SectionList;
/// Popover shell for quick settings.
pub use service_card::{ServiceCard, back_target, paint_back_heading, paint_group};
/// Rounded group of settings rows.
pub use settings_group::SettingsGroup;
pub use settings_popover::SettingsPopover;
