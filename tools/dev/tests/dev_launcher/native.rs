//! Split native roots: a same-version compiler change repairs only the related development units
//! and leaves unrelated and release outputs untouched. The unsafe-invalidation denials (incremental
//! units, unknown compiler, foreign registry, outside or symlinked outputs, redirected directories)
//! are the unit tests in `tools/launcher/src/invalidate/tests.rs`.

use super::compiler::{build_args, install, protect, unchanged};
use super::support::{Env, Fixture, env_of, flag, merged, read};
use std::fs;

pub fn check(fx: &Fixture, compiler: &Env) {
    let (root, proxy) = (&fx.root, fx.base.join("compiler-proxy"));
    let settings = merged(
        compiler,
        &env_of(&[
            (
                "CARGO_TARGET_DIR",
                &fx.base.join("compiler native final").display().to_string(),
            ),
            (
                "CARGO_BUILD_BUILD_DIR",
                &fx.base.join("compiler native build").display().to_string(),
            ),
        ]),
    );
    let env = merged(&fx.env, &settings);
    install(fx, &proxy, "v1", true);
    let protected = protect(fx, root, &env);
    assert_eq!(
        fx.call("dev").envs(&settings).run().field("compiler"),
        "old"
    );
    install(fx, &proxy, "v2", true);
    let log = fx.base.join("compiler-invocations");
    fs::write(&log, "").unwrap();
    let data = fx.call("dev").envs(&settings).run();
    assert_eq!(data.field("compiler"), "new");
    assert!(data.count("clean") == 1 && data.count("build") == 2);
    let seen = read(&log);
    let seen: Vec<&str> = seen.lines().collect();
    assert!(
        ["regex_lite", "stilra_tool_common", "stilra_dev"]
            .iter()
            .all(|name| seen.contains(name)),
        "{seen:?}"
    );
    assert!(fx.call("dev").envs(&settings).run().commands.is_empty());
    assert!(unchanged(&protected));
    let mut args = build_args("stilra-dev", false);
    args.extend(["--profile", "stilra-host"]);
    let units = fx.artifacts(root, &env, &args);
    assert!(
        units
            .iter()
            .all(|unit| unit.get("fresh").as_bool() == Some(true))
    );
    assert!(flag(
        &fx.stamp(std::path::Path::new(&settings["CARGO_TARGET_DIR"])),
        "eligible"
    ));
    assert!(unchanged(&protected));
}
