//! Completeness of the pending-state marking (`wm_dispatch_base::pending`), read from the
//! sources: every request path reaches `note` and every object's user data is classified
//! as bound to a surface or not. That each surface-bearing type is resolved is tested
//! next to the module (`src/handlers/pending/tests.rs`).

use std::path::Path;

pub(crate) mod scan;
use scan::{normalize, scan, split_top};

/// User data that binds an object to a surface; `bound_surface` resolves each.
const SURFACE_DATA: &[&str] = &[
    "Data<WlSurface>",
    "Data<(WlSurface,Positioner)>",
    "Toplevel",
    "Data<OfToplevel>",
];

/// User data of objects whose requests stage nothing for a surface commit (buffers,
/// pools, selections, capture, seat, output and manager objects). A request that does
/// stage surface state through an argument marks it in its handler (`pending::mark`).
const OTHER_DATA: &[&str] = &[
    "()",
    "Data<()>",
    "Data<(Manager,usize)>",
    "Data<(u32,u64)>",
    "Data<(Shared,Account)>",
    "Data<Arc<Bind>>",
    "Buffer",
    "ControlOffer",
    "CursorData",
    "Data<FrameData>",
    "Image",
    "LeaseRequest",
    "Data<Mutex<DragOffer>>",
    "Data<Mutex<IconDraft>>",
    "Data<Mutex<Params>>",
    "Data<Mutex<Pending>>",
    "Data<Mutex<Pool>>",
    "Data<Mutex<Positioner>>",
    "Data<Mutex<Source>>",
    "Data<Mutex<TokenRequest>>",
    "Data<Mutex<Vec<String>>>",
    "Offer",
    "OutputGlobal",
    "Data<Option<Arc<Timeline>>>",
    "Data<Option<WlPointer>>",
    "Planes",
    "PoolData",
    "Data<RegionData>",
    "Session",
    "SessionData",
    "Sessions",
    "Data<ShareSource>",
    "Snapshot",
    "SolidPixel",
    "Data<Source>",
    "SourceMimes",
    "Data<String>",
    "Data<SyncDevice>",
    "Data<WlDataSource>",
    "Data<WlOutput>",
    "Data<WpDrmLeaseDeviceV1>",
    "Data<u32>",
];

/// User data declared outside `handlers/` that stays unwrapped because a lower crate
/// reads it: these impls stay with `State` in `wm-state`.
const READ_FROM_BELOW: &[&str] = &["Buffer", "Image", "SolidPixel"];

/// A request handler in the source: interface, user data, and the text up to the next
/// handler (the hand-written `Dispatch` body).
struct Handler {
    file: String,
    interface: String,
    data: String,
    body: String,
    manual: bool,
}

/// `data::<D>()` of a type no handler declares compiles and returns `None`, so a lookup
/// left behind by a change of user data would fail silently.
#[stilra_unit::test]
fn every_user_data_lookup_names_declared_data() {
    // Each crate has its own `Data`, so the same spelling in another crate is another type.
    let declared: std::collections::BTreeSet<(String, String)> = handlers()
        .into_iter()
        .map(|handler| (crate_of(&handler.file).to_owned(), handler.data))
        .collect();
    let mut errors = Vec::new();
    let mut lookups = 0;

    // Every compositor crate beside main is scanned, so moved lookups stay covered.
    for (file, text) in sources("src")
        .into_iter()
        .chain(sibling_sources().iter().flat_map(|dir| sources(dir)))
    {
        // Test sources look up client proxies too.
        if file.contains("/tests") || file.contains("test_client") {
            continue;
        }

        for (at, _) in text.match_indices("data::<") {
            if text[..at].ends_with("get_") {
                continue;
            }

            lookups += 1;
            let written = split_top(&text[at + "data::<".len()..]).0;
            let data = normalize(&written);
            let owner = wrapper_owner(&file, &text, written.trim());

            let found = declared.iter().any(|(krate, other)| {
                *other == data && (!data.starts_with("Data<") || *krate == owner)
            });

            if !found {
                errors.push(format!(
                    "{file}: no handler in `{owner}` declares user data `{data}`"
                ));
            }
        }

        if file.contains("/handlers/") && text.contains("object.data()") {
            errors.push(format!("{file}: name the type of a user data lookup"));
        }
    }

    assert!(lookups > 100, "found only {lookups} lookups");
    assert!(errors.is_empty(), "{}", errors.join("\n"));
}

