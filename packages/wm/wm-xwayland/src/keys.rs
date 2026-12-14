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
    /// State before this key, for restoring context when replay is delayed.
    pub before: [u32; 4],
    pub mods: [u32; 4],
    /// This event came from the input method's post-grab forwarding stream.
    pub forwarded: bool,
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

    pub fn overflowed(&self) -> bool {
        self.overflowed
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

    pub fn hold(&mut self, event: SeatKey) -> bool {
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

        self.keys.push(event);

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
mod tests;
