//! Runtime optimization switches: `opt!("name")` guards a new code path next to the old one so
//! one build can measure many optimizations and attribute each one's effect.
//!
//! With feature `test-switches` every site resolves once from env `STILRA_OPT` (`all`, `none`,
//! `a,b` or `all,-c`; unset means `all`) into a static; the cost is one relaxed load and a
//! branch. Without the feature the macro is `true`, so the old branch is dead code. While
//! profiling is on each site counts its entries, exported in `profiler.json` as `opt_switches`.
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
        hits: AtomicU64,
    }

    /// A site's state and entry count, for `profiler.json`.
    pub struct Report {
        pub name: &'static str,
        pub file: &'static str,
        pub line: u32,
        pub on: bool,
        pub hits: u64,
    }

    impl Site {
        pub const fn new(name: &'static str, file: &'static str, line: u32) -> Self {
            Self {
                name,
                file,
                line,
                state: AtomicU8::new(0),
                hits: AtomicU64::new(0),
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
            }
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
        assert_eq!(row.map(|r| r.hits), Some(2));
    }
}
