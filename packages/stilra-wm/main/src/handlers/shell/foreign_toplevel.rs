//! Lives in `wm_shell_proto::foreign_toplevel`.

pub(crate) use wm_shell_proto::foreign_toplevel::*;

#[cfg(feature = "unit-tests")]
mod tests {

    use crate::handlers::shell::foreign_toplevel::ForeignToplevelState as _;
    #[stilra_unit::test]
    fn flush_foreign_preserves_dirty_while_locked_and_flushes_on_unlock() {
        let (harness, _peer) = crate::testing::PassHarness::new(false);
        let (display, mut state) = harness.into_parts();
        let dh = display.handle();

        state.session.lock.set_locked(true);
        state.shell.foreign.changed();
        state.flush_foreign(&dh);
        assert!(
            state.shell.foreign.dirty,
            "locked flush_foreign must not drain or stream updates"
        );

        state.session.lock.set_locked(false);
        state.flush_foreign(&dh);
        assert!(!state.shell.foreign.dirty);
    }
}
