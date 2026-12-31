//! External fdinfo collection retains raw counters, identities and coverage failures.

mod client;

use crate::json::{Dict, Value};
use crate::obj;
use client::{Client, assign};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

pub(super) struct Observation {
    pub engines: Dict,
    pub memory: Dict,
    pub coverage: Value,
}

pub(super) fn descriptors(process: &Path) -> (Vec<PathBuf>, bool) {
    let Ok(entries) = fs::read_dir(process.join("fd")) else {
        return (Vec::new(), false);
    };
    let mut paths = Vec::new();
    let mut complete = true;

    for entry in entries {
        match entry {
            Ok(entry) => paths.push(entry.path()),
            Err(_) => complete = false,
        }
    }

    paths.sort_unstable();
    (paths, complete)
}

fn read_client(path: &Path, process: &Path, target: &Path) -> Client {
    let fd = super::read::name_of(path);
    let node = target.to_string_lossy().into_owned();
    let info = process.join("fdinfo").join(&fd);
    let mut client = match fs::read_to_string(info) {
        Ok(text) => Client::parse(fd, node, &text),
        Err(_) => Client::unavailable(fd, node, "fdinfo_unavailable"),
    };

    if fs::read_link(path).map_or(true, |latest| latest != target) {
        client.identified = false;
        client.reasons.push("descriptor_changed_during_read".into());
    }

    client
}

fn collect_clients(process: &Path, paths: &[PathBuf]) -> (Vec<Client>, BTreeSet<String>) {
    let mut clients: Vec<Client> = Vec::new();
    let mut known = BTreeMap::new();
    let mut reasons = BTreeSet::new();

    for path in paths {
        let target = match fs::read_link(path) {
            Ok(target) => target,
            Err(_) => {
                reasons.insert("descriptor_target_unavailable".into());
                continue;
            }
        };

        if !target.starts_with("/dev/dri") {
            continue;
        }

        let client = read_client(path, process, &target);

        if let Some(identity) = client.identity_key() {
            if let Some(&index) = known.get(&identity) {
                let existing: &mut Client = &mut clients[index];
                existing.fds.extend(client.fds);
                existing.nodes.extend(client.nodes);
                continue;
            }

            known.insert(identity, clients.len());
        }

        clients.push(client);
    }

    (clients, reasons)
}

fn maps(clients: &[Client]) -> (Dict, Dict) {
    let mut engines = Dict::new();
    let mut memory = Dict::new();

    for client in clients {
        let Some((device, id)) = client.identity_key() else {
            continue;
        };
        let prefix = format!("{}/{}", device.as_deref().unwrap_or("global"), id);

        for (key, value) in client.engines.iter() {
            assign(&mut engines, format!("{prefix}/{key}"), value.clone());
        }

        for counter in &client.memory {
            assign(
                &mut memory,
                format!("{prefix}/{}", counter.key),
                counter.bytes.into(),
            );
        }
    }

    (engines, memory)
}

pub(super) fn observe(process: &Path, paths: &[PathBuf], inventory_complete: bool) -> Observation {
    let observed_ns = stilra_sys::time::monotonic_ns();
    let (clients, mut reasons) = collect_clients(process, paths);

    if !inventory_complete {
        reasons.insert("fd_inventory_unavailable".into());
    }

    if clients.is_empty() {
        reasons.insert("no_readable_drm_clients".into());
    }

    for client in &clients {
        reasons.extend(client.reasons.iter().cloned());
    }

    let rows: Vec<Value> = clients.iter().flat_map(Client::rows).collect();

    if rows
        .iter()
        .any(|row| row["reason"].s() == "conflicting_counters_or_aliases")
    {
        reasons.insert("conflicting_counter_values".into());
    }

    let available = rows.iter().any(|row| !row["bytes"].is_null());
    let (engines, memory) = maps(&clients);
    let engine = engines.values().any(Value::is_number);
    let status = if !available && !engine {
        "unavailable"
    } else if reasons.is_empty() && available {
        "complete"
    } else {
        "partial"
    };

    let count = clients.iter().filter(|client| client.identified).count();
    Observation {
        engines,
        memory,
        coverage: obj! {
        "status"=>status,
        "memory_status"=>if available{"observed"}else{"unavailable"},
        "engine_status"=>if engine{"observed"}else{"unavailable"},
            "reasons" => reasons.into_iter().collect::<Vec<_>>(),
            "scope" => "device_client",
            "clients" => clients.iter().map(Client::metadata).collect::<Vec<_>>(),
            "client_count" => count,
            "observed_ns" => observed_ns,
            "sample_end_ns" => stilra_sys::time::monotonic_ns(),
            "unique_physical_bytes" => false,
            "memory" => rows,
        },
    }
}

#[cfg(test)]
mod tests;
