//! Administrative approval can block. Never occupy a listing or file-operation
//! worker, queue another prompt, or keep a second copy of the password.
use super::{Lane, Lanes, PathBuf, Reply};
use crate::devices::sharing::{self, Action, SecretInput};

#[derive(Default)]
pub(super) struct Sharing {
    lane: Option<Lane<Request>>,
    busy: bool,
}

enum Request {
    Share(u64, PathBuf, Box<Action>, Vec<String>),
    Password(u64, SecretInput),
}

impl Request {
    fn run(self) -> Reply {
        match self {
            Self::Share(token, path, action, hidden) => {
                let result = sharing::perform(&path, &action, &hidden);
                Reply::Sharing(token, path, action, Box::new(result))
            }
            Self::Password(token, input) => {
                Reply::SambaPassword(token, stilra_samba_admin::client_password::set(input))
            }
        }
    }
}

impl Lanes {
    pub fn share(
        &mut self,
        token: u64,
        path: PathBuf,
        action: Action,
        hidden: Vec<String>,
    ) -> bool {
        self.submit_share(Request::Share(token, path, Box::new(action), hidden))
    }

    pub fn samba_password(&mut self, token: u64, input: SecretInput) -> bool {
        self.submit_share(Request::Password(token, input))
    }

    fn submit_share(&mut self, request: Request) -> bool {
        if self.sharing.busy {
            return false;
        }
        if self.sharing.lane.is_none() {
            self.sharing.lane = self.workers.lane("files-sharing", 1, Request::run).ok();
        }
        self.sharing.busy = self
            .sharing
            .lane
            .as_ref()
            .is_some_and(|lane| lane.submit(request).is_ok());
        self.sharing.busy
    }

    /// Release admission even if the dialog that submitted the request closed.
    pub fn sharing_finished(&mut self) {
        self.sharing.busy = false;
    }
}

#[test]
fn sharing_allows_one_prompt_until_the_matching_reply_is_processed() {
    use std::{os::fd::AsFd, sync::Arc, time::Duration};
    use stilra_sys::inotify::DirectoryWatch;

    let watch = Arc::new(DirectoryWatch::new(&[]).unwrap());
    let (mut lanes, replies) = Lanes::new(watch).unwrap();
    assert!(lanes.sharing.lane.is_none());
    assert!(lanes.share(42, "/".into(), Action::Inspect, vec![]));
    assert!(!lanes.samba_password(43, SecretInput::new(16)));
    assert!(stilra_sys::event::wait_readable(replies.as_fd(), Duration::from_secs(5)).unwrap());
    let mut received = false;
    replies
        .drain(|reply| {
            let Reply::Sharing(42, path, action, result) = reply else {
                panic!("unexpected reply")
            };
            assert_eq!(path, PathBuf::from("/"));
            assert_eq!(*action, Action::Inspect);
            assert_eq!(*result, Err(sharing::Error::InvalidFolder));
            received = true;
        })
        .unwrap();
    assert!(received);
    assert!(!lanes.share(44, "/".into(), Action::Inspect, vec![]));
    lanes.sharing_finished();
    assert!(lanes.share(45, "/".into(), Action::Inspect, vec![]));
}
