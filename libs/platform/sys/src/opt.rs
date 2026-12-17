//! Runtime optimization switches: `opt!("name")` guards a new code path next to the old one so
//! one build can measure many optimizations and attribute each one's effect.
//!
//! With feature `test-switches` every site resolves once from env `STILRA_OPT` (`all`, `none`,
//! `a,b` or `all,-c`; unset means `all`) into a static; the cost is one relaxed load and a
//! branch. Without the feature the macro is `true`, so the old branch is dead code. While
//! profiling is on each site counts its entries, exported in `profiler.json` as `opt_switches`;
//! entries before profiling starts (process startup) count separately as `startup`.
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

#[cfg(feature = "test-switches")]
pub use sites::{Report, Site, report, set_profiling};

#[cfg(feature = "test-switches")]
mod sites {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering::Relaxed};

    static PROFILING: AtomicBool = AtomicBool::new(false);
    static SITES: Mutex<Vec<&'static Site>> = Mutex::new(Vec::new());

    /// Count site entries from now on (profile recording on) or stop counting.
    pub fn set_profiling(on: bool) {
        PROFILING.store(on, Relaxed);
    }

    /// One `opt!` call site.
    pub struct Site {
        name: &'static str,
        file: &'static str,
        line: u32,
        /// 0 unresolved, 1 off, 2 on.
        state: AtomicU8,
        /// 0 unresolved, 1 no, 2 verify both branches (`STILRA_OPT_VERIFY`).
        verify: AtomicU8,
        hits: AtomicU64,
        /// Entries before profiling started.
        startup: AtomicU64,
    }

    /// A site's state and entry count, for `profiler.json`.
    pub struct Report {
        pub name: &'static str,
        pub file: &'static str,
        pub line: u32,
        pub on: bool,
        pub hits: u64,
        pub startup: u64,
    }

    impl Site {
        pub const fn new(name: &'static str, file: &'static str, line: u32) -> Self {
            Self {
                name,
                file,
                line,
                state: AtomicU8::new(0),
                verify: AtomicU8::new(0),
                hits: AtomicU64::new(0),
                startup: AtomicU64::new(0),
            }
        }

        #[inline]
        pub fn get(&'static self) -> bool {
            let state = match self.state.load(Relaxed) {
                0 => self.init(),
                state => state,
            };
            if PROFILING.load(Relaxed) {
                self.hits.fetch_add(1, Relaxed);
            } else {
                self.startup.fetch_add(1, Relaxed);
            }
            state == 2
        }

        /// Whether `STILRA_OPT_VERIFY` (`name`, `a,b`, `all`, `all,-c`; unset means none) asks
        /// for both branches of this site to run and be compared.
        #[inline]
        pub fn verify(&'static self) -> bool {
            let state = match self.verify.load(Relaxed) {
                0 => {
                    let spec = std::env::var("STILRA_OPT_VERIFY").ok();
                    let on = spec.is_some_and(|spec| super::resolve(Some(&spec), self.name));
                    self.verify.store(1 + u8::from(on), Relaxed);
                    1 + u8::from(on)
                }
                state => state,
            };
            state == 2
        }

        #[cold]
        fn init(&'static self) -> u8 {
            let spec = std::env::var("STILRA_OPT").ok();
            let state = 1 + u8::from(super::resolve(spec.as_deref(), self.name));
            self.state.store(state, Relaxed);
            SITES.lock().unwrap_or_else(|e| e.into_inner()).push(self);
            state
        }
    }

    /// Every site entered at least once in this process, in first-entry order.
    pub fn report() -> Vec<Report> {
        let sites = SITES.lock().unwrap_or_else(|e| e.into_inner());
        sites
            .iter()
            .map(|s| Report {
                name: s.name,
                file: s.file,
                line: s.line,
                on: s.state.load(Relaxed) == 2,
                hits: s.hits.load(Relaxed),
                startup: s.startup.load(Relaxed),
            })
            .collect()
    }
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
        assert!(site());
        super::set_profiling(true);
        site();
        site();
        super::set_profiling(false);
        site();
        let row = super::report()
            .into_iter()
            .find(|r| r.name == "unit-test-site");
        assert_eq!(row.as_ref().map(|r| r.hits), Some(2));
        assert_eq!(row.map(|r| r.startup), Some(2));
    }
}
