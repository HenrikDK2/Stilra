pub use panel_render::drawer::*;

impl crate::State {
    pub fn media_deadline(
        &mut self,
        services: &crate::status::services::Services,
        now: u64,
    ) -> Option<u64> {
        let mut deadline = None;
        for (_, screen) in self.screens.iter_mut() {
            if let Some(next) = screen.media_deadline(services, now) {
                deadline = Some(next);
            }
        }
        deadline
    }
}
