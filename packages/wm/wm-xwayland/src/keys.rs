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
