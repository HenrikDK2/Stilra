//! Where the popover sits and which local network the computer is on.
use super::{Focus, Lan, Line, Sharing};
use stilra_app::ui::{Rect, widgets::ServiceCard};
use stilra_network::{ActiveNetworks, Kind};

pub(super) const WIDTH: i32 = 368;
const INSET: i32 = 12;
const FOOTER: i32 = 8 + 32 + 12;
const PAGE_TOP: i32 = 52;

/// The local network carrying the default route, when NetworkManager can say
/// exactly which one it is. Unknown networks are never treated as private.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::app::network) struct Here {
    pub network: Lan,
    /// NetworkManager's profile name, else the Wi-Fi name.
    pub name: String,
    pub wifi: bool,
    /// This computer's addresses there, IPv4 first.
    pub addresses: Vec<std::net::IpAddr>,
}

impl Here {
    pub(in crate::app::network) fn find(networks: &ActiveNetworks) -> Option<Self> {
        let connection = networks
            .known()?
            .iter()
            .find(|c| c.activated && c.default_route && !c.tunnel)?;
        let network = Lan::parse(&connection.identity()?.key())?;
        let wifi = connection.kind == Kind::Wifi;
        let clean = |name: &str| -> String {
            name.trim()
                .chars()
                .filter(|c| !c.is_control())
                .take(64)
                .collect()
        };
        let ssid = connection
            .wifi
            .as_ref()
            .filter(|_| wifi)
            .map(|access| clean(&access.ssid.to_string()));
        let name = [Some(clean(&connection.name)), ssid]
            .into_iter()
            .flatten()
            .find(|name| !name.is_empty())
            .unwrap_or_else(|| "Ethernet".into());
        Some(Self {
            network,
            name,
            wifi,
            addresses: connection.addresses.clone(),
        })
    }
}

/// Every line and the rect it occupies, top to bottom.
pub(super) struct Placed {
    pub area: Rect,
    pub rows: Vec<(Rect, Line)>,
    pub buttons: Option<[Rect; 2]>,
}

impl Sharing {
    fn asks(&self) -> bool {
        self.question.is_some() && self.page.is_none()
    }

    pub(super) fn place(&self, bounds: Rect) -> Placed {
        let lines = self.lines();
        let top = if self.page.is_some() {
            PAGE_TOP
        } else {
            ServiceCard::HEADER
        };
        let bottom = if self.asks() { FOOTER } else { INSET };
        let height = top + lines.iter().map(Line::height).sum::<i32>() + bottom;
        let height = height.min(bounds.height - 16).max(0);
        let width = WIDTH.min(bounds.width - 16).max(0);
        let anchor = self.anchor;
        let (x, y) = if anchor.width > width {
            // A Details row: below the row, from its name, or above when it fits better.
            let below = anchor.bottom() + 4;
            let y = if below + height > bounds.bottom() - 8 && anchor.y - 4 - height >= bounds.y + 8
            {
                anchor.y - 4 - height
            } else {
                below
            };
            (anchor.x + 32, y)
        } else if anchor.right() + 8 + width <= bounds.right() - 8 {
            (anchor.right() + 8, anchor.y)
        } else {
            (anchor.x - 8 - width, anchor.y)
        };
        let x = x.min(bounds.right() - 8 - width).max(bounds.x + 8);
        let y = y.min(bounds.bottom() - 8 - height).max(bounds.y + 8);
        let area = Rect::new(x, y, width, height);
        let mut y = area.y + top;
        let rows = lines
            .into_iter()
            .map(|line| {
                let height = line.height();
                let row = Rect::new(area.x + INSET, y, area.width - 2 * INSET, height);
                y += height;
                (row, line)
            })
            .collect();
        let buttons = self.asks().then(|| {
            let row = Rect::new(area.x + 16, area.bottom() - 12 - 32, area.width - 32, 32);
            stilra_app::ui::widgets::DialogActions::buttons(row, true)
        });
        Placed {
            area,
            rows,
            buttons,
        }
    }

    pub(super) fn switch(&self, area: Rect) -> Option<Rect> {
        (self.page.is_none() && self.refusal().is_none() && self.status.is_some())
            .then(|| ServiceCard(area).switch())
    }

    pub(super) fn focus_line(&self) -> Option<usize> {
        match self.focus {
            Focus::Line(index) => Some(index),
            _ => None,
        }
    }

    pub(in crate::app::network) fn set_anchor(&mut self, anchor: Rect) {
        self.anchor = anchor;
    }

    pub(in crate::app::network) fn set_here(&mut self, here: Option<Here>) -> bool {
        if self.here == here {
            return false;
        }
        self.here = here;
        true
    }
}
