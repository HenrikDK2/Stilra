//! Where the popover sits and which local network the computer is on.
use super::paint::choice;
use super::{Focus, Lan, Line, Sharing};
use stilra_app::ui::{Rect, Text, widgets::ServiceCard};
use stilra_network_api::{ActiveNetworks, Kind};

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
    /// Width of each line's dropdown trigger.
    pub widths: Vec<i32>,
    /// While Addresses and what follows grow in: the first such line and how
    /// far they are.
    pub reveal: Option<(usize, f32)>,
}

impl Placed {
    /// A row's dropdown trigger.
    pub fn choice(&self, index: usize) -> Rect {
        let width = self
            .widths
            .get(index)
            .copied()
            .unwrap_or(super::paint::CHOICE);
        self.rows
            .get(index)
            .map_or(Rect::default(), |(row, _)| choice(*row, width))
    }

    /// Lines that are still appearing take no pointer, key or copy.
    pub fn reachable(&self, index: usize) -> bool {
        self.reveal.is_none_or(|(from, _)| index < from)
    }

    /// How opaque a line is while it appears.
    pub fn fade(&self, index: usize) -> Option<f32> {
        self.reveal
            .filter(|(from, _)| index >= *from)
            .map(|(_, amount)| amount)
    }
}

impl Sharing {
    fn asks(&self) -> bool {
        self.question.is_some() && self.page.is_none()
    }

    pub(super) fn place(&self, text: &mut Text, bounds: Rect) -> Placed {
        let lines = self.lines();
        let reveal = self.reveal_from(&lines);
        let tall = |index: usize, line: &Line| match reveal {
            Some((from, amount)) if index >= from => (line.height() as f32 * amount).round() as i32,
            _ => line.height(),
        };
        let top = if self.page.is_some() {
            PAGE_TOP
        } else {
            ServiceCard::HEADER
        };
        let bottom = if self.asks() { FOOTER } else { INSET };
        let body: i32 = lines.iter().enumerate().map(|(i, l)| tall(i, l)).sum();
        let height = top + body + bottom;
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
        let inner = area.width - 2 * INSET;
        let widths = lines
            .iter()
            .map(|line| self.choice_width(text, line, inner))
            .collect();
        let rows = lines
            .into_iter()
            .enumerate()
            .map(|(index, line)| {
                let height = tall(index, &line);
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
            widths,
            reveal,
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
