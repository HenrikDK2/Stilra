use super::*;

#[derive(Default)]
pub(crate) struct Feedback {
    presented: u16,
    discarded: u16,
}

impl Feedback {
    pub(super) fn complete(&mut self, tag: u8, presented: bool) {
        if presented {
            self.presented |= 1 << tag;
        } else {
            self.discarded |= 1 << tag;
        }
    }

    fn ready(&self, tags: &[u8]) -> Result<bool, String> {
        if let Some(tag) = tags.iter().find(|&&tag| self.discarded & (1 << tag) != 0) {
            return Err(format!("required frame {tag} was discarded"));
        }

        Ok(tags.iter().all(|&tag| self.presented & (1 << tag) != 0))
    }
}

pub(super) fn wait(
    queue: &mut EventQueue<Client>,
    client: &mut Client,
    tags: &[u8],
) -> Result<(), Box<dyn std::error::Error>> {
    progress::until(queue, client, "presentation feedback", |state| {
        state.feedback.ready(tags)
    })
}

#[test]
fn reordered_presentations_and_discards_are_per_request() {
    let mut feedback = Feedback::default();
    feedback.complete(2, true);
    assert!(!feedback.ready(&[1, 2]).unwrap());
    feedback.complete(1, true);
    assert!(feedback.ready(&[1, 2]).unwrap());
    feedback.complete(4, false);
    feedback.complete(5, true);
    assert!(feedback.ready(&[5]).unwrap());
    assert!(feedback.ready(&[4, 5]).is_err());
}
