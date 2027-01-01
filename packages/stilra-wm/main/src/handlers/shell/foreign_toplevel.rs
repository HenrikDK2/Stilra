use crate::capture::consent::ConsentRequests as _;
use crate::capture::policy::List;
use crate::handlers::panel::flush_panel_icons;
use crate::handlers::*;
use crate::state::Surface;
use crate::user_data::Data;
use std::collections::BTreeMap;
use std::collections::HashSet;
use wayland_protocols::ext::foreign_toplevel_list::v1::server::ext_foreign_toplevel_handle_v1 as ext_handle;
use wayland_protocols::ext::foreign_toplevel_list::v1::server::ext_foreign_toplevel_list_v1 as ext_list;

use wayland_protocols_wlr::foreign_toplevel::v1::server::zwlr_foreign_toplevel_handle_v1 as wlr_handle;
use wayland_protocols_wlr::foreign_toplevel::v1::server::zwlr_foreign_toplevel_manager_v1 as wlr_list;

mod events;
use events::update_entry;
use wm_shell_model::foreign_toplevel::Entry;
use wm_shell_model::foreign_toplevel::ExtHandle;
use wm_shell_model::foreign_toplevel::Handle;
use wm_shell_model::foreign_toplevel::Key;
use wm_shell_model::foreign_toplevel::Manager;
use wm_shell_model::foreign_toplevel::Subscription;
use wm_shell_model::foreign_toplevel::WlrHandle;

fn announce(manager: &Manager, display: &DisplayHandle, key: Key) -> Option<Handle> {
    match manager {
        Manager::Ext(list) => {
            let handle = list
                .client()?
                .create_resource::<ExtHandle, _, State>(display, 1, Data(key))
                .ok()?;
            list.toplevel(&handle);
            handle.identifier(format!("{:08x}{:016x}", key.0, key.1));
            Some(Handle::Ext(handle))
        }
        Manager::Wlr(list) => {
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
fn announces(manager: &Manager, state: &State) -> bool {
    state.consent.policy.lists(&match manager {
        Manager::Ext(list) => List::Ext(list.clone()),
        Manager::Wlr(list) => List::Wlr(list.clone()),
    })
}

fn listed(surface: &Surface) -> bool {
    surface.mapped
        && (surface.window.toplevel.is_some()
            || surface.x.window.is_some() && !surface.x.override_redirect)
}

fn update(subscription: &mut Subscription, state: &State, display: &DisplayHandle) {
    let live: HashSet<Key> = if subscription.entries.is_empty() {
        HashSet::new()
    } else {
        let listed = state.surfaces.iter().filter(|s| listed(s));
        listed.map(|s| (s.id, s.map_generation)).collect()
    };

    subscription.entries.retain(|key, entry| {
        if live.contains(key) {
            return true;
        }

        entry.close();
        false
    });

    // Announce every handle before referencing a parent in this subscription.
    if !subscription.stopped && announces(&subscription.manager, state) {
        for surface in state.surfaces.iter().filter(|s| listed(s)) {
            let key = (surface.id, surface.map_generation);

            if let std::collections::btree_map::Entry::Vacant(slot) =
                subscription.entries.entry(key)
                && let Some(handle) = announce(&subscription.manager, display, key)
            {
                let entry = slot.insert(Entry::new(handle));

                if matches!(subscription.manager, Manager::Ext(_)) {
                    update_entry(entry, surface, state, None);
                }
            }
        }
    }

    for surface in state.surfaces.iter().filter(|s| listed(s)) {
        let parent = surface
            .window
            .parent_id
            .and_then(|id| subscription.entries.range((id, 0)..=(id, u64::MAX)).next())
            .map(|(key, entry)| (*key, entry.wlr().cloned()));
        if let Some(entry) = subscription
            .entries
            .get_mut(&(surface.id, surface.map_generation))
        {
            update_entry(entry, surface, state, parent);
        }
    }
}

/// Most foreign-toplevel list subscriptions one client may hold.
const MAX_SUBSCRIPTIONS_PER_CLIENT: usize = 16;
/// Hard cap across all clients on live or retained subscriptions.
const MAX_TOTAL_SUBSCRIPTIONS: usize = 256;

pub(crate) trait ForeignToplevelState {
    fn flush_foreign(&mut self, display: &DisplayHandle);
}

impl ForeignToplevelState for State {
    fn flush_foreign(&mut self, display: &DisplayHandle) {
        if self.session.lock.locked() {
            return;
        }

        flush_panel_icons(self, display, self.shell.foreign.dirty);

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

            update(sub, self, display);
            !sub.stopped || !sub.entries.is_empty()
        });
        self.shell.foreign.subscriptions = subscriptions;
    }
}

trait ForeignToplevelStateLocal {
    fn too_many_foreign_subscriptions(&mut self, client: &Client) -> bool;

    fn subscribe(&mut self, manager: Manager);
}

impl ForeignToplevelStateLocal for State {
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
            update(&mut subscription, self, &display);
        }
        self.shell.foreign.subscriptions.push(subscription);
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

pub(crate) mod requests;

#[cfg(feature = "unit-tests")]
mod tests {

    use crate::handlers::shell::foreign_toplevel::ForeignToplevelState as _;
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
