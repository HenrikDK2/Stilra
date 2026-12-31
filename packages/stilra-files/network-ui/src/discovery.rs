use files_ops::network::Location;

const WINDOW_NS: u64 = 30_000_000_000;
const INTERVAL_NS: u64 = 5_000_000_000;

pub struct Discovery {
    end: u64,
    next: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Wait,
    Refresh,
    Finished,
}

impl Discovery {
    pub fn start(location: &Location, now: u64) -> Option<Self> {
        location.is_discovery().then(|| Self {
            end: now.saturating_add(WINDOW_NS),
            next: None,
        })
    }

    pub fn complete(&mut self, now: u64) -> bool {
        if now >= self.end {
            self.next = None;
            return false;
        }

        self.next = Some(now.saturating_add(INTERVAL_NS).min(self.end));
        true
    }

    pub fn next_deadline(&self) -> Option<u64> {
        self.next
    }

    pub fn poll(&mut self, now: u64) -> Action {
        let Some(due) = self.next else {
            return Action::Wait;
        };
        if now < due {
            return Action::Wait;
        }

        self.next = None;
        if now >= self.end {
            Action::Finished
        } else {
            Action::Refresh
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::{Action, Discovery, INTERVAL_NS, Location, WINDOW_NS};

    #[test]
    fn only_advertisement_roots_start_discovery() {
        for uri in ["network:///", "wsdd:///", "dns-sd://local/"] {
            assert!(Discovery::start(&Location::parse(uri).unwrap(), 0).is_some());
        }
        for uri in ["smb:///", "smb://nas/", "smb://nas/shared"] {
            assert!(Discovery::start(&Location::parse(uri).unwrap(), 0).is_none());
        }
    }

    #[test]
    fn completed_snapshots_keep_refreshing_within_the_window() {
        let start = 1_000;
        let mut discovery = Discovery::start(&Location::root(), start).unwrap();
        assert!(discovery.complete(start));

        for snapshot in 1..6 {
            let due = start + snapshot * INTERVAL_NS;
            assert_eq!(discovery.next_deadline(), Some(due));
            assert_eq!(discovery.poll(due - 1), Action::Wait);
            assert_eq!(discovery.poll(due), Action::Refresh);
            assert_eq!(discovery.next_deadline(), None);
            assert_eq!(discovery.poll(due), Action::Wait);
            assert!(discovery.complete(due));
        }

        let end = start + WINDOW_NS;
        assert_eq!(discovery.next_deadline(), Some(end));
        assert_eq!(discovery.poll(end), Action::Finished);
        assert_eq!(discovery.next_deadline(), None);
        assert!(!discovery.complete(end));
    }

    #[test]
    fn slow_snapshots_schedule_from_completion_without_overlap() {
        let mut discovery = Discovery::start(&Location::root(), 0).unwrap();
        let late_first = 20_000_000_000;
        assert_eq!(discovery.next_deadline(), None);
        assert_eq!(discovery.poll(late_first), Action::Wait);
        assert!(discovery.complete(late_first));

        let next = late_first + INTERVAL_NS;
        assert_eq!(discovery.next_deadline(), Some(next));
        assert_eq!(discovery.poll(next), Action::Refresh);
        assert_eq!(discovery.poll(WINDOW_NS), Action::Wait);
        assert!(!discovery.complete(WINDOW_NS + 1));
        assert_eq!(discovery.next_deadline(), None);
    }

    #[test]
    fn delayed_wakeup_does_not_refresh_after_the_window() {
        let mut discovery = Discovery::start(&Location::root(), 0).unwrap();
        assert!(discovery.complete(0));
        assert_eq!(discovery.poll(WINDOW_NS + 1), Action::Finished);
        assert_eq!(discovery.next_deadline(), None);
    }
}
