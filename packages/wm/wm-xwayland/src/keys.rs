//! Xwayland key routing modes, routed keys and focus-held seat keys.

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Mode {
    Off,
    On,
    #[default]
    Lazy,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Keys {
    None,
    #[default]
    Rules,
    All,
}

impl std::str::FromStr for Mode {
    type Err = &'static str;
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "off" => Ok(Self::Off),
            "on" => Ok(Self::On),
            "lazy" => Ok(Self::Lazy),
            _ => Err("expected off, on or lazy"),
        }
    }
}

impl std::str::FromStr for Keys {
    type Err = &'static str;
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "none" => Ok(Self::None),
            "rules" => Ok(Self::Rules),
            "all" => Ok(Self::All),
            _ => Err("expected none, rules or all"),
        }
    }
}

pub struct RoutedKey {
    pub window: u32,
    pub time: u32,
    pub key: u8,
    pub mods: u16,
    pub down: bool,
}

/// X focus and seat input travel over independent sockets. Hold early keys
/// until Xwayland has processed the focus request for the entered surface.
#[derive(Default)]
pub struct FocusDelivery {
    pub window: Option<u32>,
    /// Seat keys held until Xwayland applies the focus request.
    pub keys: Vec<SeatKey>,
    /// Latest non-zero X11 server timestamp seen on X11 events.
    pub x_time: u32,
    /// Windows whose focus model (`WM_HINTS.input` / `WM_PROTOCOLS`) changed.
    pub dirty_windows: Vec<u32>,
}

pub struct SeatKey {
    pub serial: u32,
    pub time: u32,
    pub key: u32,
    pub down: bool,
    pub mods: [u32; 4],
}

impl FocusDelivery {
    pub fn reserve(&mut self) {
        self.keys.reserve(16);
    }

    pub fn change(&mut self, window: Option<u32>) {
        self.window = window;
        self.keys.clear();
    }

    pub fn note_time(&mut self, time: u32) {
        if time != 0 {
            self.x_time = time;
        }
    }

    pub fn time(&self) -> u32 {
        self.x_time
    }

    pub fn mark_dirty(&mut self, window: u32) {
        if !self.dirty_windows.contains(&window) {
            self.dirty_windows.push(window);
        }
    }

    pub fn take_dirty(&mut self, focus: u32) -> bool {
        let hit = focus != 0 && self.dirty_windows.contains(&focus);
        self.dirty_windows.clear();

        hit
    }

    pub fn hold(&mut self, serial: u32, time: u32, key: u32, down: bool, mods: [u32; 4]) -> bool {
        if self.window.is_none() {
            return false;
        }

        self.keys.push(SeatKey {
            serial,
            time,
            key,
            down,
            mods,
        });

        true
    }
}

pub(crate) fn note_event_time(focus: &mut FocusDelivery, event: stilra_x11::Event) {
    let time = match event {
        stilra_x11::Event::Property { time, .. }
        | stilra_x11::Event::SelectionClear { time, .. }
        | stilra_x11::Event::SelectionRequest { time, .. }
        | stilra_x11::Event::SelectionNotify { time, .. } => time,
        stilra_x11::Event::SelectionOwner {
            time,
            selection_time,
            ..
        } => {
            if selection_time != 0 {
                selection_time
            } else {
                time
            }
        }
        _ => 0,
    };

    focus.note_time(time);
}

#[cfg(test)]
mod tests {
    use super::{FocusDelivery, note_event_time};
    use stilra_x11::Event;

    #[test]
    fn tracks_nonzero_x_time_across_focus_changes() {
        let mut focus = FocusDelivery::default();
        assert_eq!(focus.time(), 0);
        focus.note_time(12345);
        assert_eq!(focus.time(), 12345);
        focus.note_time(0);
        assert_eq!(focus.time(), 12345);

        note_event_time(
            &mut focus,
            Event::Property {
                window: 1,
                atom: 2,
                time: 67890,
                deleted: false,
            },
        );
        assert_eq!(focus.time(), 67890);

        focus.change(Some(0x42));
        assert!(focus.hold(1, 100, 38, true, [0; 4]));
        assert_eq!(focus.keys.len(), 1);
        assert_eq!(focus.time(), 67890);

        focus.change(None);
        assert!(focus.keys.is_empty());
        assert!(!focus.hold(2, 101, 38, false, [0; 4]));
        assert_eq!(focus.time(), 67890);
    }

    #[test]
    fn dirty_focus_model_matches_active_window_and_clears() {
        let mut focus = FocusDelivery::default();
        focus.mark_dirty(0x10);
        focus.mark_dirty(0x10);
        assert_eq!(focus.dirty_windows, [0x10]);
        assert!(!focus.take_dirty(0x20));
        assert!(focus.dirty_windows.is_empty());

        focus.mark_dirty(0x30);
        assert!(!focus.take_dirty(0));
        focus.mark_dirty(0x30);
        assert!(focus.take_dirty(0x30));
        assert!(focus.dirty_windows.is_empty());
    }
}
