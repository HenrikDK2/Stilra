use stilra_raster::IconKind;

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

#[derive(Clone, Copy, PartialEq)]
pub struct Indicator {
    pub icon: IconKind,
    pub available: bool,
    pub badge: Option<u16>,
    pub percent: Option<u16>,
}

pub trait Status {
    fn indicators(&self) -> [Option<Indicator>; 10];

    /// Pulse index of the default microphone while it is muted.
    fn muted_source(&self) -> Option<u32> {
        None
    }
}

#[cfg(test)]
#[expect(dead_code, reason = "optional demo fixture for rail tests")]
pub struct Demo;

#[cfg(test)]
impl Workspaces for Demo {
    fn workspace(&self, index: usize) -> Workspace {
        match index {
            0 => Workspace::Active,
            1 | 3 => Workspace::Occupied,
            _ => Workspace::Empty,
        }
    }
}

#[cfg(test)]
impl Status for Demo {
    fn indicators(&self) -> [Option<Indicator>; 10] {
        use IconKind::*;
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
