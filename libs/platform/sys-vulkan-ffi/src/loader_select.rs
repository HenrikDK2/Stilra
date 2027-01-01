//! Which ICD the compositor loads directly, and which user loader settings forbid that.

use std::fs;
use std::path::{Path, PathBuf};

/// Loader variables that choose drivers by themselves: the regular enumeration must honour them.
pub const OVERRIDES: [&str; 6] = [
    "VK_DRIVER_FILES",
    "VK_ICD_FILENAMES",
    "VK_ADD_DRIVER_FILES",
    "VK_LOADER_DRIVERS_SELECT",
    "VK_LOADER_DRIVER_ID_FILTER",
    "VK_LOADER_SETTINGS_PATH",
];

/// Loader override that stops direct loading of `manifest`, if any. `VK_LOADER_DRIVERS_DISABLE`
/// only removes drivers, so it blocks direct loading only when it names this manifest: the
/// user's choice wins when more restrictive, and never keeps foreign drivers mapped otherwise.
pub fn blocked(env: impl Fn(&str) -> Option<String>, manifest: &str) -> Option<String> {
    if let Some(key) = OVERRIDES.iter().find(|key| env(key).is_some()) {
        return Some(format!("{key} is set"));
    }

    let disable = env("VK_LOADER_DRIVERS_DISABLE")?;

    disable
        .split(',')
        .map(str::trim)
        .any(|pattern| pattern == "~all~" || glob(pattern, manifest))
        .then(|| format!("VK_LOADER_DRIVERS_DISABLE={disable} names {manifest}"))
}

/// `*` matches any run of characters, everything else matches itself.
fn glob(pattern: &str, text: &str) -> bool {
    let mut parts = pattern.split('*');
    let first = parts.next().unwrap_or_default();
    let Some(last) = parts.next_back() else {
        return first == text;
    };
    let Some(mut rest) = text.strip_prefix(first).and_then(|s| s.strip_suffix(last)) else {
        return false;
    };

    for segment in parts {
        let Some(pos) = rest.find(segment) else {
            return false;
        };
        rest = &rest[pos + segment.len()..];
    }

    true
}

/// Manifest file name and library path of the first plain ICD manifest for `driver`. Unusual
/// manifests (including escaped paths) are left to the system Vulkan loader.
pub fn find(directories: &[&Path], driver: &str) -> Option<(String, PathBuf)> {
    for directory in directories {
        for suffix in [".x86_64.json", ".json"] {
            let name = format!("{driver}_icd{suffix}");
            let Ok(json) = fs::read_to_string(directory.join(&name)) else {
                continue;
            };

            let library = json.split_once(r#""library_path""#)?.1.trim_start();
            let library = library.strip_prefix(':')?.trim_start().strip_prefix('"')?;
            let (path, _) = library.split_once('"')?;

            if path.is_empty() || path.contains('\\') || path.chars().any(char::is_control) {
                return None;
            }

            let path = if path.contains('/') {
                directory.join(path)
            } else {
                PathBuf::from(path)
            };

            return Some((name, path));
        }
    }

    None
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::*;

    fn env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        |key| {
            pairs
                .iter()
                .find(|(name, _)| *name == key)
                .map(|(_, value)| (*value).into())
        }
    }

    #[test]
    fn unrelated_disable_list_does_not_block_direct_loading() {
        let set = [("VK_LOADER_DRIVERS_DISABLE", "*lvp*,intel_hasvk_icd.json")];

        assert_eq!(blocked(env(&set), "radeon_icd.x86_64.json"), None);
        assert_eq!(blocked(env(&[]), "radeon_icd.x86_64.json"), None);
    }

    #[test]
    fn disable_naming_the_driver_blocks_it() {
        for list in ["*radeon*", "radeon_icd.x86_64.json", "x,~all~", " *.json"] {
            let set = [("VK_LOADER_DRIVERS_DISABLE", list)];

            assert!(
                blocked(env(&set), "radeon_icd.x86_64.json").is_some(),
                "{list}"
            );
        }
    }

    #[test]
    fn explicit_driver_choices_always_block() {
        for key in OVERRIDES {
            assert!(
                blocked(env(&[(key, "x")]), "radeon_icd.json").is_some(),
                "{key}"
            );
        }
    }

    #[test]
    fn glob_handles_many_wildcards_without_backtracking() {
        let pattern = format!("{}b", "*a".repeat(32));
        let text = "a".repeat(64);
        assert!(!glob(&pattern, &text));
        assert!(glob(&pattern, &format!("{text}b")));
        assert!(!glob("ab*bc", "abc"));
        assert!(glob("ab*bc", "abbc"));
        assert!(glob("**", ""));
        assert!(glob("*", "radeon_icd.json"));
    }

    #[test]
    fn manifests_are_found_in_search_order_and_odd_ones_refused() {
        let root = std::env::temp_dir().join(format!("stilra-icd-{}", std::process::id()));
        let (first, second) = (root.join("a"), root.join("b"));
        fs::create_dir_all(&first).unwrap();
        fs::create_dir_all(&second).unwrap();
        fs::write(
            first.join("radeon_icd.x86_64.json"),
            r#"{"ICD":{"library_path": "/lib/libvulkan_radeon.so"}}"#,
        )
        .unwrap();
        fs::write(
            second.join("nouveau_icd.json"),
            r#"{"ICD":{"library_path":"libvulkan_nouveau.so"}}"#,
        )
        .unwrap();
        fs::write(
            second.join("intel_icd.json"),
            r#"{"library_path":"a\\b.so"}"#,
        )
        .unwrap();

        let dirs = [first.as_path(), second.as_path()];

        assert_eq!(
            find(&dirs, "radeon"),
            Some((
                "radeon_icd.x86_64.json".into(),
                "/lib/libvulkan_radeon.so".into()
            ))
        );
        assert_eq!(
            find(&dirs, "nouveau"),
            Some(("nouveau_icd.json".into(), "libvulkan_nouveau.so".into()))
        );
        assert_eq!(find(&dirs, "intel"), None, "escaped path");
        assert_eq!(find(&dirs, "nvidia"), None, "no manifest: full enumeration");

        fs::remove_dir_all(root).unwrap();
    }
}
