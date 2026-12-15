/// Direction along the text, from its start toward its end or vice versa.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EditDirection {
    Backward,
    Forward,
}

/// Distance of a single caret move or deletion.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EditUnit {
    Character,
    Word,
}

/// What a caret move does to the selection anchor.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EditSelection {
    Collapse,
    Extend,
}
