use super::ThumbnailSubject;
use crate::pixels::Pixels as Image;
use std::collections::HashMap;

/// Latest thumbnail for each picker subject.
///
/// ```text
/// use stilra_share_protocol::picker::{ThumbnailSubject, Thumbnails};
///
/// let thumbnails = Thumbnails::default();
/// assert!(thumbnails.get(&ThumbnailSubject::Window(1)).is_none());
/// ```
#[derive(Default)]
pub struct Thumbnails(HashMap<ThumbnailSubject, Image>);

impl Thumbnails {
    pub fn get(&self, subject: &ThumbnailSubject) -> Option<&Image> {
        self.0.get(subject)
    }

    pub fn set(&mut self, subject: ThumbnailSubject, image: Image) {
        self.0.insert(subject, image);
    }

    pub fn forget(&mut self, subject: &ThumbnailSubject) {
        self.0.remove(subject);
    }
}
