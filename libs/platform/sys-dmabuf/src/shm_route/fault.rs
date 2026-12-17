//! Fault injection for the import steps (builds with `test-switches` only).
//!
//! `WM_TEST_SHM_IMPORT_FAULT=step=errno[,step=errno...]` makes the named steps (see
//! [`Step::name`]) fail with that errno, so the import latch, the per-buffer backoff and the
//! refusal path can run without a device that fails the way real ones do. In shipped builds
//! [`fault`] is a constant `None`. Tests set [`set`], which is per thread and wins over the
//! environment.
use super::Step;

/// The errno step `step` is told to fail with, if any.
pub fn fault(step: Step) -> Option<i32> {
    let spec = spec_text();

    spec.as_deref().and_then(|spec| parse(spec, step))
}

fn spec_text() -> Option<String> {
    if stilra_sys::test_switch::ENABLED
        && let Some(spec) = OVERRIDE.with(|cell| cell.borrow().clone())
    {
        return Some(spec);
    }

    stilra_sys::test_string!("WM_TEST_SHM_IMPORT_FAULT")
}

/// The errno `spec` names for `step`.
fn parse(spec: &str, step: Step) -> Option<i32> {
    spec.split(',').find_map(|entry| {
        let (name, errno) = entry.split_once('=')?;

        (name.trim() == step.name())
            .then(|| errno.trim().parse().ok())
            .flatten()
    })
}

thread_local! {
    static OVERRIDE: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// Sets (or with `None` clears) this thread's fault spec; ignored in builds without the test switches.
pub fn set(spec: Option<&str>) {
    if stilra_sys::test_switch::ENABLED {
        OVERRIDE.with(|cell| *cell.borrow_mut() = spec.map(str::to_owned));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_spec_names_the_failing_steps() {
        let spec = "vk-caps=22, allocate=12";

        assert_eq!(parse(spec, Step::VkCaps), Some(22));
        assert_eq!(parse(spec, Step::Allocate), Some(12));
        assert_eq!(parse(spec, Step::Bind), None);
        assert_eq!(parse("bind=oops", Step::Bind), None);
        assert_eq!(parse("", Step::Bind), None);
    }

    #[test]
    fn the_thread_override_drives_fault() {
        if !stilra_sys::test_switch::ENABLED {
            return;
        }
        assert_eq!(fault(Step::Bind), None);
        set(Some("bind=5"));
        assert_eq!(fault(Step::Bind), Some(5));
        set(None);
        assert_eq!(fault(Step::Bind), None);
    }
}
