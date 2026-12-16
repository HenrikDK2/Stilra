//! Third-party tray identities, ordering and config writeback.

use std::path::Path;

use crate::{
    Content, State,
    config::{self, Config},
};

use stilra_tray::{Item, ItemId, Status, Tray};

#[derive(Clone)]
pub(crate) enum Edit {
    Hide(String),
    Show(String),
    Move { source: ItemId, target: ItemId },
}

/// Prefer the protocol's session-stable ID. Some items provide only an icon name.
pub(super) fn preference_id(item: &Item) -> Option<&str> {
    [&item.id, &item.icon.name]
        .into_iter()
        .map(String::as_str)
        .find(|id| {
            !id.is_empty()
                && !id.starts_with(':')
                && !id.contains(|c: char| {
                    c.is_whitespace() || c.is_control() || "#{}\"\\".contains(c)
                })
        })
}

pub(super) fn visible_items<'a>(
    tray: Option<&'a Tray>,
    config: &'a Config,
) -> impl Iterator<Item = &'a Item> {
    let active = move || {
        tray.into_iter().flat_map(Tray::items).filter(move |item| {
            item.status != Status::Passive
                && (config.tray_hidden.is_empty()
                    || preference_id(item)
                        .is_none_or(|id| !config.tray_hidden.iter().any(|key| key == id)))
        })
    };

    let order = &config.tray_order;
    let prioritized = order
        .iter()
        .enumerate()
        .filter(|(index, id)| !order[..*index].contains(id))
        .flat_map(move |(_, id)| {
            active().filter(move |item| preference_id(item) == Some(id.as_str()))
        });
    let unmatched = active().filter(move |item| {
        order.is_empty() || preference_id(item).is_none_or(|id| !order.iter().any(|key| key == id))
    });

    prioritized.chain(unmatched)
}

impl State {
    pub(crate) fn edit_tray(&mut self, content: &mut Content, path: Option<&Path>, edit: Edit) {
        let Some(path) = path else { return };
        let mut current = config::load(Some(path));

        let (key, ids) = match edit {
            Edit::Hide(id) => {
                if current.tray_hidden.contains(&id) {
                    return;
                }

                current.tray_hidden.push(id);
                ("tray-hidden", current.tray_hidden)
            }
            Edit::Show(id) => {
                current.tray_hidden.retain(|key| key != &id);
                ("tray-hidden", current.tray_hidden)
            }
            Edit::Move { source, target } => {
                let order = moved_order(content.services.tray.as_ref(), &current, source, target);
                let Some(order) = order else {
                    return;
                };

                ("tray-order", order)
            }
        };

        let value = format!("\"{}\"", ids.join(" "));

        match stilra_config::edit_file(path, "panel", &[(key, value)]) {
            Ok(_) => {
                self.apply_config(content, config::load(Some(path)));
                self.sync_tray(content);
            }
            Err(error) => stilra_log::warn!("config", "panel: tray preferences: {error}"),
        }
    }
}

fn moved_order(
    tray: Option<&Tray>,
    current: &Config,
    source: ItemId,
    target: ItemId,
) -> Option<Vec<String>> {
    let mut ids = Vec::new();
    let mut from = None;
    let mut to = None;

    for item in visible_items(tray, current) {
        let Some(id) = preference_id(item) else {
            continue;
        };

        // perf-ok: small bounded `ids`; linear scan beats building an index
        let index = ids.iter().position(|key| *key == id).unwrap_or_else(|| {
            ids.push(id);
            ids.len() - 1
        });

        if item.handle == source {
            from = Some(index);
        }

        if item.handle == target {
            to = Some(index);
        }
    }

    let (from, to) = (from?, to?);

    if from == to {
        return None;
    }

    let prioritized = ids
        .iter()
        .take_while(|id| current.tray_order.iter().any(|key| key == **id))
        .count();
    ids.truncate(prioritized.max(from.max(to) + 1));
    let id = ids.remove(from);
    ids.insert(to, id);

    // Replace slots for movable IDs while keeping hidden and offline priority slots.
    let mut remaining = ids.iter();
    let mut order = Vec::new();

    for (index, id) in current.tray_order.iter().enumerate() {
        // perf-ok: small bounded `ids`; linear scan beats building an index
        if ids.contains(&id.as_str()) {
            if !current.tray_order[..index].contains(id)
                && let Some(next) = remaining.next()
            {
                order.push((*next).to_owned());
            }
        } else {
            order.push(id.clone());
        }
    }

    order.extend(remaining.map(|id| (*id).to_owned()));

    Some(order)
}
