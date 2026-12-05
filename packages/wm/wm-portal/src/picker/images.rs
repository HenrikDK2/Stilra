//! Thumbnail pixels the picker draws, keyed by what they show.
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Subject {
    Window(u32),
    Output(String),
}

pub use stilra_image::Image;

#[derive(Default)]
pub struct Images {
    images: HashMap<Subject, Image>,
}

impl Images {
    pub fn get(&self, subject: &Subject) -> Option<&Image> {
        self.images.get(subject)
    }

    pub fn set(&mut self, subject: Subject, image: Image) {
        self.images.insert(subject, image);
    }

    pub fn forget(&mut self, subject: &Subject) {
        self.images.remove(subject);
    }
}
