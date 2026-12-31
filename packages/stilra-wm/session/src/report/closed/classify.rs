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

fn is_safe_op(op: &str) -> bool {
    (1..=32).contains(&op.len())
        && op
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.' | b':'))
}

/// Project flight-recorder entries through the closed vocabulary and a 16 KiB cap.
pub(in crate::report) fn flight_tail() -> String {
    stilra_log::flight::format_projected_tail(16 * 1024, |entry| {
        entry.category = CATEGORIES
            .get(entry.category.as_str())
            .copied()
            .unwrap_or(REDACTED)
            .into();
        if !is_safe_op(&entry.op) {
            entry.op = REDACTED.into();
        }

        if !entry.detail.is_empty() {
            entry.detail = MESSAGES
                .get(entry.detail.as_str())
                .copied()
                .unwrap_or(REDACTED)
                .into();
        }
    })
}
