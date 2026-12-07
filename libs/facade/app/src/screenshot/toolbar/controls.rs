use crate::screenshot::annotations::HistoryAvailability;

use super::{Mode, Tool};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::screenshot) enum Action {
    Mode(Mode),
    Options,
    Tool(Tool),
    Crop,
    Color(usize),
    Width(i32),
    Undo,
    Redo,
    Copy,
    Save,
    SaveAs,
    Delay,
    ChooseDelay(usize),
    Pointer,
    Destination,
}

impl Action {
    pub fn enabled(self, controls: Controls, history: HistoryAvailability) -> bool {
        match self {
            Self::Undo => history.undo,
            Self::Redo => history.redo,
            Self::Tool(_) | Self::Crop | Self::Copy | Self::Save => controls.editing(),
            Self::SaveAs => controls.editing() && controls.browse_destination,
            Self::Destination => controls.browse_destination,
            _ => true,
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(in crate::screenshot) struct Controls {
    pub stage: Stage,
    pub options: OptionsMenu,
    pub style: bool,
    pub delay: u8,
    pub pointer: bool,
    pub browse_destination: bool,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(in crate::screenshot) enum OptionsMenu {
    #[default]
    Closed,
    Settings,
    Delay,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(in crate::screenshot) enum Stage {
    #[default]
    Selection,
    Annotation,
    Crop,
}

impl Controls {
    pub fn editing(self) -> bool {
        self.stage != Stage::Selection
    }

    pub fn cropping(self) -> bool {
        self.stage == Stage::Crop
    }
}
