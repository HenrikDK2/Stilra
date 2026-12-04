use super::{Card, field, invalid, word};
use std::io::{self, Read};
impl Card {
    pub fn read_events<'a>(&self, buf: &'a mut [u8]) -> io::Result<Events<'a>> {
        let n = self.file.as_ref().read(buf)?;
        Ok(Events(&buf[..n]))
    }
}
// drm/drm.h, drm_event and drm_event_vblank; unknown records are skipped by length.
pub struct Events<'a>(&'a [u8]);
#[derive(Debug)]
pub struct FlipEvent {
    pub page_flip: bool,
    pub user_data: u64,
    pub seconds: u32,
    pub microseconds: u32,
    pub sequence: u32,
    pub crtc: u32,
}

impl Iterator for Events<'_> {
    type Item = io::Result<FlipEvent>;
    fn next(&mut self) -> Option<Self::Item> {
        while !self.0.is_empty() {
            let bytes = std::mem::take(&mut self.0);
            let record = (|| {
                let kind = word(bytes, 0)?;
                let length = word(bytes, 4)? as usize;
                if length < 8 {
                    return Err(invalid());
                }
                let (r, tail) = bytes.split_at_checked(length).ok_or_else(invalid)?;
                self.0 = tail;
                if kind != 1 && kind != 2 {
                    return Ok(None);
                }
                Ok(Some(FlipEvent {
                    page_flip: kind == 2,
                    user_data: u64::from_ne_bytes(field(r, 8)?),
                    seconds: word(r, 16)?,
                    microseconds: word(r, 20)?,
                    sequence: word(r, 24)?,
                    crtc: word(r, 28)?,
                }))
            })();
            if let Some(event) = record.transpose() {
                return Some(event);
            }
        }
        None
    }
}
