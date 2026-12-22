//! An eligible explicit target validates once and never re-enters Cargo. The in-process probes of
//! the warm path (one full check under the target lock, canonical lock reselection when a target
//! alias moves, a selection change after the scan) are `tools/launcher/src/cache/tests.rs`.

use super::support::{Fixture, env_of, flag};

#[test]
fn an_eligible_target_is_checked_without_cargo() {
    let fx = Fixture::new();
    fx.real_toolchain();
    let target = fx.base.join("warm target");
    let settings = env_of(&[("CARGO_TARGET_DIR", &target.display().to_string())]);
    fx.call("dev").envs(&settings).run();
    assert!(flag(&fx.stamp(&target), "eligible"));
    assert!(fx.call("dev").envs(&settings).run().commands.is_empty());
}
