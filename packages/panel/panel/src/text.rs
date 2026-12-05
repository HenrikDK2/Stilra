//! Panel text styles; shaping and caching live in `stilra_ui::Text`.

/// Every panel label is semi-bold; only mode names use the body family.
const WEIGHT: u16 = 600;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Style {
    Mode,
    Workspace,
    Time,
    DrawerTime,
    Date,
    /// Dashboard tile title.
    Title,
    /// Dashboard tile state line.
    Caption,
}

impl From<Style> for stilra_ui::text::Style {
    fn from(style: Style) -> Self {
        match style {
            Style::Mode => Self::new(10, WEIGHT),
            Style::Workspace => Self::mono(12).with_weight(WEIGHT),
            Style::Time => Self::mono(20).with_weight(WEIGHT),
            Style::DrawerTime => Self::mono(46).with_weight(WEIGHT),
            Style::Date => Self::mono(10).with_weight(WEIGHT),
            Style::Title => Self::new(13, WEIGHT),
            Style::Caption => Self::new(11, 500),
        }
    }
}
