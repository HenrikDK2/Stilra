use super::*;
use stilra_sys::eventfd::EventFd;

#[test]
fn unplug_and_writer_completion_keep_one_terminal_outcome_in_both_dispatch_orders() {
    for cancel_first in [false, true] {
        let (queue, events) = mpsc::channel();
        let updates = Sender {
            queue,
            wake: Arc::new(EventFd::new(0, false).unwrap()),
        };
        let cancel = Cancel::new().unwrap();
        let mut outcome = Completion::default();
        cancel.request(); // The mirror saw the target disappear while the writer was active.
        if cancel_first {
            assert!(!outcome.cancel(&updates, true));
            assert!(events.try_recv().is_err());
        }

        outcome.written(&updates, Ok(()), true, &cancel);
        assert!(outcome.cancel(&updates, false));
        assert!(
            matches!(events.try_recv(), Ok(Update::Failed(message)) if message == "Target drive was unplugged")
        );
        assert!(events.try_recv().is_err());
    }
}

#[test]
fn a_completed_write_survives_late_cancellation_and_the_next_eject_can_reply() {
    let (queue, events) = mpsc::channel();
    let updates = Sender {
        queue,
        wake: Arc::new(EventFd::new(0, false).unwrap()),
    };
    let cancel = Cancel::new().unwrap();
    let mut outcome = Completion::default();
    outcome.written(&updates, Ok(()), false, &cancel);
    assert!(matches!(events.try_recv(), Ok(Update::Done)));
    assert!(outcome.cancel(&updates, false));
    assert!(events.try_recv().is_err());

    let mut eject = Completion::default();
    eject.send(&updates, Update::Ejected);
    assert!(matches!(events.try_recv(), Ok(Update::Ejected)));
}

#[test]
fn cancel_during_admission_of_an_eject_acknowledges_the_new_request() {
    let (queue, events) = mpsc::channel();
    let updates = Sender {
        queue,
        wake: Arc::new(EventFd::new(0, false).unwrap()),
    };
    let cancel = Cancel::new().unwrap();
    let mut outcome = Completion::default();
    outcome.written(&updates, Ok(()), false, &cancel);
    assert!(matches!(events.try_recv(), Ok(Update::Done)));

    cancel.request();
    assert!(!outcome.start(&cancel));
    assert!(outcome.cancel(&updates, false));
    assert!(matches!(events.try_recv(), Ok(Update::Cancelled)));
    assert!(outcome.cancel(&updates, false));
    assert!(events.try_recv().is_err());
}
