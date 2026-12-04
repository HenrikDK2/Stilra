// D-Bus identifiers use ASCII. Unique bus names permit numeric components,
// while well-known names and interface names require a nonnumeric first byte.
fn component(text: &str, allow_digit_start: bool, allow_dash: bool) -> bool {
    !text.is_empty()
        && (allow_digit_start || !text.as_bytes()[0].is_ascii_digit())
        && text.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || byte == b'_' || (allow_dash && byte == b'-')
        })
}

pub(crate) fn member(text: &str) -> bool {
    text.len() <= 255 && component(text, false, false)
}

pub(crate) fn interface(text: &str) -> bool {
    text.len() <= 255
        && text.contains('.')
        && text.split('.').all(|part| component(part, false, false))
}

pub(crate) fn bus(text: &str) -> bool {
    let unique = text.starts_with(':');
    text.len() <= 255
        && text.contains('.')
        && text
            .strip_prefix(':')
            .unwrap_or(text)
            .split('.')
            .all(|part| component(part, unique, true))
}
