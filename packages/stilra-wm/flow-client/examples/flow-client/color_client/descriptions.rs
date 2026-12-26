//! A sync reply does not guarantee image-description readiness.
use super::*;
use wayland_client::EventQueue;

type Answer = Result<u32, String>;
pub(super) type Replies = Vec<(image::WpImageDescriptionV1, Answer)>;

fn take<T: PartialEq>(replies: &mut Vec<(T, Answer)>, wanted: &T) -> Option<Answer> {
    let index = replies.iter().position(|(id, _)| id == wanted)?;
    Some(replies.swap_remove(index).1)
}

impl Probe {
    pub(super) fn ready(
        &mut self,
        queue: &mut EventQueue<Self>,
        image: &image::WpImageDescriptionV1,
    ) -> Result<u32, Box<dyn std::error::Error>> {
        loop {
            if let Some(reply) = take(&mut self.descriptions, image) {
                return Ok(reply?);
            }

            queue.blocking_dispatch(self)?;
        }
    }
}

impl Dispatch<image::WpImageDescriptionV1, ()> for Probe {
    fn event(
        state: &mut Self,
        object: &image::WpImageDescriptionV1,
        event: image::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let reply = match event {
            image::Event::Ready { identity } => Ok(identity),
            other => Err(format!("image description unavailable: {other:?}")),
        };
        state.descriptions.push((object.clone(), reply));
    }
}

#[test]
fn deferred_descriptions_keep_their_own_result() {
    let mut replies = vec![(2, Ok(77))];
    assert_eq!(take(&mut replies, &1), None);
    replies.push((1, Err("failed".into())));
    assert_eq!(take(&mut replies, &1), Some(Err("failed".into())));
    assert_eq!(take(&mut replies, &2), Some(Ok(77)));
    assert!(replies.is_empty());
}
