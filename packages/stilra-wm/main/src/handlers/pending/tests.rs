//! Completeness of the pending-state marking (`handlers/pending.rs`): every request
//! path reaches `note`, every object's user data is classified as bound to a surface
//! or not, and every wl_surface request except `frame` and `commit` marks.

use super::*;
use crate::handlers::shell::{positioner::Positioner, toplevel::Toplevel};
use std::{os::unix::net::UnixStream, path::Path, sync::Arc};
use wayland_server::protocol::wl_callback::WlCallback;

/// User data that binds an object to a surface; `bound_surface` resolves each.
const SURFACE_DATA: &[&str] = &[
    "Data<WlSurface>",
    "Data<(WlSurface,Positioner)>",
    "Toplevel",
    "Data<XdgToplevel>",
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
    "Data<Bind>",
    "Buffer",
    "ControlOffer",
    "CursorData",
    "FrameData",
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
/// reads it: these impls stay with `State` when the handlers move up.
const READ_FROM_BELOW: &[&str] = &["Buffer", "Image", "SolidPixel", "FrameData"];

/// A request handler in the source: interface, user data, and the text up to the next
/// handler (the hand-written `Dispatch` body).
struct Handler {
    file: String,
    interface: String,
    data: String,
    body: String,
    manual: bool,
}

#[stilra_unit::test]
fn wl_surface_requests_mark_except_frame_and_commit() {
    let interface = <WlSurface as Resource>::interface();

    for (opcode, request) in interface.requests.iter().enumerate() {
        let clean = matches!(request.name, "frame" | "commit");

        assert_eq!(
            buffers(opcode as u16),
            !clean,
            "wl_surface.{} must {}mark pending state",
            request.name,
            if clean { "not " } else { "" }
        );
    }
}

/// Each user data type that binds a surface must name it: an unrecognised one lets the
/// callback-only fast path drop what the object's requests staged.
#[stilra_unit::test]
fn every_surface_bearing_type_is_recognised() {
    let (harness, _ordinary) = crate::testing::PassHarness::new(false);
    let (display, _state) = harness.into_parts();
    let mut handle = display.handle();
    let (server, _peer) = UnixStream::pair().unwrap();
    let client = handle
        .insert_client(server, Arc::new(crate::spawn::PortalPeer))
        .unwrap();
    let surface = client
        .create_resource::<WlSurface, _, State>(&handle, 6, Data(()))
        .unwrap();
    let toplevel = client
        .create_resource::<XdgToplevel, _, State>(&handle, 6, Toplevel::new(surface.clone()))
        .unwrap();
    let other = client
        .create_resource::<WlCallback, _, State>(&handle, 1, Data(()))
        .unwrap();
    let bound = Some(surface.clone());

    // wl_surface itself, by its interface.
    assert_eq!(
        target(&surface, &Data(()), wl_surface::REQ_ATTACH_OPCODE),
        bound
    );
    assert_eq!(
        target(&other, &Data(surface.clone()), 0),
        bound,
        "WlSurface data"
    );
    let popup = Data((surface.clone(), Positioner::default()));
    assert_eq!(target(&other, &popup, 0), bound, "(WlSurface, Positioner)");
    let role = Toplevel::new(surface);
    assert_eq!(target(&toplevel, &role, 0), bound, "Toplevel data");
    assert_eq!(
        target(&other, &Data(toplevel), 0),
        bound,
        "XdgToplevel data"
    );
    assert_eq!(target(&other, &Data(()), 0), None);
}

/// `data::<D>()` of a type no handler declares compiles and returns `None`, so a lookup
/// left behind by a change of user data would fail silently.
#[stilra_unit::test]
fn every_user_data_lookup_names_declared_data() {
    let declared: std::collections::BTreeSet<String> =
        handlers().into_iter().map(|handler| handler.data).collect();
    let mut errors = Vec::new();
    let mut lookups = 0;

    // wm-capture reads user data of State's objects too.
    for (file, text) in sources("src").into_iter().chain(sources("../capture/src")) {
        // Test sources look up client proxies too.
        if file.contains("/tests") || file.contains("test_client") {
            continue;
        }

        for (at, _) in text.match_indices("data::<") {
            if text[..at].ends_with("get_") {
                continue;
            }

            lookups += 1;
            let data = normalize(&split_top(&text[at + "data::<".len()..]).0);

            if !declared.contains(&data) {
                errors.push(format!("{file}: no handler declares user data `{data}`"));
            }
        }

        if file.contains("/handlers/") && text.contains("object.data()") {
            errors.push(format!("{file}: name the type of a user data lookup"));
        }
    }

    assert!(lookups > 100, "found only {lookups} lookups");
    assert!(errors.is_empty(), "{}", errors.join("\n"));
}

/// The handlers move above `State`'s crate, where an impl is legal only with user data
/// of their own crate: declared next to them, or wrapped in [`Data`].
#[stilra_unit::test]
fn state_impls_carry_local_user_data() {
    let sources = sources("src/handlers");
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

    for (file, text) in sources("src/handlers") {
        scan(&file, &text, &mut found);
    }

    found
}

/// Every `.rs` file under `dir` of the crate, but this one.
fn sources(dir: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let mut dirs = vec![Path::new(env!("CARGO_MANIFEST_DIR")).join(dir)];

    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();

            if path.is_dir() {
                dirs.push(path);
            } else if path.extension().is_some_and(|ext| ext == "rs")
                && !path.ends_with("pending/tests.rs")
            {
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

fn scan(file: &str, text: &str, found: &mut Vec<Handler>) {
    for (at, _) in text.match_indices("requests!(") {
        // `manager_requests!` and similar wrap a hand-written `Dispatch`, scanned below.
        let prefix = &text[..at];
        let before_macro = prefix.strip_suffix("tracked_").unwrap_or(prefix);
        if before_macro.ends_with(|c: char| c.is_alphanumeric() || c == '_') {
            continue;
        }

        let args = &text[at + "requests!(".len()..];
        let (interface, rest) = split_top(args);

        // Skip the shorthand and tracked wrappers forwarding their arguments.
        if interface == "$interface" || interface.starts_with("$(") {
            continue;
        }

        let data = if rest.trim_start().starts_with(')') {
            "Data<()>".to_owned()
        } else {
            split_top(rest.trim_start().trim_start_matches(',')).0
        };

        if data.starts_with('$') {
            continue;
        }

        found.push(handler(file, interface, data, "", false));
    }

    for (at, _) in text.match_indices("impl Dispatch<") {
        let args = &text[at + "impl Dispatch<".len()..];
        let (interface, rest) = split_top(args);
        let (data, _) = split_top(rest.trim_start().trim_start_matches(','));
        let end = text[at + 1..]
            .find("\nimpl ")
            .map_or(text.len(), |n| at + 1 + n);
        found.push(handler(file, interface, data, &text[at..end], true));
    }
}

fn handler(file: &str, interface: String, data: String, body: &str, manual: bool) -> Handler {
    Handler {
        file: file.to_owned(),
        interface,
        data: normalize(&data),
        body: body.to_owned(),
        manual,
    }
}

/// The argument up to the first top-level `,`, `>` or `)`, and the rest from there.
fn split_top(text: &str) -> (String, &str) {
    let mut depth = 0_i32;

    for (i, c) in text.char_indices() {
        match c {
            '(' | '<' | '[' => depth += 1,
            ')' | '>' | ']' if depth > 0 => depth -= 1,
            ',' | '>' | ')' if depth == 0 => return (text[..i].trim().to_owned(), &text[i..]),
            _ => {}
        }
    }

    (text.trim().to_owned(), "")
}

/// Drops whitespace and lowercase module paths: `wl_surface::WlSurface` → `WlSurface`.
fn normalize(data: &str) -> String {
    let compact: String = data.chars().filter(|c| !c.is_whitespace()).collect();
    let separator = |c: char| !(c.is_alphanumeric() || c == '_' || c == ':');
    let mut out = String::new();

    for segment in compact.split_inclusive(separator) {
        let (word, tail) = segment.split_at(segment.find(separator).unwrap_or(segment.len()));
        out.push_str(word.rsplit("::").next().unwrap_or(word));
        out.push_str(tail);
    }

    out
}
