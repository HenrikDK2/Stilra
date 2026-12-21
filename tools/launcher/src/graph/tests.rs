use super::*;
use crate::inputs::Env;

fn scratch(name: &str) -> std::path::PathBuf {
    let base = std::env::temp_dir().join(format!(
        "stilra-launcher-graph-{name}-{}",
        std::process::id()
    ));
    let _ignored = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap_or_else(|error| panic!("{error}"));
    base
}

fn bytes(path: &std::path::Path) -> Vec<u8> {
    path.as_os_str().as_encoded_bytes().to_vec()
}

#[test]
fn components_include_reviewed_libraries() {
    let names: Vec<String> = components("bench")
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert_eq!(names, ["bench", "common", "score", "fixtures"]);
    assert_eq!(
        components("dev"),
        [
            ("dev".into(), "tools/dev".into()),
            ("common".into(), "tools/common".into()),
            ("file-uri".into(), "libs/platform/file-uri".into())
        ]
    );
}

#[test]
fn dependency_records_unescape_like_cargo() {
    let base = scratch("deps");
    let binary = base.join("tool");
    let record = "/out/tool: /a/b\\ c.rs /x/./y.rs \\\n /d$$e.rs\r\n\n/a/b\\ c.rs:\n";
    std::fs::write(base.join("tool.d"), record).unwrap_or_else(|error| panic!("{error}"));
    let words = dependencies(&bytes(&binary)).unwrap_or_default();
    assert_eq!(
        words,
        [
            b"/a/b c.rs".to_vec(),
            b"/x/y.rs".to_vec(),
            b"/d$e.rs".to_vec()
        ]
    );
    std::fs::write(base.join("tool.d"), "/out/tool: /a\\")
        .unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(dependencies(&bytes(&binary)), None);
    std::fs::write(base.join("tool.d"), "/out/tool:/a").unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(dependencies(&bytes(&binary)), None);
    let _ignored = std::fs::remove_dir_all(&base);
}

#[test]
fn redirected_compilers_are_not_default() {
    let base = scratch("compiler");
    let config = base.join("config.toml");
    let selectors = [bytes(&config)];
    let env = |pairs: &[(&str, &str)]| {
        Env(pairs
            .iter()
            .map(|(name, value)| (name.as_bytes().to_vec(), value.as_bytes().to_vec()))
            .collect())
    };
    assert!(default_compiler(&env(&[]), &selectors).unwrap_or(false));
    assert!(!default_compiler(&env(&[("RUSTC_WRAPPER", "sccache")]), &selectors).unwrap_or(true));
    assert!(default_compiler(&env(&[("RUSTC_WRAPPER", "")]), &selectors).unwrap_or(false));
    for text in [
        "[build]\nrustc-wrapper = \"x\"\n",
        "[env]\nPATH = \"/x\"\n",
        "include = [\"x\"]\n",
        "a = 1.5\n",
    ] {
        std::fs::write(&config, text).unwrap_or_else(|error| panic!("{error}"));
        assert!(
            !default_compiler(&env(&[]), &selectors).unwrap_or(true),
            "{text}"
        );
    }
    std::fs::write(
        &config,
        "[build]\ntarget-dir = \"t\"\n[env]\nOTHER = \"1\"\n",
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert!(default_compiler(&env(&[]), &selectors).unwrap_or(false));
    let _ignored = std::fs::remove_dir_all(&base);
}
