//! Keep focus and presses on their original network or device across service refreshes.
mod entry;
mod events;
mod menu;
mod rename;
#[cfg(test)]
mod tests;

pub(super) use entry::{Entry, Field};
pub(super) use menu::RowMenu;
use panel_system::zerotier::{Command, Health, Network, Snapshot};
pub(super) use rename::Rename;
use stilra_app::{ScrollDriver, ScrollFeed};
use stilra_ui::{
    Rect, TextEdit,
    interact::State,
    widgets::{CopyFeedback, DisclosureMotion},
};
use stilra_wlclient::monotonic_ns;

pub(crate) enum Effect {
    Command(Command),
    Copy(String),
    Close,
}

/// A device on a network's member page.
#[derive(Clone, Copy)]
pub(super) struct Member<'a> {
    pub(super) id: &'a str,
    pub(super) name: &'a str,
    pub(super) addresses: &'a [String],
}

#[derive(Clone, Default, PartialEq, Eq)]
pub(super) enum Page {
    #[default]
    List,
    Join,
    Details(String, Option<String>),
}

impl Page {
    pub(super) fn details<'a>(
        &self,
        snapshot: &'a Snapshot,
    ) -> Option<(&'a Network, Option<Member<'a>>)> {
        let Self::Details(id, device) = self else {
            return None;
        };
        let network = snapshot
            .networks
            .iter()
            .find(|n| n.id == *id && n.connected)?;
        let device = match device {
            Some(id) => Some(Self::member(network, id)?),
            None => None,
        };
        Some((network, device))
    }

    /// The live list knows every member; a directory device without a live
    /// entry still has a page.
    fn member<'a>(network: &'a Network, id: &str) -> Option<Member<'a>> {
        if let Some(peer) = network
            .peers
            .as_ref()
            .and_then(|peers| peers.list.iter().find(|p| p.id == id))
        {
            return Some(Member {
                id: &peer.id,
                name: &peer.name.text,
                addresses: &peer.addresses,
            });
        }
        let device = network.devices.as_ref()?.iter().find(|d| d.id == id)?;
        Some(Member {
            id: &device.id,
            name: if device.name.is_empty() {
                &device.id
            } else {
                &device.name
            },
            addresses: &device.addresses,
        })
    }

    pub(super) fn available(&self, snapshot: &Snapshot) -> bool {
        match self {
            Self::List => true,
            Self::Join => snapshot.health == Health::Online && !snapshot.read_only,
            Self::Details(..) => self.details(snapshot).is_some(),
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub(super) enum Hit {
    Switch(bool),
    Open(Page),
    Ids,
    Retry,
    Back,
    Field,
    Cancel,
    Submit,
    Copy(usize, String),
}

#[derive(Default)]
pub(crate) struct View {
    pub(super) page: Page,
    pub(super) field: Field,
    pub(super) rename: Option<Rename>,
    pub(super) menu: Option<RowMenu>,
    pub(super) invalid: bool,
    pub(super) ids: DisclosureMotion,
    pub(super) ids_bottom: i32,
    pub(super) offset: i32,
    pub(super) restore: bool,
    member_offset: i32,
    pub(super) age_deadline: Option<u64>,
    pub(super) max: i32,
    pub(super) viewport: Rect,
    pub(super) targets: Vec<(Rect, Hit)>,
    pub(super) focus: Option<Hit>,
    pointer: Option<(i32, i32)>,
    pressed: Option<Hit>,
    driver: ScrollDriver,
    animate: Option<bool>,
    pub(super) feedback: stilra_app::text_field::CopyStatus<usize>,
}

impl View {
    /// Rebuild the hit map on the next frame before accepting another activation.
    pub(crate) fn refresh(&mut self, data: &Snapshot) {
        self.pressed = None;
        self.targets.clear();
        self.check_menu(data);
        if self.rename.is_some() && self.renaming(data).is_none() {
            self.finish_rename(false);
        }
        if !self.page.available(data) {
            self.back(data);
        } else if matches!(self.focus, Some(Hit::Copy(..))) && self.listed_network().is_none() {
            self.focus = None;
            self.feedback = Default::default();
        }
    }

    /// The network whose member list is on screen, if any.
    pub(crate) fn listed_network(&self) -> Option<&str> {
        match &self.page {
            Page::Details(network, None) => Some(network),
            _ => None,
        }
    }

    pub(crate) fn edit(&mut self) -> Option<&mut TextEdit<Entry>> {
        let editing =
            self.rename.is_some() || (self.page == Page::Join && self.focus == Some(Hit::Field));
        editing.then_some(&mut *self.field)
    }

    pub(crate) fn hovering(&self) -> bool {
        self.hovered().is_some()
    }

    // A clipped ID is in the keyboard order while opening, but only its
    // revealed pixels can receive pointer input.
    fn contains(&self, rect: Rect, hit: &Hit, x: i32, y: i32) -> bool {
        if matches!(hit, Hit::Copy(3 | 4, _))
            && matches!(self.page, Page::Details(_, None))
            && y >= self.ids_bottom
        {
            return false;
        }
        rect.contains(x, y)
            && (matches!(hit, Hit::Switch(_) | Hit::Back) || self.viewport.contains(x, y))
    }

    fn hovered(&self) -> Option<&Hit> {
        let (x, y) = self.pointer?;
        let mut over = self
            .targets
            .iter()
            .filter(|(r, h)| self.contains(*r, h, x, y))
            .map(|(_, h)| h);
        // A copy target sits inside its row and wins over it.
        let first = over.next()?;
        Some(over.find(|h| matches!(h, Hit::Copy(..))).unwrap_or(first))
    }

    pub(super) fn target(&mut self, rect: Rect, hit: Hit) -> State {
        let state = State {
            focus: self.focus.as_ref() == Some(&hit),
            hover: self
                .pointer
                .is_some_and(|(x, y)| self.menu.is_none() && self.contains(rect, &hit, x, y)),
            pressed: self.pressed.as_ref() == Some(&hit),
            ..Default::default()
        };
        self.targets.push((rect, hit));
        state
    }

    pub(super) fn back(&mut self, data: &Snapshot) {
        if let Page::Details(network, Some(_)) = &self.page {
            let parent = Page::Details(network.clone(), None);
            if parent.available(data) {
                let member = Hit::Open(self.page.clone());
                self.navigate(parent);
                self.offset = self.member_offset;
                self.focus = Some(member);
                self.restore = true;
                return;
            }
        }
        self.navigate(Page::List);
    }

    pub(super) fn navigate(&mut self, page: Page) {
        self.focus = (page == Page::Join).then_some(Hit::Field);
        if page == Page::List {
            self.ids = DisclosureMotion::default();
        } else {
            self.ids.settle();
        }

        if self.listed_network().is_some() && matches!(page, Page::Details(_, Some(_))) {
            self.member_offset = self.offset;
        }

        self.page = page;
        if self.rename.take().is_some() {
            self.field = Field::default();
        }
        self.menu = None;
        self.restore = false;
        self.age_deadline = None;
        self.invalid = false;
        self.feedback = Default::default();
        self.pressed = None;
        self.targets.clear();
        self.offset = 0;
        self.max = 0;
        self.driver = ScrollDriver::default();
    }

    pub(crate) fn copied(&mut self, success: bool) {
        if let Some(Hit::Copy(index, _)) = &self.focus {
            self.feedback.set(*index, success, monotonic_ns());
        }
    }

    pub(super) fn notice(&self) -> CopyFeedback {
        self.feedback.feedback()
    }

    pub(super) fn reconcile(&mut self) {
        let absent = |hit: &Hit| !self.targets.iter().any(|(_, h)| h == hit);
        if self.focus.as_ref().is_some_and(absent) {
            self.focus = None;
            self.feedback = Default::default();
        }
        if self.pressed.as_ref().is_some_and(absent) {
            self.pressed = None;
        }
    }

    pub(crate) fn deadline(&self) -> Option<u64> {
        let frame = (self.driver.animating() || self.ids.moving())
            .then(|| monotonic_ns() + stilra_app::SCROLL_FRAME_NS);
        frame
            .into_iter()
            .chain(self.feedback.deadline())
            .chain(self.age_deadline)
            .min()
    }

    fn animate(&mut self) -> bool {
        *self
            .animate
            .get_or_insert_with(ScrollFeed::session_animates)
    }

    pub(crate) fn advance(&mut self, now: u64) -> bool {
        let age_changed = self.age_deadline.is_some_and(|at| now >= at);
        if age_changed {
            self.age_deadline = None;
        }
        let sampled = self.ids.advance(now);
        let expired = self.feedback.expire(now) || age_changed || sampled;
        let animate = self.animate();
        self.driver.tick(&mut self.offset, self.max, animate, now).0 || expired
    }
}
