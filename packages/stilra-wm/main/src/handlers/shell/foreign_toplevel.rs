use crate::capture::policy::List;
use crate::handlers::user_data::Data;
use crate::handlers::*;
use crate::state::Surface;
use std::collections::{BTreeMap, HashSet};
use wayland_protocols::ext::foreign_toplevel_list::v1::server::{
    ext_foreign_toplevel_handle_v1 as ext_handle, ext_foreign_toplevel_list_v1 as ext_list,
};

use wayland_protocols_wlr::foreign_toplevel::v1::server::{
    zwlr_foreign_toplevel_handle_v1 as wlr_handle, zwlr_foreign_toplevel_manager_v1 as wlr_list,
};

mod events;
use events::Entry;

type Key = (u32, u64);
type ExtHandle = ext_handle::ExtForeignToplevelHandleV1;
type WlrHandle = wlr_handle::ZwlrForeignToplevelHandleV1;

enum Manager {
    Ext(ext_list::ExtForeignToplevelListV1),
    Wlr(wlr_list::ZwlrForeignToplevelManagerV1),
}

impl Manager {
    fn announce(&self, display: &DisplayHandle, key: Key) -> Option<Handle> {
        match self {
            Self::Ext(list) => {
                let handle = list
                    .client()?
                    .create_resource::<ExtHandle, _, State>(display, 1, Data(key))
                    .ok()?;
                list.toplevel(&handle);
                handle.identifier(format!("{:08x}{:016x}", key.0, key.1));
                Some(Handle::Ext(handle))
            }
            Self::Wlr(list) => {
                let handle = list
                    .client()?
                    .create_resource::<WlrHandle, _, State>(display, list.version(), Data(key))
                    .ok()?;
                list.toplevel(&handle);
                Some(Handle::Wlr(handle))
            }
        }
    }

    /// Whether the direct-capture policy lets this list announce toplevels.
    fn announces(&self, state: &State) -> bool {
        state.consent.policy.lists(&match self {
            Self::Ext(list) => List::Ext(list.clone()),
            Self::Wlr(list) => List::Wlr(list.clone()),
        })
    }

    fn alive(&self) -> bool {
        match self {
            Self::Ext(list) => list.is_alive(),
            Self::Wlr(list) => list.is_alive(),
        }
    }
}

enum Handle {
    Ext(ExtHandle),
    Wlr(WlrHandle),
}

#[derive(Default)]
pub struct Lists {
    subscriptions: Vec<Subscription>,
    pub(crate) dirty: bool,
}

impl Lists {
    pub fn changed(&mut self) {
        self.dirty = true;
    }
}

struct Subscription {
    manager: Manager,
    stopped: bool,
    entries: BTreeMap<Key, Entry>,
}

fn listed(surface: &Surface) -> bool {
    surface.mapped
        && (surface.window.toplevel.is_some()
            || surface.x.window.is_some() && !surface.x.override_redirect)
}

impl Subscription {
    fn update(&mut self, state: &State, display: &DisplayHandle) {
        let live: HashSet<Key> = if self.entries.is_empty() {
            HashSet::new()
        } else {
            let listed = state.surfaces.iter().filter(|s| listed(s));
            listed.map(|s| (s.id, s.map_generation)).collect()
        };

        self.entries.retain(|key, entry| {
            if live.contains(key) {
                return true;
            }

            entry.close();
            false
        });

        // Announce every handle before referencing a parent in this subscription.
        if !self.stopped && self.manager.announces(state) {
            for surface in state.surfaces.iter().filter(|s| listed(s)) {
                let key = (surface.id, surface.map_generation);

                if let std::collections::btree_map::Entry::Vacant(slot) = self.entries.entry(key)
                    && let Some(handle) = self.manager.announce(display, key)
                {
                    let entry = slot.insert(Entry::new(handle));

                    if matches!(self.manager, Manager::Ext(_)) {
                        entry.update(surface, state, None);
                    }
                }
            }
        }

        for surface in state.surfaces.iter().filter(|s| listed(s)) {
            let parent = surface
                .window
                .parent_id
                .and_then(|id| self.entries.range((id, 0)..=(id, u64::MAX)).next())
                .map(|(key, entry)| (*key, entry.wlr().cloned()));
            if let Some(entry) = self.entries.get_mut(&(surface.id, surface.map_generation)) {
                entry.update(surface, state, parent);
            }
        }
    }
}

/// Most foreign-toplevel list subscriptions one client may hold.
const MAX_SUBSCRIPTIONS_PER_CLIENT: usize = 16;
/// Hard cap across all clients on live or retained subscriptions.
const MAX_TOTAL_SUBSCRIPTIONS: usize = 256;

