use shared_raster::IconKind;

#[derive(Clone, Copy, PartialEq)]
pub enum Workspace {
    Empty,
    Occupied,
    Active,
}

pub trait Workspaces {
    fn workspace(&self, index: usize) -> Workspace;
    fn floating(&self) -> bool;
}

#[derive(Clone, Copy, Default, PartialEq)]
pub struct AppWindows {
    pub focused: bool,
    pub count: usize,
}

pub trait Windows {
    fn windows(&self, app_id: &str) -> AppWindows;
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
    fn track_title(&self) -> &str {
        ""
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

    fn floating(&self) -> bool {
        false
    }
}

#[cfg(test)]
impl Windows for Demo {
    fn windows(&self, app_id: &str) -> AppWindows {
        let count = match app_id {
            "firefox" => 2,
            "foot" | "editor" | "chat" => 1,
            _ => 0,
        };

        AppWindows {
            focused: app_id == "foot",
            count,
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
