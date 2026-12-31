//! Runtime optimization switches: `opt!("name")` guards a new code path next to the old one so
//! one build can measure many optimizations and attribute each one's effect.
//!
//! With feature `test-switches` every site resolves once from env `STILRA_OPT` (`all`, `none`,
//! `a,b` or `all,-c`; unset means `all`) into a static; the cost is one relaxed load and a
//! branch. Without the feature the macro is `true`, so the old branch is dead code. While
//! profiling is on each site counts its entries (`hits`), exported in `profiler.json` as
//! `opt_switches`; entries before profiling starts (process startup) count separately as
//! `startup`. `opt_active!("name")` beside the new path counts that it actually ran (`active`),
//! which differs from `hits` whenever the gate also needs other conditions to hold.
//! Every name is listed in [`registry`]; `just opt lint` rejects unknown names.
//! Sites carry a lifetime (see `just opt lint`): remove the old branch when it expires.

/// Whether switch `name` is on under `spec` (the `STILRA_OPT` text; `None` means all on).
pub fn resolve(spec: Option<&str>, name: &str) -> bool {
    let Some(spec) = spec else { return true };
    let mut on = false;
    for token in spec.split(',').map(str::trim).filter(|t| !t.is_empty()) {
        match token {
            "all" => on = true,
            "none" => on = false,
            _ => match token.strip_prefix('-') {
                Some(off) if off == name => on = false,
                Some(_) => {}
                None if token == name => on = true,
                None => {}
            },
        }
    }
    on
}

pub mod registry;
#[cfg(feature = "test-switches")]
mod sites;
#[cfg(feature = "test-switches")]
pub use sites::{Active, Site, report, set_profiling, with_opt};

/// A switch's state and counts, for `profiler.json`. `hits` count evaluations of the gate,
/// `active` the runs of the new path (`opt_active!`); a row can have either alone.
pub struct Report {
    pub name: &'static str,
    pub file: &'static str,
    pub line: u32,
    pub on: bool,
    pub hits: u64,
    pub startup: u64,
    pub active: u64,
    pub active_startup: u64,
}

/// No counters without `test-switches`.
#[cfg(not(feature = "test-switches"))]
pub fn report() -> Vec<Report> {
    Vec::new()
}

/// `true` when optimization `$name` (a string literal) is on: always in builds without
/// `test-switches`, else per `STILRA_OPT`.
#[cfg(feature = "test-switches")]
#[macro_export]
macro_rules! opt {
    ($name:literal) => {{
        static SITE: $crate::opt::Site = $crate::opt::Site::new($name, file!(), line!());
        SITE.get()
    }};
}

/// Choose between `$new` and `$old` by switch `$name`. With `STILRA_OPT_VERIFY` naming the
/// switch, both pure expressions run and the macro panics when they differ; the result follows
/// the switch. Without `test-switches` it is `$new`, and `$old` is dead code.
#[cfg(feature = "test-switches")]
#[macro_export]
macro_rules! opt_pick {
    ($name:literal, $new:expr, $old:expr) => {{
        static SITE: $crate::opt::Site = $crate::opt::Site::new($name, file!(), line!());
        let on = SITE.get();
        if SITE.verify() {
            let (new, old) = ($new, $old);
            ::core::assert!(
                new == old,
                "opt-verify {}: old and new branches differ at {}:{}\n old: {old:?}\n new: {new:?}",
                $name,
                file!(),
                line!()
            );
            if on { new } else { old }
        } else if on {
            $new
        } else {
            $old
        }
    }};
}

/// Choose between `$new` and `$old` by switch `$name`; see the `test-switches` form.
#[cfg(not(feature = "test-switches"))]
#[macro_export]
macro_rules! opt_pick {
    ($name:literal, $new:expr, $old:expr) => {
        $new
    };
}

/// Count that the new path of switch `$name` ran (statement). No-op without `test-switches`.
#[cfg(feature = "test-switches")]
#[macro_export]
macro_rules! opt_active {
    ($name:literal) => {{
        static ACTIVE: $crate::opt::Active = $crate::opt::Active::new($name);
        ACTIVE.count();
    }};
}

/// Count that the new path of switch `$name` ran; a no-op here.
#[cfg(not(feature = "test-switches"))]
#[macro_export]
macro_rules! opt_active {
    ($name:literal) => {};
}

