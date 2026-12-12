//! Panel text styles; shaping and caching live in `stilra_ui::Text`.

/// Default weight for panel labels.
const WEIGHT: u16 = 600;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Style {
    Mode,
    Workspace,
    Time,
    CompactTime,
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

impl From<Style> for stilra_ui::text::Style {
    fn from(style: Style) -> Self {
        match style {
            Style::Mode => Self::new(10, WEIGHT),
            Style::Workspace => Self::mono(12).with_weight(WEIGHT),
            Style::Time => Self::new(20, WEIGHT),
            Style::CompactTime => Self::new(17, WEIGHT),
            Style::DrawerTime => Self::new(46, WEIGHT),
            Style::Date => Self::mono(10).with_weight(WEIGHT),
            Style::Title => stilra_ui::widgets::SettingsTile::TITLE,
            Style::Caption => stilra_ui::widgets::SettingsTile::DETAIL,
            Style::Heading => Self::new(15, 400),
            Style::Row => Self::new(13, 400),
        }
    }
}
