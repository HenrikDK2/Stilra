//! GVfs can expose WSD and DNS-SD as links or merge by display name, hiding
//! distinct servers. Query the two fixed local advertisement roots as well.

use std::{collections::HashSet, io, path::Path, sync::atomic::Ordering, thread, time::Duration};

use super::{Entry, Location, Request, listing, local::Local};

const SNAPSHOT: Duration = Duration::from_secs(3);

pub(super) fn list(gio: &Path, request: &Request) -> io::Result<Vec<Entry>> {
    let _stall = stilra_log::StallGuard::start("files-network", "discover", 1000);
    let local = Local::current(request);
    if request.location != Location::root() {
        let mut entries = listing::run(gio, request, &request.location, listing::TIMEOUT)?;
        entries.retain(|entry| !is_local(entry, &local));
        return Ok(entries);
    }

    let browse = |root: &Location| listing::run(gio, request, root, SNAPSHOT);
    let wsdd = Location::parse("wsdd:///")?;
    let dnssd = Location::parse("dns-sd://local/")?;
    thread::scope(|scope| {
        let windows = scope.spawn(|| browse(&wsdd));
        let services = scope.spawn(|| browse(&dnssd));
        let primary = browse(&request.location);
        let additional = [
            windows
                .join()
                .unwrap_or_else(|_| Err(io::Error::other("wsdd discovery worker panicked"))),
            services
                .join()
                .unwrap_or_else(|_| Err(io::Error::other("dns-sd discovery worker panicked"))),
        ];
        if request.stop.load(Ordering::Relaxed) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        merge(primary, additional, &local)
    })
}

fn is_local(entry: &Entry, local: &Local) -> bool {
    entry
        .location
        .smb_host()
        .is_some_and(|host| local.contains(host))
}

pub(super) fn merge(
    primary: io::Result<Vec<Entry>>,
    additional: [io::Result<Vec<Entry>>; 2],
    local: &Local,
) -> io::Result<Vec<Entry>> {
    // An empty successful WSD snapshot can fill on the next refresh.
    let mut entries = match primary {
        Ok(rows) => rows,
        Err(_) if additional.iter().any(Result::is_ok) => Vec::new(),
        Err(error) => return Err(error),
    };
    for rows in additional.into_iter().flatten() {
        entries.extend(
            rows.into_iter()
                .filter(|entry| entry.location.smb_host().is_some()),
        );
    }
    let mut seen = HashSet::new();
    entries.retain(|entry| !is_local(entry, local) && seen.insert(entry.location.uri().to_owned()));
    if entries.len() > listing::MAX_ENTRIES {
        return Err(io::Error::other("The network returned too many entries"));
    }
    entries.sort_by_cached_key(|entry| entry.name.to_lowercase());
    Ok(entries)
}
