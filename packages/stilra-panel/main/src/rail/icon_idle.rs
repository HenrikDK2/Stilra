use crate::{Content, State};

impl State {
    pub(crate) fn load_icon(&mut self, content: &mut Content) {
        panel_render::icon_idle::load_icon(self.screens.iter_mut().map(|(_, s)| s), content);
    }

    pub(crate) fn settle_icons(&mut self, content: &mut Content) -> bool {
        let repaint =
            panel_render::icon_idle::share_preloaded_icons(self.screens.iter_mut(), content);
        panel_render::icon_idle::report_icons_idle(self.screens.iter().map(|(_, s)| s), content);
        repaint || content.icons.has_pending()
    }
}