/// The directory of the compositor crate a source file belongs to. Read below the component
/// directory: a checkout under some `src` directory must not change the answer.
fn crate_of(file: &str) -> &str {
    // Paths are `<component>/main/<dir>` with `<dir>` being `src/..` or `../<crate>/src/..`.
    let own = env!("CARGO_MANIFEST_DIR");
    let below = file
        .strip_prefix(own)
        .unwrap_or(file)
        .trim_start_matches('/');

    match below.strip_prefix("../") {
        Some(sibling) => sibling.split('/').next().unwrap_or(sibling),
        None => "main",
    }
}

/// The directory of the crate whose `Data` a lookup written as `written` names: the one its path or
/// the file's import names, otherwise the file's own.
fn wrapper_owner(file: &str, text: &str, written: &str) -> String {
    let imported = text.lines().find_map(|line| {
        let path = line.trim().strip_prefix("use wm_")?;
        let (krate, items) = path.split_once("::")?;
        let named = items
            .split(|c: char| !c.is_alphanumeric() && c != '_')
            .any(|word| word == "Data");

        named.then_some(krate)
    });
    let path = written
        .strip_prefix("wm_")
        .and_then(|path| path.split_once("::"))
        .map(|(krate, _)| krate);

    match path.or_else(|| imported.filter(|_| written.starts_with("Data"))) {
        Some(krate) => krate.replace('_', "-"),
        None => crate_of(file).to_owned(),
    }
}

/// The handlers move above `State`'s crate, where an impl is legal only with user data
/// of their own crate: declared next to them, or wrapped in [`Data`].
#[stilra_unit::test]
fn state_impls_carry_local_user_data() {
    let mut found = sources("src/handlers");
    found.extend(sources("../dispatch-base/src"));
    found.extend(sources("../capture-proto/src"));
    found.extend(sources("../shell-proto/src"));
    found.extend(sources("../input-ops/src"));
    found.extend(sources("../lifecycle/src"));
    found.extend(sources("../xwayland-ops/src"));

    found.extend(sources("../dnd/src"));
    found.extend(sources("../surface-proto/src"));
    found.extend(sources("../selection/src"));
    found.extend(sources("../proto-base/src"));
    let sources = found;
    let local: std::collections::BTreeSet<&str> = sources
        .iter()
        .flat_map(|(_, text)| {
            text.lines().filter_map(|line| {
                let words = line.split_whitespace();
                let mut words = words.skip_while(|word| !matches!(*word, "struct" | "enum"));
                words.nth(1)?.split(['<', '(', '{', ';']).next()
            })
        })
        .collect();
    let mut errors = Vec::new();
    let mut checked = 0;

    let mut check = |file: &str, data: &str| {
        checked += 1;

        if !data.starts_with("Data<") && !local.contains(data) && !READ_FROM_BELOW.contains(&data) {
            errors.push(format!("{file}: wrap user data `{data}` in `Data`"));
        }
    };

    for (file, text) in &sources {
        for (at, _) in text.match_indices("Dispatch<") {
            let start = text[..at].rfind("impl ");

            if !start.is_some_and(|start| at - start <= "impl ::wayland_server::Global".len()) {
                continue;
            }

            let (_, rest) = split_top(&text[at + "Dispatch<".len()..]);
            let (data, rest) = split_top(rest.trim_start().trim_start_matches(','));
            let target = rest.trim_start_matches(['>', ' ', '\n']);

            if target.starts_with("for State") || target.starts_with("for crate::state::State") {
                check(file, &normalize(&data));
            }
        }
    }

    for handler in handlers().iter().filter(|handler| !handler.manual) {
        check(&handler.file, &handler.data);
    }

    assert!(checked > 150, "found only {checked} impls");
    assert!(errors.is_empty(), "{}", errors.join("\n"));
}

