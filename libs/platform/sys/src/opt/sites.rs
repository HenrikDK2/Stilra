//! Site counters and test overrides of the `test-switches` build.

use std::cell::RefCell;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, AtomicUsize, Ordering::Relaxed};

static PROFILING: AtomicBool = AtomicBool::new(false);
static SITES: Mutex<Vec<&'static Site>> = Mutex::new(Vec::new());
static ACTIVES: Mutex<Vec<&'static Active>> = Mutex::new(Vec::new());
/// Live [`with_opt`] scopes in the process; sites skip the thread lookup while it is zero.
static OVERRIDES: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    static FORCED: RefCell<Vec<(&'static str, bool)>> = const { RefCell::new(Vec::new()) };
}

/// Count site entries from now on (profile recording on) or stop counting.
pub fn set_profiling(on: bool) {
    PROFILING.store(on, Relaxed);
}

/// Run `f` with switch `name` forced `on` on this thread, whatever `STILRA_OPT` says.
/// Panics when `name` is not in the registry, so a misspelled test fails loudly.
pub fn with_opt<R>(name: &'static str, on: bool, f: impl FnOnce() -> R) -> R {
    assert!(super::registry::known(name), "unknown opt switch {name:?}");
    struct Scope;
    impl Drop for Scope {
        fn drop(&mut self) {
            FORCED.with(|forced| forced.borrow_mut().pop());
            OVERRIDES.fetch_sub(1, Relaxed);
        }
    }
    FORCED.with(|forced| forced.borrow_mut().push((name, on)));
    OVERRIDES.fetch_add(1, Relaxed);
    let _scope = Scope;
    f()
}

fn forced(name: &str) -> Option<bool> {
    if OVERRIDES.load(Relaxed) == 0 {
        return None;
    }
    FORCED.with(|forced| {
        let forced = forced.borrow();
        forced
            .iter()
            .rev()
            .find(|(n, _)| *n == name)
            .map(|(_, on)| *on)
    })
}

fn from_env(name: &str) -> bool {
    let spec = std::env::var("STILRA_OPT").ok();
    super::resolve(spec.as_deref(), name)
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

/// One `opt_active!` call site: the new path actually ran.
pub struct Active {
    name: &'static str,
    registered: AtomicBool,
    count: AtomicU64,
    startup: AtomicU64,
}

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
        match forced(self.name) {
            Some(on) => on,
            None => state == 2,
        }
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
        let state = 1 + u8::from(from_env(self.name));
        self.state.store(state, Relaxed);
        SITES.lock().unwrap_or_else(|e| e.into_inner()).push(self);
        state
    }
}

impl Active {
    pub const fn new(name: &'static str) -> Self {
        Self {
            name,
            registered: AtomicBool::new(false),
            count: AtomicU64::new(0),
            startup: AtomicU64::new(0),
        }
    }

    /// Count one run of the new path (before profiling starts, count it as startup).
    #[inline]
    pub fn count(&'static self) {
        if !self.registered.load(Relaxed) {
            self.register();
        }
        if PROFILING.load(Relaxed) {
            self.count.fetch_add(1, Relaxed);
        } else {
            self.startup.fetch_add(1, Relaxed);
        }
    }

    #[cold]
    fn register(&'static self) {
        if !self.registered.swap(true, Relaxed) {
            ACTIVES.lock().unwrap_or_else(|e| e.into_inner()).push(self);
        }
    }
}

/// Every site entered at least once in this process, in first-entry order, then the switches
/// that only ran `opt_active!`. A switch with several sites reports its active counts once, on
/// its first row.
pub fn report() -> Vec<Report> {
    let sites = SITES.lock().unwrap_or_else(|e| e.into_inner());
    let actives = ACTIVES.lock().unwrap_or_else(|e| e.into_inner());
    let active_of = |name: &str| {
        actives
            .iter()
            .filter(|a| a.name == name)
            .fold((0, 0), |(c, s), a| {
                (c + a.count.load(Relaxed), s + a.startup.load(Relaxed))
            })
    };
    let mut rows: Vec<Report> = Vec::with_capacity(sites.len() + actives.len());
    for site in sites.iter() {
        let first = !rows.iter().any(|r| r.name == site.name);
        let (active, active_startup) = if first { active_of(site.name) } else { (0, 0) };
        rows.push(Report {
            name: site.name,
            file: site.file,
            line: site.line,
            on: site.state.load(Relaxed) == 2,
            hits: site.hits.load(Relaxed),
            startup: site.startup.load(Relaxed),
            active,
            active_startup,
        });
    }
    for active in actives.iter() {
        if rows.iter().any(|r| r.name == active.name) {
            continue;
        }
        let (count, startup) = active_of(active.name);
        rows.push(Report {
            name: active.name,
            file: "",
            line: 0,
            on: from_env(active.name),
            hits: 0,
            startup: 0,
            active: count,
            active_startup: startup,
        });
    }
    rows
}
