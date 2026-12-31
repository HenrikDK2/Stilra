//! Panel status and workspace provider traits plus compact keyboard layout label.

#[derive(Clone, Copy, PartialEq)]
pub enum Workspace {
    Empty,
    Occupied,
    /// Occupied, with a window that asked for attention.
    Urgent,
    Active,
}

pub trait Workspaces {
    fn workspace(&self, index: usize) -> Workspace;
}

#[derive(Clone, Copy, Default, PartialEq)]
pub struct AppWindows {
    pub minimized: usize,
    pub focused: bool,
    pub count: usize,
    /// A window of the app asked for attention.
    pub urgent: bool,
}

pub use panel_dashboard::Indicator;

/// Up to three characters of a configured keyboard layout name.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct LayoutLabel([u8; 12]);

impl LayoutLabel {
    #[inline]
    pub fn new(name: &str) -> Self {
        let end = name
            .char_indices()
            .nth(3)
            .map_or(name.len(), |(index, _)| index);
        let mut bytes = [0; 12];
        bytes[..end].copy_from_slice(&name.as_bytes()[..end]);

        Self(bytes)
    }

    #[inline]
    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.0)
            .unwrap_or_default()
            .trim_end_matches('\0')
    }
}

pub trait Status {
    fn indicators(&self) -> [Option<Indicator>; 10];

    /// Pulse index of the default microphone while it is muted.
    fn muted_source(&self) -> Option<u32> {
        None
    }
}

pub struct Demo;

impl Workspaces for Demo {
    fn workspace(&self, index: usize) -> Workspace {
        match index {
            0 => Workspace::Active,
            1 | 3 => Workspace::Occupied,
            _ => Workspace::Empty,
        }
    }
}

impl Status for Demo {
    fn indicators(&self) -> [Option<Indicator>; 10] {
        use stilra_raster::IconKind::*;
        [
            Wifi(3),
            EthernetOff,
            Vpn,
            Bluetooth,
            VolumeHigh,
            Brightness,
            Bell,
            Battery {
                level: 82,
                charging: false,
            },
            Play,
            ChevronRight,
        ]
        .map(|icon| {
            Some(Indicator {
                icon,
                available: icon != EthernetOff,
                badge: (icon == Bell).then_some(4),
                percent: None,
            })
        })
    }
}
