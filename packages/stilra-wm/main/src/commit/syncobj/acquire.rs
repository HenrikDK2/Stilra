//! What a commit's acquire point still waits for.
use super::*;
use crate::commit::dmabuf::fence::{TOKEN, wait_or};
use stilra_sys_display::drm::syncobj::PointState;

/// `State` operations of this module.
pub(crate) trait SyncobjAcquireStateOps {
    /// Takes the acquire point of the commit being applied to `index` and reports how
    /// far it got. An unsubmitted point gets an eventfd watched by `dma_poll`; a
    /// pending fence is not watched here. Posts an error and returns `Err` when the
    /// kernel refuses.
    fn take_acquire(&mut self, index: usize) -> Result<Acquire, ()>;
}

impl SyncobjAcquireStateOps for State {
    fn take_acquire(&mut self, index: usize) -> Result<Acquire, ()> {
        let surface = &mut self.surfaces[index];
        let is_sub = surface.sub.is_some();
        let has_buffer = surface.staged.buffer.as_set().is_some();

        let Some(sync) = surface.sync.as_mut() else {
            return Ok(Acquire::Implicit);
        };

        let points = if is_sub {
            &mut sync.cached
        } else {
            &mut sync.pending
        };

        if !has_buffer {
            let cleared = std::mem::take(points);
            self.sync.release.syncobj.signal_now(cleared.release);
            return Ok(Acquire::Implicit);
        }

        let Some(point) = points.acquire.take() else {
            return Ok(Acquire::Implicit);
        };

        points.release = None;

        let open = || {
            Ok(match point.timeline.state(point.value)? {
                PointState::Signaled => Acquire::Signaled,
                PointState::Pending(fence) => Acquire::Fence(fence),
                PointState::Unsubmitted => Acquire::Unsubmitted(point.timeline.watch_point(
                    point.value,
                    &self.sync.poll,
                    TOKEN,
                )?),
            })
        };

        wait_or(open, || Acquire::Signaled).map_err(|_| {
            self.surfaces[index]
                .obj
                .post_error(0u32, "cannot wait on the acquire point");
        })
    }
}

#[cfg(feature = "unit-tests")]
mod tests {
    use super::{super::release::bounds_tests::BoundsRig, *};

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
