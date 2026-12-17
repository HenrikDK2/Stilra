use super::*;
use crate::event::SignalSet;
use std::sync::mpsc;
use std::thread;

unsafe extern "C" {
    fn sigfillset(set: *mut SignalSet) -> i32;
    fn sigdelset(set: *mut SignalSet, signal: i32) -> i32;
    fn pthread_sigmask(how: i32, set: *const SignalSet, old: *mut SignalSet) -> i32;
}

/// Blocks every signal but `SIGSYS` and `SIGSEGV` on the calling thread, as Mesa's
/// `u_thread_create` does for driver threads.
fn block_like_mesa() {
    let mut set = SignalSet::default();
    // SAFETY: `set` is sigset_t storage; SIG_BLOCK (0) with no old-mask output.
    unsafe {
        sigfillset(&mut set);
        sigdelset(&mut set, 31);
        sigdelset(&mut set, 11);
        pthread_sigmask(0, &set, std::ptr::null_mut());
    }
}

#[test]
fn a_second_thread_is_seen() {
    let (stop, wait) = mpsc::channel::<()>();
    let other = thread::spawn(move || {
        let _ = wait.recv();
    });
    assert!(!single_threaded().unwrap());
    stop.send(()).unwrap();
    other.join().unwrap();
}

#[test]
fn status_lines_parse_into_sets() {
    let status = "Name:\twm\nCapInh:\t0000000000800100\nCapPrm:\t0000000000800000\n\
                  CapEff:\t0000000000000000\nCapBnd:\t000001ffffffffff\nCapAmb:\t0000000000800000\n";
    let caps = tasks::parse(7, status).unwrap();

    assert_eq!(caps.inheritable, 0x80_0100);
    assert_eq!(caps.ambient, NICE_BIT);
    assert!(caps.holds(NICE_BIT));
    assert!(
        !TaskCaps {
            bounding: NICE_BIT,
            ..caps
        }
        .holds(1)
    );
    assert!(tasks::parse(7, "Name:\twm\n").is_none());
}

/// Drops on every task, including a worker that blocks event and realtime signals and a
/// driver-like thread that blocks all but `SIGSYS`. Meaningful where the test process
/// starts with the capability (root, or a wrapper); elsewhere it checks the invariant only.
#[test]
fn drop_leaves_no_thread_with_the_capability() {
    let held = caps::get().unwrap().permitted & NICE_BIT != 0;
    let single = single_threaded().unwrap();
    let expected = match (held, single) {
        (false, _) => Nice::Missing,
        (true, true) => Nice::Held,
        // A second thread already exists (the test harness's): startup must not keep it.
        (true, false) => Nice::Dropped,
    };
    assert_eq!(startup(true).unwrap(), expected);
    let kept = expected == Nice::Held;
    assert_eq!(caps::get().unwrap().effective & NICE_BIT, 0);
    assert_eq!(caps::get().unwrap().inheritable, 0);

    let raised = with_nice(|| caps::get().unwrap().effective & NICE_BIT != 0);
    assert_eq!(raised, kept);
    assert_eq!(caps::get().unwrap().effective & NICE_BIT, 0);

    let (stop, wait) = mpsc::channel::<()>();
    let wait = std::sync::Arc::new(std::sync::Mutex::new(wait));
    let park = |wait: std::sync::Arc<std::sync::Mutex<mpsc::Receiver<()>>>| {
        move || {
            let _ = wait.lock().unwrap().recv();
        }
    };
    let plain = thread::spawn(park(wait.clone()));
    let worker =
        crate::event::spawn_signal_blocked(thread::Builder::new(), park(wait.clone())).unwrap();
    let driver = {
        let park = park(wait);
        thread::spawn(move || {
            block_like_mesa();
            park();
        })
    };
    // Let every thread reach its wait, signal mask included.
    thread::sleep(std::time::Duration::from_millis(50));

    let dropped = drop_nice().unwrap();
    let tasks = tasks().unwrap();
    assert!(tasks.len() >= 4, "{tasks:?}");

    for task in &tasks {
        let sets = [
            task.permitted,
            task.effective,
            task.inheritable,
            task.ambient,
        ];
        assert!(sets.iter().all(|set| set & NICE_BIT == 0), "{task:?}");
    }

    if held {
        assert_eq!(nice(), Nice::Dropped);
    }

    if kept {
        assert!(dropped.signalled >= 3, "{dropped:?}");
    }

    assert_eq!(with_nice(|| caps::get().unwrap().effective & NICE_BIT), 0);

    for _ in 0..3 {
        stop.send(()).unwrap();
    }

    for thread in [plain, worker, driver] {
        thread.join().unwrap();
    }
}

#[test]
fn user_paths_are_hidden_until_restored() {
    // nextest runs each test in its own single-threaded process.
    crate::process_env::set_for_test("HOME", "/home/someone");
    crate::process_env::remove_for_test("XDG_CACHE_HOME");
    crate::process_env::remove_for_test("MESA_SHADER_CACHE_DISABLE");

    let hidden = super::user_paths::hide();
    assert_eq!(std::env::var_os("HOME"), None);
    assert_eq!(std::env::var_os("XDG_CONFIG_HOME"), None);
    assert_eq!(
        std::env::var("MESA_SHADER_CACHE_DISABLE").as_deref(),
        Ok("true")
    );

    hidden.restore();
    assert_eq!(std::env::var("HOME").as_deref(), Ok("/home/someone"));
    assert_eq!(std::env::var_os("XDG_CACHE_HOME"), None);
    assert_eq!(std::env::var_os("MESA_SHADER_CACHE_DISABLE"), None);
}
