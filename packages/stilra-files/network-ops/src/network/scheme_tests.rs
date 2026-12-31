#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::Location;

#[test]
fn schemes_match_in_any_ascii_case_only() {
    for uri in [
        "network:///",
        "wsdd:///",
        "dns-sd://local/",
        "smb://nas/docs",
    ] {
        let location = Location::parse(uri).unwrap();
        let lower = location.uri();
        for variant in [mixed(uri, 1), mixed(uri, 2)] {
            let parsed = Location::parse(&variant).unwrap();
            assert_eq!(parsed.uri(), lower, "{variant}");
        }
    }
    for bad in ["smbx://nas/", "sm://nas/", "dns_sd://local/", "ſmb://nas/"] {
        assert!(Location::parse(bad).is_err(), "{bad}");
    }
}

/// Uppercases every `step`-th letter of the scheme only.
fn mixed(uri: &str, step: usize) -> String {
    let (scheme, rest) = uri.split_once(':').unwrap();
    let scheme: String = scheme
        .chars()
        .enumerate()
        .map(|(i, c)| {
            if i % step == 0 {
                c.to_ascii_uppercase()
            } else {
                c
            }
        })
        .collect();
    format!("{scheme}:{rest}")
}
