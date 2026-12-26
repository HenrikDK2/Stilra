//! Verify CPU lifecycle and export without relying on permission to use perf.
use std::{
    io::{self, Write},
    sync::mpsc,
    time::Duration,
};
use stilra_trace::profile::cpu;

struct Blocked(mpsc::SyncSender<()>, mpsc::Receiver<()>);
impl Write for Blocked {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        self.0.send(()).unwrap();
        self.1.recv_timeout(Duration::from_secs(3)).unwrap();
        Err(io::Error::other("sink failed"))
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn export_releases_store_before_output_and_stop_freezes_stats() {
    cpu::start();
    cpu::stop();
    let first = cpu::stats().unwrap();

    let (started, waiting) = mpsc::sync_channel(0);
    let (resume, go) = mpsc::channel();
    let job = std::thread::spawn(move || cpu::write_samples(&mut Blocked(started, go), "test"));
    waiting.recv_timeout(Duration::from_secs(3)).unwrap();
    let second = cpu::stats().unwrap();
    resume.send(()).unwrap();
    assert!(job.join().unwrap().is_err());
    assert_eq!(first, second);
    assert_ne!(first.status, "starting");
    assert!(first.kernel_rows <= first.rows);
}
