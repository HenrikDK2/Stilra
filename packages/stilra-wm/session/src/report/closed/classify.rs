//! Classify interpolated records without copying their free text into reports.
use super::{CATEGORIES, COMPONENTS, MESSAGES, REDACTED, SHM_ERRORS, field};
use std::fmt::Write as _;

pub(super) fn event(head: &str, message: &str, out: &mut String) -> &'static str {
    if field(head, "component", &COMPONENTS) == Some("wm") {
        match field(head, "category", &CATEGORIES) {
            Some("surface") if head.ends_with(" namespace=\"panel\"") => match message {
                "first commit" => return "panel first commit",
                "first map" => return "panel first map",
                _ => (),
            },
            Some(category @ ("shm" | "protocol")) => {
                const ROLE_ERROR: &str = "surface already has a role";
                if category == "protocol" && message == ROLE_ERROR {
                    return ROLE_ERROR;
                }
                if let Some(error) = SHM_ERRORS.get(message) {
                    return error;
                }
                if category == "shm"
                    && let Some(step) = import_step(message)
                {
                    let _ = write!(out, " step={step}");
                    return "shm import failed";
                }
            }
            _ => (),
        }
    }
    MESSAGES.get(message).copied().unwrap_or(REDACTED)
}

/// Match diagnostics::disconnected in full before writing any fields. A changed
/// client debug format or extra fields fall back to collective redaction.
pub(super) fn disconnect(head: &str, out: &mut String) -> Option<()> {
    let fields = head
        .splitn(5, ' ')
        .nth(4)?
        .strip_prefix("component=wm category=")?;
    let (category, client) = fields.split_once(" client=InnerClientId { id: ")?;
    let (id, rest) = client.split_once(", serial: ")?;
    let (serial, rest) = rest.split_once(" } ")?;
    id.parse::<u64>().ok()?;
    serial.parse::<u64>().ok()?;
    let (interface, rest) = match category {
        "protocol" => {
            let (name, rest) = rest.strip_prefix("interface=")?.split_once(' ')?;
            let known = [
                r#""wl_surface""#,
                r#""wl_subcompositor""#,
                r#""wl_shm""#,
                r#""wl_shm_pool""#,
                r#""xdg_toplevel_icon_v1""#,
            ];
            (
                Some(known.into_iter().find(|&s| s == name).unwrap_or(REDACTED)),
                rest,
            )
        }
        "shm" => (None, rest),
        _ => return None,
    };
    let (object, code) = rest.strip_prefix("object=")?.split_once(" code=")?;
    let object = object.parse::<u32>().ok()?;
    let code = code.parse::<u32>().ok()?;

    let _ = write!(out, " client={REDACTED}");
    if let Some(name) = interface {
        let _ = write!(out, " interface={name}");
    }
    let _ = write!(out, " object={object} code={code}");
    Some(())
}

/// Match the WM's CPU fallback record. Only names from shm_route::Step survive.
fn import_step(message: &str) -> Option<&'static str> {
    let (step, rest) = message
        .strip_prefix("shm import failed: step ")?
        .split_once(" errno ")?;
    let (errno, rest) = rest.split_once(" (")?;
    let (dimensions, bytes) = rest
        .strip_suffix(" bytes): copies on the CPU")?
        .split_once(", ")?;
    let (width, height) = dimensions.split_once('x')?;
    errno.parse::<i32>().ok()?;
    width.parse::<u32>().ok()?;
    height.parse::<u32>().ok()?;
    bytes.parse::<u64>().ok()?;
    [
        "none",
        "populated",
        "cachestat",
        "reopen",
        "udmabuf-create",
        "vk-caps",
        "image-create",
        "fd-props",
        "memory-type",
        "allocate",
        "bind",
        "copy-route",
        "layout",
        "pool-kind",
        "shrink-seal",
        "write-seal",
        "pool-size",
    ]
    .into_iter()
    .find(|&name| name == step)
}
