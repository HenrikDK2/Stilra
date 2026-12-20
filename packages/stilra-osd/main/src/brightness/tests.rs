use super::*;
use std::sync::mpsc::channel;

#[test]
fn blocked_write_keeps_only_the_last_pending_level_and_drains_on_close() {
    let (observed, sent) = channel();
    let (resume, start) = channel();
    let writer = Writer::new(move |level| {
        observed.send(level).unwrap();
        if level == 10 {
            start.recv().unwrap();
        }
        Ok(())
    })
    .unwrap();
    writer.submit(10).unwrap();
    assert_eq!(sent.recv().unwrap(), 10);
    for level in 11..=50 {
        writer.submit(level).unwrap();
    }
    resume.send(()).unwrap();
    drop(writer);
    assert_eq!(sent.into_iter().collect::<Vec<_>>(), [50]);
}

#[test]
fn failed_write_requires_an_observed_level_before_another_step() {
    let writer = Writer::new(|_| Err(io::ErrorKind::PermissionDenied.into())).unwrap();
    let pending = writer.pending.clone();
    writer.submit(30).unwrap();
    drop(writer);
    assert!(pending.lock().unwrap().failed);
}

#[test]
fn successful_latest_target_supersedes_an_earlier_failure() {
    let (observed, sent) = channel();
    let writer = Writer::new(move |level| {
        observed.send(level).unwrap();
        if level == 1 {
            Err(io::ErrorKind::TimedOut.into())
        } else {
            Ok(())
        }
    })
    .unwrap();
    let pending = writer.pending.clone();
    writer.submit(1).unwrap();
    assert_eq!(sent.recv().unwrap(), 1);
    writer.submit(2).unwrap();
    drop(writer);
    assert_eq!(sent.recv().unwrap(), 2);
    assert!(!pending.lock().unwrap().failed);
}
