use files_core::Kind;
use stilra_app::ui::{Text, text::Style, widgets::ColumnHeading};
use stilra_time::{Date, LocalTime, TimeZone};

use super::COLUMNS;

pub const DETAILS_TEXT: Style = Style::new(12, 450);
/// Every label the Type column can show; the column is sized to the widest.
pub const KIND_NAMES: [&str; 7] = [
    "Folder",
    "File",
    "Link",
    "Other",
    "AppImage",
    "Desktop app",
    "Executable",
];

/// The Type column text. Applications say what they are instead of "File": an `.AppImage`
/// by name or content, a `.desktop` launcher, or a program identified by its content.
pub fn kind_label(kind: Kind, name: &str, program: bool, app_image: bool) -> &'static str {
    match kind {
        Kind::Directory => KIND_NAMES[0],
        Kind::Link => KIND_NAMES[2],
        Kind::Other => KIND_NAMES[3],
        Kind::File
            if app_image || stilra_desktop_entries::is_app_image(std::path::Path::new(name)) =>
        {
            KIND_NAMES[4]
        }
        Kind::File if name.len() > 8 && name.ends_with(".desktop") => KIND_NAMES[5],
        Kind::File if program => KIND_NAMES[6],
        Kind::File => KIND_NAMES[1],
    }
}
pub use files_dialogs::layout::{DEFAULT_DETAILS_WIDTHS, MIN_DETAILS_WIDTHS};

pub fn parse_widths(value: &str) -> Option<[i32; 4]> {
    let mut values = value.split_whitespace();
    let mut widths = MIN_DETAILS_WIDTHS;

    for (width, minimum) in widths.iter_mut().zip(MIN_DETAILS_WIDTHS) {
        *width = values.next()?.parse().ok()?;

        if !(minimum..=i32::from(u16::MAX)).contains(width) {
            return None;
        }
    }

    values.next().is_none().then_some(widths)
}

pub struct DetailsState {
    pub widths: [i32; 3],
    day: Option<Date>,
}

impl Default for DetailsState {
    fn default() -> Self {
        Self {
            widths: DEFAULT_DETAILS_WIDTHS,
            day: None,
        }
    }
}

impl DetailsState {
    /// Returns the active date for the Modified column and whether the day changed while in list mode.
    pub fn update_date(&mut self, grid_active: bool, zone: &TimeZone) -> (Date, bool) {
        let today = if grid_active {
            self.day.unwrap_or_else(|| zone.local_time(0).date)
        } else {
            LocalTime::now_in(zone).date
        };

        let changed = !grid_active && self.day.replace(today) != Some(today);
        (today, changed)
    }
}

#[derive(Clone, Copy)]
pub struct Dates<'a> {
    pub zone: &'a TimeZone,
    pub today: Date,
}

impl<'a> Dates<'a> {
    #[inline]
    pub fn new(today: Date, zone: &'a TimeZone) -> Self {
        Self { zone, today }
    }
}

pub fn details_widths(text: &mut Text) -> [i32; 3] {
    let [_, size_heading, modified_heading, kind_heading] = COLUMNS;
    let headings = [size_heading, modified_heading, kind_heading].map(|(_, title)| {
        ColumnHeading::new(title).min_width(text.measure(title, ColumnHeading::STYLE))
    });
    let size = [
        "1000.0 KB",
        "1000.0 MB",
        "1000.0 GB",
        "1000.0 TB",
        "1000.0 PB",
        "1000.0 EB",
    ]
    .map(|sample| text.measure(sample, DETAILS_TEXT))
    .into_iter()
    .max()
    .unwrap_or_default();
    let mut modified = text.measure("Today 23:59", DETAILS_TEXT);

    for month in 1..=12 {
        let sample = Date {
            year: 8888,
            month,
            day: 28,
        }
        .day_month_year();
        modified = modified.max(text.measure(&sample, DETAILS_TEXT));
    }

    let kind = KIND_NAMES
        .map(|sample| text.measure(sample, DETAILS_TEXT))
        .into_iter()
        .max()
        .unwrap_or_default();
    let values = [size, modified, kind];

    std::array::from_fn(|index| values[index].max(headings[index]) + 4)
}
