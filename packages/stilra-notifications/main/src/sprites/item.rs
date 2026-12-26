use crate::body::spans;
use stilra_notifications::Notification;
use stilra_ui::text::spans::Span;
type Thumbnail<'a> = (u32, u32, usize, bool, std::borrow::Cow<'a, [u8]>);
#[derive(PartialEq)]
pub(super) struct Item<'a> {
    app: String,
    body: String,
    spans: Vec<Span>,
    image: Option<Thumbnail<'a>>,
    progress: Option<u8>,
}

impl Item<'_> {
    pub(super) fn into_owned(self) -> Item<'static> {
        Item {
            app: self.app,
            body: self.body,
            spans: self.spans,
            progress: self.progress,
            image: self
                .image
                .map(|(w, h, s, a, p)| (w, h, s, a, std::borrow::Cow::Owned(p.into_owned()))),
        }
    }
}
pub(super) fn item_key(item: &Notification) -> Item<'_> {
    Item {
        app: item.app.clone(),
        body: item.body.clone(),
        spans: spans(item),
        image: item.image.as_ref().map(|image| {
            let (width, height) = (image.width, image.height);
            (
                width,
                height,
                image.stride,
                image.alpha,
                std::borrow::Cow::Borrowed(image.pixels.as_slice()),
            )
        }),
        progress: item.progress,
    }
}

#[test]
fn sprite_lookup_borrows_pixels_and_invalidates_changed_bytes() {
    let history = crate::slide_fixture::thumbnail();
    let item = history.toasts().next().unwrap();
    let image = item.image.as_ref().unwrap();
    let key = item_key(item);
    let pixels = &key.image.as_ref().unwrap().4;
    assert_eq!(pixels.as_ptr(), image.pixels.as_ptr());
    let mut stored = key.into_owned();
    assert!(stored == item_key(item));
    stored.image.as_mut().unwrap().4.to_mut()[0] ^= 1;
    assert!(stored != item_key(item));
}