#[stilra_unit::test]
fn every_request_path_classifies_its_surface() {
    let handlers = handlers();
    assert!(
        handlers.len() > 100,
        "found only {} handlers",
        handlers.len()
    );

    let mut errors = Vec::new();

    for handler in &handlers {
        let bound = SURFACE_DATA.contains(&handler.data.as_str());

        if !bound && !OTHER_DATA.contains(&handler.data.as_str()) {
            errors.push(format!(
                "{}: {} has user data `{}`: add it to SURFACE_DATA (and resolve it in \
                 `bound_surface`) when the object is bound to a surface, else to OTHER_DATA",
                handler.file, handler.interface, handler.data
            ));
        }

        if handler.manual && bound && !handler.body.contains("pending::note(") {
            errors.push(format!(
                "{}: Dispatch<{}> must call `crate::handlers::pending::note` first",
                handler.file, handler.interface
            ));
        }
    }

    assert!(errors.is_empty(), "{}", errors.join("\n"));
}

fn handlers() -> Vec<Handler> {
    let mut found = Vec::new();

    // wm-state dispatches the `wl_buffer` data read below it, wm-capture-ops consent answers,
    // wm-dispatch-base the sandbox and output globals, wm-capture-proto the capture protocols, wm-shell-proto the shell protocols, wm-dnd drag and drop, wm-surface-proto the surface protocols, wm-proto-base small protocols.
    for (file, text) in sources("src/handlers")
        .into_iter()
        .chain(sources("../state/src"))
        .chain(sources("../capture-ops/src"))
        .chain(sources("../dispatch-base/src"))
        .chain(sources("../capture-proto/src"))
        .chain(sources("../shell-proto/src"))
        .chain(sources("../input-ops/src"))
        .chain(sources("../lifecycle/src"))
        .chain(sources("../xwayland-ops/src"))
        .chain(sources("../dnd/src"))
        .chain(sources("../surface-proto/src"))
        .chain(sources("../selection/src"))
        .chain(sources("../proto-base/src"))
    {
        scan(&file, &text, &mut found);
    }

    found
}

/// The `src` directory of every other crate of the compositor's component.
fn sibling_sources() -> Vec<String> {
    let component = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let found: Vec<String> = std::fs::read_dir(component)
        .unwrap()
        .map(|entry| entry.unwrap())
        // The portal programs are Wayland clients with user data of their own.
        .filter(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            name != "main" && !name.starts_with("portal") && entry.path().join("src").is_dir()
        })
        .map(|entry| format!("../{}/src", entry.file_name().to_string_lossy()))
        .collect();
    assert!(found.len() > 40, "found only {} crates", found.len());

    found
}

/// Every `.rs` file under `dir` of the crate.
fn sources(dir: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let mut dirs = vec![Path::new(env!("CARGO_MANIFEST_DIR")).join(dir)];

    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();

            if path.is_dir() {
                dirs.push(path);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                let text = std::fs::read_to_string(&path).unwrap();
                found.push((path.display().to_string(), text));
            }
        }
    }

    found
}

#[stilra_unit::test]
fn scan_counts_tracked_requests_once_at_the_call_site() {
    let source = "
        requests!($($tokens)*, on_destroy = note_resource_loss);
        manager_requests!(Manager, Ext);
        tracked_requests!(xdg_toplevel::XdgToplevel, Toplevel, |s, obj, req, data, init| {});
    ";
    let mut found = Vec::new();
    scan("fixture.rs", source, &mut found);

    assert_eq!(found.len(), 1);
    assert_eq!(found[0].interface, "xdg_toplevel::XdgToplevel");
    assert_eq!(found[0].data, "Toplevel");
}
