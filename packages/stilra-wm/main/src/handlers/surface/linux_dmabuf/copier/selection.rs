//! Selected copier capabilities and the last extended table accepted from clients.
use super::{Copier, FORMATS, Feedback, Shared, feedback};
use std::{io, rc::Rc};
use wayland_server::Resource;

pub(in crate::handlers::surface::linux_dmabuf) struct Selected<D> {
    pub(super) device: Rc<D>,
    pub(super) feedback: Option<Shared>,
}

impl<D> Copier<D> {
    pub(in crate::handlers::surface::linux_dmabuf) fn unavailable(&self) -> bool {
        self.tried && self.selected.is_none()
    }

    pub(super) fn available_feedback(&self) -> Option<&Feedback> {
        self.selected
            .as_ref()
            .and_then(|selected| selected.feedback.as_deref())
    }

    pub(in crate::handlers::surface::linux_dmabuf) fn accepted_formats(
        &self,
    ) -> &[([u8; 4], u64, u32)] {
        self.accepted.as_ref().map_or(FORMATS, |f| &f.formats)
    }

    /// A loss permits a later preparation to reopen the copier.
    pub(crate) fn reset(&mut self) {
        if self.selected.is_none() {
            self.tried = false;
        }
    }

    pub(in crate::handlers::surface::linux_dmabuf) fn prepare_with(
        &mut self,
        open: impl FnOnce() -> io::Result<Selected<D>>,
    ) -> io::Result<bool> {
        if self.tried {
            return Ok(false);
        }

        self.select_with(open)?;
        Ok(true)
    }

    pub(super) fn reconsider_with(
        &mut self,
        open: impl FnOnce() -> io::Result<Selected<D>>,
    ) -> io::Result<bool> {
        self.select_with(open)?;
        Ok(true)
    }

    fn select_with(&mut self, open: impl FnOnce() -> io::Result<Selected<D>>) -> io::Result<()> {
        self.tried = true;
        let selected = open()?;

        // Keep only the last extended acceptance table through a temporary
        // loss or linear fallback. Current advertisement belongs to `selected`.
        if let Some(feedback) = &selected.feedback {
            self.accepted = Some(feedback.clone());
        }

        self.selected = Some(selected);
        self.send_feedback();

        Ok(())
    }

    pub(super) fn failed_device(&mut self, origin: &Rc<D>) -> bool {
        let Some(selected) = &self.selected else {
            return false;
        };

        // Copies keep their source device alive across selection changes.
        // A late error on that old device must not discard the replacement.
        if !Rc::ptr_eq(&selected.device, origin) {
            return true;
        }

        if self
            .selected
            .take()
            .is_some_and(|selected| selected.feedback.is_some())
        {
            self.send_feedback();
        }
        false
    }

    fn send_feedback(&mut self) {
        let Some(feedback) = (self.selected.as_ref())
            .and_then(|selected| selected.feedback.as_deref())
            .or(self.linear.as_deref())
        else {
            return;
        };

        for obj in &self.listeners {
            if obj.is_alive() {
                feedback.send(obj.clone());
            }
        }

        // A new table renumbers the formats: surfaces earn their tranche again.
        for watch in &mut self.watches {
            watch.reset();

            if watch.obj.is_alive() {
                feedback.send(watch.obj.clone());
            }
        }
    }

    /// The table clients currently see: the extended one, else the linear one.
    pub(in crate::handlers::surface::linux_dmabuf) fn table<'a>(
        &'a self,
        linear: &'a Feedback,
    ) -> &'a Feedback {
        self.available_feedback().unwrap_or(linear)
    }

    pub(in crate::handlers::surface::linux_dmabuf) fn initial_feedback(
        &self,
        obj: feedback::ZwpLinuxDmabufFeedbackV1,
        linear: &Feedback,
    ) {
        self.available_feedback().unwrap_or(linear).send(obj);
    }
}
