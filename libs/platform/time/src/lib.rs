//! Local time without a C library: TZif zone files, POSIX TZ rules, the
//! Gregorian calendar and the text formats desktop apps show. Standard
//! library only.
//!
//! ```text
//! use stilra_time::{LocalTime, TimeZone};
//!
//! // Now, in the system zone.
//! let now = LocalTime::now();
//! let _stamp = now.file_stamp(); // "2026-12-05 14-03-09"
//!
//! // Any Unix time, in a zone of your choice.
//! let time = TimeZone::utc().local_time(1_609_459_200);
//! assert_eq!(time.date.long_date(), "Friday, 1 January");
//! ```

mod calendar;
mod local;
mod month_selection;
mod tz_rule;
mod zone;

pub use calendar::Date;
pub use local::LocalTime;
pub use month_selection::MonthSelection;
pub use zone::TimeZone;
