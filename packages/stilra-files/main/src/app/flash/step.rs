use super::{Progress, Target};

pub(super) enum Step<T = Target> {
    Pick,
    Confirm(T),
    Active(T, Option<Progress>),
    Cancelling,
    Finished(Option<T>, String),
    Ejecting(T),
}

impl<T: Clone> Step<T> {
    pub(super) fn waiting_for_ack(&self) -> bool {
        matches!(self, Self::Cancelling)
    }

    /// Dialog cancellation and close wait for the same worker acknowledgement.
    pub(super) fn cancel_writer(&mut self, cancel: impl FnOnce()) -> bool {
        if matches!(self, Self::Active(..) | Self::Ejecting(_)) {
            cancel();
            *self = Self::Cancelling;
        }
        self.waiting_for_ack()
    }

    pub(super) fn finish(&mut self, label: String) {
        let target = match self {
            Self::Active(target, _) | Self::Ejecting(target) => Some(target.clone()),
            _ => None,
        };
        *self = Self::Finished(target, label);
    }
}

#[test]
fn close_waits_for_ack_during_writing_verification_and_eject() {
    let progress = |verifying| {
        Some(Progress {
            verifying,
            bytes: 5,
            total: 10,
            elapsed: Default::default(),
        })
    };
    for mut step in [
        Step::Active((), progress(false)),
        Step::Active((), progress(true)),
        Step::Ejecting(()),
    ] {
        let mut requests = 0;
        assert!(step.cancel_writer(|| requests += 1));
        assert!(step.cancel_writer(|| requests += 1));
        assert_eq!(requests, 1);
        assert!(step.waiting_for_ack());
        step.finish("Cancelled".into());
        assert!(!step.waiting_for_ack());
        assert!(!step.cancel_writer(|| panic!("already finished")));
    }
}
