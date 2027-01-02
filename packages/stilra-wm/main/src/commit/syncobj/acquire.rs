//! What a commit's acquire point still waits for lives in `wm_window::syncobj::acquire`;
//! its test needs the whole compositor.

#[cfg(feature = "unit-tests")]
pub(crate) use wm_window::syncobj::acquire::SyncobjAcquireStateOps;

#[cfg(feature = "unit-tests")]
mod tests {
    use super::{super::release::bounds_tests::BoundsRig, *};
    use crate::commit::syncobj::Acquire;

    /// Runs `test` of this file again in a process that may open 256 files; returns whether
    /// this is that process.
    fn with_few_files(test: &str) -> bool {
        const CHILD: &str = "STILRA_SYNCOBJ_NOFILES_CHILD";
        if std::env::var_os(CHILD).is_some() {
            return true;
        }
        let (_, module) = module_path!().split_once("::").unwrap();
        let result = std::process::Command::new("sh")
            .args(["-c", "ulimit -n 256 && exec \"$@\"", "syncobj-limit"])
            .arg(std::env::current_exe().unwrap())
            .args(["--exact", &format!("{module}::{test}"), "--test-threads=1"])
            .env(CHILD, "1")
            .output()
            .unwrap();
        let printed = String::from_utf8_lossy(&result.stdout);
        assert!(
            result.status.success() && printed.contains("running 1 test"),
            "{printed}\n{}",
            String::from_utf8_lossy(&result.stderr)
        );
        false
    }

    /// Without a free descriptor the commit loses its wait, not the client its connection.
    #[stilra_unit::test]
    fn a_commit_without_a_free_descriptor_keeps_its_client() {
        if !with_few_files("a_commit_without_a_free_descriptor_keeps_its_client") {
            return;
        }
        let mut rig = BoundsRig::new(false);
        assert!(rig.commit(1));
        let file = std::fs::File::open("/dev/null").unwrap();
        let mut held = Vec::new();
        while let Ok(copy) = file.try_clone() {
            held.push(copy);
        }
        let acquire = rig.scene.state.take_acquire(rig.surface);
        drop(held);
        assert!(matches!(acquire, Ok(Acquire::Signaled)));
        assert_eq!(rig.fake.signaled(), 0, "no release point is signaled early");

        assert!(rig.commit(2));
        let acquire = rig.scene.state.take_acquire(rig.surface);
        assert!(matches!(acquire, Ok(Acquire::Unsubmitted(_))));
    }
}
