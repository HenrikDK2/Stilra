//! Process environment writes for tests, each in a binary of its own.

use std::ffi::OsStr;

/// Set `name` to `value` for this process.
///
/// Test-binary use only: call it before the test starts any thread, in a binary whose single
/// test (the libtest runner thread aside) is the only code reading the environment.
pub fn set_for_test(name: impl AsRef<OsStr>, value: impl AsRef<OsStr>) {
    // SAFETY: the contract above keeps every other reader of the environment out of the process.
    unsafe { std::env::set_var(name, value) };
}

/// Remove `name` from this process environment; same contract as [`set_for_test`].
pub fn remove_for_test(name: impl AsRef<OsStr>) {
    // SAFETY: the contract of `set_for_test` keeps every other reader out of the process.
    unsafe { std::env::remove_var(name) };
}
