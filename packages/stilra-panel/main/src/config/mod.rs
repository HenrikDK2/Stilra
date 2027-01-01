pub use panel_session::config::*;
use stilra_ui::Text;

impl crate::State {
    /// Applies a reloaded config: icon theme, fonts, then per-screen damage.
    pub(crate) fn apply_config(&mut self, content: &mut crate::Content, next: Config) {
        content.use_icon_theme(&next.icon_theme);

        if next == content.config {
            return;
        }

        if next.font != content.config.font || next.mono != content.config.mono {
            content.text = Text::new(&next.font, &next.mono);
            self.field_text = Some(Text::new(&next.font, &next.mono));
        }

        for (_, screen) in self.screens.iter_mut() {
            screen.reload(&next, &content.config)
        }

        self.desktop.changed |= next.dock != content.config.dock;
        if let Some(pins) = &mut self.pins {
            pins.stale |= next.dock != content.config.dock;
        }

        content
            .services
            .set_mic_cue(next.mic_mute_sound == MicSound::On);

        if next.tray != content.config.tray {
            content.services.set_tray(next.tray);
        }

        content.config = next;
    }
}
