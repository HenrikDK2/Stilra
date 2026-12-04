//! Validation of D-Bus member, interface, and bus names.

use crate::MAX_NAME_LENGTH;

/// Rules for one dot-separated component of a D-Bus name.
#[derive(Clone, Copy)]
struct ComponentRules {
    /// Unique bus names (`:1.42`) permit components that start with a digit.
    allow_digit_start: bool,
    /// Bus names permit `-`; interface and member names do not.
    allow_dash: bool,
}

const MEMBER_RULES: ComponentRules = ComponentRules {
    allow_digit_start: false,
    allow_dash: false,
};

const UNIQUE_NAME_PREFIX: char = ':';
const COMPONENT_SEPARATOR: char = '.';

// D-Bus identifiers use ASCII. Unique bus names permit numeric components,
// while well-known names and interface names require a nonnumeric first byte.
fn component(text: &str, rules: ComponentRules) -> bool {
    let Some(&first) = text.as_bytes().first() else {
        return false;
    };

    if !rules.allow_digit_start && first.is_ascii_digit() {
        return false;
    }

    text.bytes().all(|byte| {
        byte.is_ascii_alphanumeric() || byte == b'_' || (rules.allow_dash && byte == b'-')
    })
}

pub(crate) fn member(text: &str) -> bool {
    text.len() <= MAX_NAME_LENGTH && component(text, MEMBER_RULES)
}

/// Interface and error names: two or more member-like components.
pub(crate) fn interface(text: &str) -> bool {
    text.len() <= MAX_NAME_LENGTH
        && text.contains(COMPONENT_SEPARATOR)
        && text
            .split(COMPONENT_SEPARATOR)
            .all(|part| component(part, MEMBER_RULES))
}

/// Unique (`:1.42`) or well-known (`org.example.Name`) bus names.
pub(crate) fn bus(text: &str) -> bool {
    let unique = text.starts_with(UNIQUE_NAME_PREFIX);
    let rules = ComponentRules {
        allow_digit_start: unique,
        allow_dash: true,
    };

    text.len() <= MAX_NAME_LENGTH
        && text.contains(COMPONENT_SEPARATOR)
        && text
            .strip_prefix(UNIQUE_NAME_PREFIX)
            .unwrap_or(text)
            .split(COMPONENT_SEPARATOR)
            .all(|part| component(part, rules))
}
