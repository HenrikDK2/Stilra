//! Layout all expanded rows, including those outside the scrolling viewport.
use super::{
    BOOKMARKS, DEVICES, NETWORK, NetworkActions, PLACES, ROW_HEIGHT, Rect, Row, Sidebar, network,
};

pub(super) const INSET: i32 = 8;
const INDENT: i32 = 12;

/// Children keep their full row hit area, with painted content one level deeper.
pub(super) fn child(rect: Rect) -> Rect {
    Rect::new(rect.x + INDENT, rect.y, rect.width - INDENT, rect.height)
}

impl Sidebar {
    pub(super) fn rows(&self, area: Rect) -> impl Iterator<Item = (Rect, Row<'_>)> {
        self.layout(area)
            .1
            .filter(|(rect, clip, _)| rect == clip)
            .map(|(rect, _, row)| (rect, row))
    }

    pub(super) fn layout(&self, area: Rect) -> (i32, impl Iterator<Item = (Rect, Rect, Row<'_>)>) {
        let local = |d: &&super::Drive| !network::is_share(d);
        let remote = |d: &&super::Drive| network::is_share(d);
        let height = |row: &Row<'_>| match row {
            Row::Local(_) | Row::Saved(_) => super::Sections::checked_link_height(Some("")),
            Row::Drive(drive) if network::is_share(drive) => {
                super::Sections::checked_link_height(Some(""))
            }
            Row::Drive(drive) => self.devices.height(drive),
            _ => ROW_HEIGHT,
        };
        let connect = self.network_actions != NetworkActions::LocalOnly;
        let share = self.network_actions == NetworkActions::All;
        let shares = connect
            .then_some(Row::Network)
            .into_iter()
            .chain(share.then_some(Row::ShareFolder))
            .chain(self.local_shares.iter().map(Row::Local))
            .chain(
                self.visible_saved
                    .iter()
                    .filter(move |_| connect)
                    .map(Row::Saved),
            )
            .chain(
                self.drives
                    .iter()
                    .filter(move |drive| connect && remote(drive))
                    .map(Row::Drive),
            );
        let drives = self.drives.iter().filter(local).map(Row::Drive);
        // SectionList clips animated bodies. Apply the viewport clip separately at paint time.
        let bounds = Rect::new(area.x, 0, area.width, i32::MAX);
        let (top, places) = self.sections.layout(
            bounds,
            INSET,
            (PLACES, Row::Section(PLACES, "Places")),
            (
                self.places.len() as i32 * ROW_HEIGHT,
                self.places.iter().map(Row::Place),
            ),
            height,
        );
        let show_network = connect || !self.local_shares.is_empty();
        let (network_bottom, network) = self.sections.layout(
            bounds,
            top + INSET,
            (NETWORK, Row::Section(NETWORK, "Network")),
            (shares.clone().map(|row| height(&row)).sum(), shares),
            height,
        );
        let top = if show_network { network_bottom } else { top };
        let network = network.filter(move |_| show_network);
        let (top, bookmarks) = self.sections.layout(
            bounds,
            top + INSET,
            (BOOKMARKS, Row::Section(BOOKMARKS, "Bookmarks")),
            (
                self.bookmarks.len() as i32 * ROW_HEIGHT,
                self.bookmarks.iter().map(Row::Bookmark),
            ),
            height,
        );
        let (bottom, devices) = self.sections.layout(
            bounds,
            top + INSET,
            (DEVICES, Row::Section(DEVICES, "Devices")),
            (drives.clone().map(|row| height(&row)).sum(), drives),
            height,
        );
        let gap = self.edits.gap.shift(self.bookmarks.len());
        let max = (bottom + gap + 4 - area.height).max(0);
        let offset = area.y - self.scroll.min(max);
        let mut bookmark = 0;
        let rows =
            places
                .chain(network)
                .chain(bookmarks)
                .chain(devices)
                .map(move |(rect, clip, row)| {
                    let shift = match &row {
                        Row::Bookmark(_) => {
                            bookmark += 1;
                            self.edits.gap.shift(bookmark - 1)
                        }
                        Row::Section(DEVICES, _) => gap,
                        Row::Drive(drive) if !network::is_share(drive) => gap,
                        _ => 0,
                    };
                    let moved = |rect: Rect| {
                        Rect::new(rect.x, rect.y + offset + shift, rect.width, rect.height)
                    };
                    (moved(rect), moved(clip), row)
                });
        (max, rows)
    }
}
