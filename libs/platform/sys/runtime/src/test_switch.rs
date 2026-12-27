//! Test switches: environment overrides that exist only in builds with feature `test-switches`.
//!
//! The macros are defined per feature in the shared runtime, so a caller's switch name never
//! reaches a shipped binary: without the feature [`test_var!`] and [`fixture_var!`] expand to
//! `None` and [`test_only!`] to nothing, whatever crate invokes them. Journeys, `flow-test`,
//! `just test-crates`, benches and the harness crates enable the feature; nix packages do not
//! (`stilra-dev check-test-switches` proves the release binaries hold no switch name).

/// Whether this build carries the test switches.
pub const ENABLED: bool = cfg!(feature = "test-switches");

/// Read test switch `$name` (a string literal) as `Option<OsString>`; always `None` in release.
#[cfg(feature = "test-switches")]
#[macro_export]
macro_rules! test_var {
    ($name:literal) => {
        ::std::env::var_os($name)
    };
}

/// Read test switch `$name` (a string literal) as `Option<OsString>`; always `None` in release.
#[cfg(not(feature = "test-switches"))]
#[macro_export]
macro_rules! test_var {
    ($name:literal) => {
        ::core::option::Option::<::std::ffi::OsString>::None
    };
}

/// [`test_var!`] as `Option<String>` (`None` when unset or not UTF-8).
#[macro_export]
macro_rules! test_string {
    ($name:literal) => {
        $crate::test_var!($name).and_then(|value| value.into_string().ok())
    };
}

/// [`test_var!`] that also needs the `/etc/stilra/headless-fixtures` marker of a provisioned
/// headless test system (journey sandbox, `tools/scripts/dev/sandbox`).
#[cfg(feature = "test-switches")]
#[macro_export]
macro_rules! fixture_var {
    ($name:literal) => {
        $crate::test_switch::fixture(::std::env::var_os($name))
    };
}

/// [`test_var!`] that also needs the `/etc/stilra/headless-fixtures` marker of a provisioned
/// headless test system (journey sandbox, `tools/scripts/dev/sandbox`).
#[cfg(not(feature = "test-switches"))]
#[macro_export]
macro_rules! fixture_var {
    ($name:literal) => {
        ::core::option::Option::<::std::ffi::OsString>::None
    };
}

/// Items or statements that exist only in builds with the test switches.
#[cfg(feature = "test-switches")]
#[macro_export]
macro_rules! test_only {
    ($($body:tt)*) => {
        $($body)*
    };
}

/// Items or statements that exist only in builds with the test switches.
#[cfg(not(feature = "test-switches"))]
#[macro_export]
macro_rules! test_only {
    ($($body:tt)*) => {};
}

/// `value` when this system carries the headless-fixtures marker (see [`fixture_var!`]).
#[cfg(feature = "test-switches")]
#[doc(hidden)]
pub fn fixture(value: Option<std::ffi::OsString>) -> Option<std::ffi::OsString> {
    value.filter(|_| std::path::Path::new("/etc/stilra/headless-fixtures").is_file())
}
