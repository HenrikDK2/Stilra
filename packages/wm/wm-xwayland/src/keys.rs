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
    generation: u64,
    overflowed: bool,
    pub(crate) clicked: bool,
}

/// Bound input held for a globally active client that never takes focus.
const MAX_HELD_KEYS: usize = 256;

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
        self.finish();
        self.window = window;
        self.generation = self.generation.wrapping_add(1);
    }

    /// The ticket was acknowledged. A later check of this same window gets
    /// a fresh queue without changing the generation of the active window.
    pub fn finish(&mut self) {
        self.window = None;
        self.keys.clear();
        self.overflowed = false;
        self.clicked = false;
    }

    /// A click may be the first interaction after a client ignored WM_TAKE_FOCUS.
    /// Keep the same ticket while we check the server, including any held keys.
    pub fn clicked(&mut self, window: u32) {
        self.window = Some(window);
        self.clicked = true;
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// An XID can be focused again before its previous acknowledgement arrives.
    pub fn pending(&self) -> Option<(u32, u64)> {
        self.window.map(|window| (window, self.generation))
    }

    pub fn note_time(&mut self, time: u32) {
        if time != 0 && (self.x_time == 0 || time.wrapping_sub(self.x_time) < 1 << 31) {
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

        if self.keys.len() == MAX_HELD_KEYS {
            // Do not replay an incomplete press/release sequence.
            self.keys.clear();
            self.overflowed = true;
        }

        if self.overflowed {
            return true;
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
        | stilra_x11::Event::SelectionNotify { time, .. }
        | stilra_x11::Event::SelectionOwner { time, .. } => time,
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
    fn returning_to_same_window_invalidates_old_acknowledgement() {
        let mut focus = FocusDelivery::default();
        focus.change(Some(10));
        let old = focus.pending();
        focus.hold(1, 2, 30, true, [0; 4]);
        focus.change(Some(11));
        focus.change(Some(10));

        assert_ne!(focus.pending(), old);
        assert!(focus.keys.is_empty());
    }

    #[test]
    fn click_keeps_pending_keys_but_cannot_retry_after_focus_leaves() {
        let mut focus = FocusDelivery::default();
        focus.change(Some(10));
        let ticket = focus.pending();
        focus.hold(1, 2, 30, true, [0; 4]);
        focus.clicked(10);
        assert_eq!(focus.pending(), ticket);
        assert_eq!(focus.keys.len(), 1);
        focus.change(None);
        assert!(!focus.clicked);
        assert!(focus.keys.is_empty());
    }

    #[test]
    fn old_selection_timestamp_does_not_rewind_x_clock() {
        let mut focus = FocusDelivery::default();
        focus.note_time(u32::MAX - 2);
        focus.note_time(4);
        focus.note_time(u32::MAX - 1);
        assert_eq!(focus.time(), 4);

        note_event_time(
            &mut focus,
            Event::SelectionOwner {
                subtype: 0,
                window: 1,
                owner: 2,
                selection: 3,
                time: 12,
                selection_time: 5,
            },
        );
        assert_eq!(focus.time(), 12);
    }

    #[test]
    fn unresponsive_focus_client_does_not_accumulate_unbounded_keys() {
        let mut focus = FocusDelivery::default();
        focus.change(Some(10));

        for serial in 0..=super::MAX_HELD_KEYS as u32 {
            assert!(focus.hold(serial, 1, 30, true, [0; 4]));
        }

        assert!(focus.keys.is_empty());
        assert!(focus.hold(1000, 1, 30, false, [0; 4]));
        assert!(focus.keys.is_empty());

        focus.change(Some(11));
        assert!(focus.hold(1001, 1, 30, true, [0; 4]));
        assert_eq!(focus.keys.len(), 1);
    }

    #[test]
    fn click_after_overflow_and_acknowledgment_can_hold_new_keys() {
        let mut focus = FocusDelivery::default();
        focus.change(Some(10));
        focus.clicked(10);
        for serial in 0..=super::MAX_HELD_KEYS as u32 {
            assert!(focus.hold(serial, 1, 30, true, [0; 4]));
        }
        let ticket = focus.pending();
        focus.finish();
        focus.clicked(10);
        assert_eq!(focus.pending(), ticket);
        assert!(focus.hold(1002, 1, 30, true, [0; 4]));
        assert_eq!(focus.keys.len(), 1);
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