impl State {
    fn too_many_foreign_subscriptions(&mut self, client: &Client) -> bool {
        self.shell
            .foreign
            .subscriptions
            .retain(|sub| sub.manager.alive() || sub.entries.values().any(Entry::alive));
        if self.shell.foreign.subscriptions.len() >= MAX_TOTAL_SUBSCRIPTIONS {
            return true;
        }
        self.shell
            .foreign
            .subscriptions
            .iter()
            .filter(|sub| {
                sub.manager.alive()
                    && match &sub.manager {
                        Manager::Ext(list) => list.client().is_some_and(|c| c.id() == client.id()),
                        Manager::Wlr(list) => list.client().is_some_and(|c| c.id() == client.id()),
                    }
            })
            .count()
            >= MAX_SUBSCRIPTIONS_PER_CLIENT
    }

    fn subscribe(&mut self, manager: Manager) {
        let display = match &manager {
            Manager::Ext(m) => m.handle(),
            Manager::Wlr(m) => m.handle(),
        }
        .upgrade()
        .unwrap()
        .into();
        let mut subscription = Subscription {
            manager,
            stopped: false,
            entries: BTreeMap::new(),
        };

        if self.session.lock.locked() {
            self.shell.foreign.changed();
        } else {
            subscription.update(self, &display);
        }
        self.shell.foreign.subscriptions.push(subscription);
    }

    pub fn flush_foreign(&mut self, display: &DisplayHandle) {
        if self.session.lock.locked() {
            return;
        }

        self.flush_panel_icons(display, self.shell.foreign.dirty);

        if !std::mem::take(&mut self.shell.foreign.dirty) {
            return;
        }

        let mut subscriptions = std::mem::take(&mut self.shell.foreign.subscriptions);
        subscriptions.retain_mut(|sub| {
            // Stopping the manager ends announcements. Its handles have their own lifetime.
            sub.stopped |= !sub.manager.alive();

            if sub.stopped && !sub.entries.values().any(Entry::alive) {
                return false;
            }

            sub.update(self, display);
            !sub.stopped || !sub.entries.is_empty()
        });
        self.shell.foreign.subscriptions = subscriptions;
    }
}

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, ext_list::ExtForeignToplevelListV1, _>(1, Data(()));
    display.create_global::<State, wlr_list::ZwlrForeignToplevelManagerV1, _>(3, Data(()));
}

impl GlobalDispatch<ext_list::ExtForeignToplevelListV1, Data<()>> for State {
    fn bind(
        state: &mut Self,
        handle: &DisplayHandle,
        client: &Client,
        new: New<ext_list::ExtForeignToplevelListV1>,
        _: &Data<()>,
        init: &mut DataInit<'_, Self>,
    ) {
        let list = init.init(new, Data(()));
        if state.too_many_foreign_subscriptions(client) {
            list.finished();
            return;
        }
        state.gate_list(client, handle, &List::Ext(list.clone()));
        state.subscribe(Manager::Ext(list));
    }

    fn can_view(client: Client, _: &Data<()>) -> bool {
        crate::capture::policy::offers_list(&client)
            && crate::handlers::session::security_context::unrestricted(&client)
    }
}

impl GlobalDispatch<wlr_list::ZwlrForeignToplevelManagerV1, Data<()>> for State {
    fn bind(
        state: &mut Self,
        handle: &DisplayHandle,
        client: &Client,
        new: New<wlr_list::ZwlrForeignToplevelManagerV1>,
        _: &Data<()>,
        init: &mut DataInit<'_, Self>,
    ) {
        let list = init.init(new, Data(()));
        if state.too_many_foreign_subscriptions(client) {
            list.finished();
            return;
        }

        // The panel lists windows without asking; every other client needs the consent
        // that `ext_foreign_toplevel_list_v1` needs.
        if !crate::handlers::desktop::panel::is_trusted_panel(state, client) {
            state.gate_list(client, handle, &List::Wlr(list.clone()));
        }

        state.subscribe(Manager::Wlr(list));
    }

    fn can_view(client: Client, _: &Data<()>) -> bool {
        crate::capture::policy::offers_list(&client)
            && crate::handlers::session::security_context::unrestricted(&client)
    }
}

mod requests;

#[cfg(feature = "unit-tests")]
mod tests {
    #[stilra_unit::test]
    fn flush_foreign_preserves_dirty_while_locked_and_flushes_on_unlock() {
        let (harness, _peer) = crate::testing::PassHarness::new(false);
        let (display, mut state) = harness.into_parts();
        let dh = display.handle();

        state.session.lock.set_locked(true);
        state.shell.foreign.changed();
        state.flush_foreign(&dh);
        assert!(
            state.shell.foreign.dirty,
            "locked flush_foreign must not drain or stream updates"
        );

        state.session.lock.set_locked(false);
        state.flush_foreign(&dh);
        assert!(!state.shell.foreign.dirty);
    }
}
