//! Real kernel scheduling regressions, isolated from session code.
use super::*;

#[test]
fn tiny_limits_stay_ordered() {
    let (soft, hard) = bounded_realtime_limits(UNLIMITED, UNLIMITED, 1);
    assert!(soft < hard);
}

// Run in a separate test process: RLIMIT_RTTIME is process-wide and lowering
// its hard limit cannot be undone without privilege.
#[test]
#[ignore = "requires CAP_SYS_NICE or RLIMIT_RTPRIO >= 1; run explicitly"]
fn kernel_realtime_limit_demotes_before_hard_limit() {
    const SCHED_RR: i32 = 2;
    if std::env::var_os("STILRA_RTTIME_TEST_CHILD").is_some() {
        limit_realtime_use(std::num::NonZeroU64::new(200_000).unwrap()).unwrap();
        let (soft, hard) = realtime_limits().unwrap();
        assert!(soft > 0 && soft < hard);
        guard_realtime_thread().unwrap();
        let params = SchedulingParameters { priority: 1 };
        assert_eq!(
            // SAFETY: this isolated process requests the minimum realtime priority.
            unsafe { sched_setscheduler(0, SCHED_RR | SCHED_RESET_ON_FORK, &params) },
            0,
            "realtime permission required: {}",
            io::Error::last_os_error()
        );
        let start = thread_cpu_ns();
        // No blocking calls: let the kernel generate SIGXCPU itself.
        while thread_cpu_ns().saturating_sub(start) < hard.saturating_mul(2_000) {
            std::hint::spin_loop();
        }
        assert_eq!(current_policy(), Some(SCHED_OTHER as u32));
        let report = take_demotion().expect("kernel SIGXCPU was not observed");
        assert!(report.count > 0);
        assert_eq!(report.failures, 0);
        return;
    }

    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "scheduling::tests::kernel_realtime_limit_demotes_before_hard_limit",
            "--ignored",
            "--nocapture",
        ])
        .env("STILRA_RTTIME_TEST_CHILD", "1")
        .spawn()
        .unwrap();
    let start = std::time::Instant::now();
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            assert!(status.success(), "realtime regression child: {status}");
            break;
        }
        if start.elapsed() > std::time::Duration::from_secs(10) {
            let _ = child.kill();
            let _ = child.wait();
            panic!("realtime regression child timed out");
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

#[test]
fn sigxcpu_demotes_the_guarded_thread() {
    unsafe extern "C" {
        fn raise(signal: i32) -> i32;
    }

    const SCHED_BATCH: i32 = 3;

    std::thread::spawn(|| {
        let params = SchedulingParameters { priority: 0 };
        // SAFETY: SCHED_BATCH takes priority zero; PID zero is this thread.
        assert_eq!(unsafe { sched_setscheduler(0, SCHED_BATCH, &params) }, 0);
        assert_eq!(current_policy(), Some(SCHED_BATCH as u32));
        mark_phase(77);
        guard_realtime_thread().unwrap();
        // SAFETY: raise delivers the signal to this thread synchronously.
        assert_eq!(unsafe { raise(SIGXCPU) }, 0);
        assert_eq!(current_policy(), Some(SCHED_OTHER as u32));
    })
    .join()
    .unwrap();

    assert_eq!(
        take_demotion(),
        Some(Demotion {
            count: 1,
            failures: 0,
            phase: 77
        })
    );
    assert_eq!(take_demotion(), None);
}
