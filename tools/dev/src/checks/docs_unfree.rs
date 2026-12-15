//! Keep the documented unfree allow-list equal to the flake's own list.

use crate::common::repo;
use std::collections::BTreeSet;

const FLAKE: &str = "flake.nix";
const GUIDE: &str = "docs/usage/nix.md";

/// Quoted names in the first list after `allowUnfreePredicate`.
fn names(text: &str) -> Option<BTreeSet<String>> {
    let rest = &text[text.find("allowUnfreePredicate")?..];
    let start = rest.find('[')? + 1;
    let list = &rest[start..start + rest[start..].find(']')?];
    let names: BTreeSet<String> = list
        .split('"')
        .skip(1)
        .step_by(2)
        .map(str::to_owned)
        .collect();
    (!names.is_empty()).then_some(names)
}

fn compare(flake: &str, guide: &str) -> Option<String> {
    let Some(expected) = names(flake) else {
        return Some(format!("{FLAKE}: no allowUnfreePredicate list found"));
    };
    let Some(documented) = names(guide) else {
        return Some(format!("{GUIDE}: no allowUnfreePredicate example found"));
    };
    let missing: Vec<_> = expected.difference(&documented).cloned().collect();
    let extra: Vec<_> = documented.difference(&expected).cloned().collect();
    (!missing.is_empty() || !extra.is_empty()).then(|| {
        format!(
            "{GUIDE}: unfree allow-list differs from {FLAKE}; missing {missing:?}, extra {extra:?}"
        )
    })
}

/// Repositories without both files have nothing to compare.
pub fn problems() -> Vec<String> {
    let read = |path| std::fs::read_to_string(repo::root().join(path));
    match (read(FLAKE), read(GUIDE)) {
        (Ok(flake), Ok(guide)) => compare(&flake, &guide).into_iter().collect(),
        (Err(error), _) | (_, Err(error)) if error.kind() == std::io::ErrorKind::NotFound => {
            Vec::new()
        }
        (Err(error), _) => vec![format!("{FLAKE}: {error}")],
        (_, Err(error)) => vec![format!("{GUIDE}: {error}")],
    }
}

#[cfg(test)]
mod tests {
    use super::compare;

    const FLAKE: &str = "allowUnfreePredicate = pkg: elem (getName pkg) [\n \"a\" \"b\"\n];";

    #[test]
    fn equal_lists_in_any_order_pass() {
        assert_eq!(
            compare(FLAKE, "allowUnfreePredicate = p: [ \"b\" \"a\" ];"),
            None
        );
    }

    #[test]
    fn missing_and_extra_names_are_reported() {
        let problem = compare(FLAKE, "allowUnfreePredicate = p: [ \"a\" \"c\" ];").unwrap();
        assert!(
            problem.contains("missing [\"b\"], extra [\"c\"]"),
            "{problem}"
        );
    }

    #[test]
    fn absent_lists_are_reported() {
        assert!(compare("", FLAKE).unwrap().starts_with("flake.nix"));
        assert!(
            compare(FLAKE, "no example")
                .unwrap()
                .starts_with("docs/usage/nix.md")
        );
    }
}