/// `true` when `STILRA_OPT_VERIFY` names `$name`: for sites that cannot use [`opt_pick!`]
/// (effects, large state) to run both branches and compare a digest, as `commit_fast` does.
/// Always `false` without `test-switches`.
#[cfg(feature = "test-switches")]
#[macro_export]
macro_rules! opt_verify {
    ($name:literal) => {{
        static SITE: $crate::opt::Site = $crate::opt::Site::new($name, file!(), line!());
        SITE.verify()
    }};
}

/// `true` when `STILRA_OPT_VERIFY` names `$name`; always `false` here.
#[cfg(not(feature = "test-switches"))]
#[macro_export]
macro_rules! opt_verify {
    ($name:literal) => {
        false
    };
}

/// `true` when optimization `$name` (a string literal) is on: always in builds without
/// `test-switches`, else per `STILRA_OPT`.
#[cfg(not(feature = "test-switches"))]
#[macro_export]
macro_rules! opt {
    ($name:literal) => {
        true
    };
}

#[cfg(test)]
mod tests {
    use super::resolve;

    #[test]
    fn spec_selects_switches() {
        assert!(resolve(None, "a"));
        assert!(resolve(Some("all"), "a"));
        assert!(!resolve(Some("none"), "a"));
        assert!(resolve(Some("a,b"), "a") && !resolve(Some("a,b"), "c"));
        assert!(!resolve(Some("all,-c"), "c") && resolve(Some("all,-c"), "a"));
        assert!(!resolve(Some(""), "a"));
    }

    #[cfg(feature = "test-switches")]
    #[test]
    fn pick_follows_the_switch_and_catches_differences() {
        assert_eq!(crate::opt_pick!("pick-same", 1 + 1, 2), 2);
        let caught = std::panic::catch_unwind(|| {
            let site = || crate::opt_pick!("pick-diff", 1, 2);
            site()
        });
        // Verify is off by default: no panic, switch default (on) picks the new branch.
        assert_eq!(caught.ok(), Some(1));
        assert!(!crate::opt_verify!("pick-same"));
    }

    #[cfg(feature = "test-switches")]
    #[test]
    fn verify_panics_on_difference() {
        // SAFETY: no other test reads this variable name.
        unsafe { std::env::set_var("STILRA_OPT_VERIFY", "pick-boom") };
        let caught = std::panic::catch_unwind(|| crate::opt_pick!("pick-boom", 1, 2));
        assert!(caught.is_err());
        assert_eq!(crate::opt_pick!("pick-ok", 3, 3), 3);
    }

    #[cfg(feature = "test-switches")]
    #[test]
    fn sites_count_entries_only_while_profiling() {
        let site = || crate::opt!("unit-test-site");
        let ran = || crate::opt_active!("unit-test-site");
        assert!(site());
        super::set_profiling(true);
        site();
        site();
        ran();
        super::set_profiling(false);
        site();
        ran();
        ran();
        let row = super::report()
            .into_iter()
            .find(|r| r.name == "unit-test-site");
        assert_eq!(row.as_ref().map(|r| r.hits), Some(2));
        assert_eq!(row.as_ref().map(|r| r.startup), Some(2));
        // Active counts are separate from hits: 1 while profiling, 2 before it.
        assert_eq!(row.as_ref().map(|r| r.active), Some(1));
        assert_eq!(row.map(|r| r.active_startup), Some(2));
    }

    #[test]
    fn registry_names_are_unique_and_sorted() {
        let names = super::registry::KNOWN;
        assert!(
            names.windows(2).all(|w| w[0] < w[1]),
            "sorted, no duplicates"
        );
        assert!(super::registry::known("motion-with-callbacks"));
        assert!(!super::registry::known("motion-with-callbakcs"));
    }

    #[cfg(feature = "test-switches")]
    #[test]
    fn with_opt_forces_one_thread_and_restores() {
        let gate = || crate::opt!("motion-with-callbacks");
        assert!(gate());
        super::with_opt("motion-with-callbacks", false, || {
            assert!(!gate());
            super::with_opt("motion-with-callbacks", true, || assert!(gate()));
            assert!(!gate());
            assert!(std::thread::spawn(gate).join().unwrap());
        });
        assert!(gate());
        let typo =
            std::panic::catch_unwind(|| super::with_opt("motion-with-callbakcs", true, || ()));
        assert!(typo.is_err());
    }
}
