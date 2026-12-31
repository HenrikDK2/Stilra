//! Shared value types and read-only service views used across panel crates.
use stilra_raster::IconKind;

/// Logical width of the vertical panel rail.
pub const RAIL_WIDTH: i32 = 72;

/// Default weight for panel labels.
const WEIGHT: u16 = 600;

/// Panel text styles; shaping and caching live in `stilra_ui::Text`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum TextStyle {
    Mode,
    Workspace,
    DrawerTime,
    Date,
    /// Dashboard tile title.
    Title,
    /// Dashboard tile state line.
    Caption,
    /// Detail card title.
    Heading,
    /// Detail card list row.
    Row,
}

impl From<TextStyle> for stilra_ui::text::Style {
    #[inline]
    fn from(style: TextStyle) -> Self {
        match style {
            TextStyle::Mode => Self::new(10, WEIGHT),
            TextStyle::Workspace => Self::mono(12).with_weight(WEIGHT),
            TextStyle::DrawerTime => Self::new(46, WEIGHT),
            TextStyle::Date => Self::mono(10).with_weight(WEIGHT),
            TextStyle::Title => stilra_ui::widgets::SettingsTile::TITLE,
            TextStyle::Caption => stilra_ui::widgets::SettingsTile::DETAIL,
            TextStyle::Heading => Self::new(15, 400),
            TextStyle::Row => Self::new(13, 400),
        }
    }
}

/// Color settings last reported by wm. Absent values mean the protocol lacks the control.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Color {
    pub brightness: Option<u8>,
    pub night_light: Option<bool>,
    pub scheduled: bool,
}

/// Whether panel transitions animate or jump immediately.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DockMotion {
    Animate,
    Immediate,
}

impl DockMotion {
    /// Applies the panel's configured motion preference to its frame clock.
    #[inline]
    pub fn pointer_sample(self, motion: &stilra_app::pointer::Motion, now: u64) -> u64 {
        match self {
            Self::Animate => motion.sample(now),
            Self::Immediate => u64::MAX,
        }
    }
}

/// One rail/dashboard status indicator reading.
#[derive(Clone, Copy, PartialEq)]
pub struct Indicator {
    pub icon: IconKind,
    pub available: bool,
    pub badge: Option<u16>,
    pub percent: Option<u16>,
}

/// CPU and memory percentage readings shown in the dashboard header.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct ResourceUsage {
    pub cpu: Option<u8>,
    pub ram: Option<u8>,
}

/// Zero-cost borrowed view of panel services for dashboard model/layout/paint crates.
#[derive(Clone, Copy)]
pub struct ServiceView<'a> {
    pub system: &'a panel_system::System,
    pub media: &'a panel_media::Media,
    pub color: Color,
    pub output_brightness: Option<u8>,
    pub vpn_glyph: IconKind,
}

impl ServiceView<'_> {
    #[inline]
    pub fn output_brightness(&self) -> Option<u8> {
        self.output_brightness
    }

    #[inline]
    pub fn vpn_glyph(&self) -> IconKind {
        self.vpn_glyph
    }
}
