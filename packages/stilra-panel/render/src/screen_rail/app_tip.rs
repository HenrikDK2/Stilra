use crate::Screen;
use panel_dashboard::Detail;
use panel_rail::{Content, previews::Previews};
use panel_rail_tray::{
    app_tip::{Tip, indicator_tip, is_tip_widget, preview_corridor_contains},
    widgets::Kind,
};
use panel_session::Desktop;

impl Screen {
    pub fn keep_preview_on_rail(&self, index: Option<usize>) -> bool {
        let Some(Detail::Previews(anchor)) = self.detail else {
            return false;
        };

        self.previews.is_some()
            && !index.is_some_and(|index| {
                index != anchor
                    && self
                        .rail
                        .as_ref()
                        .is_some_and(|rail| matches!(rail.widgets[index].kind, Kind::Dock(_)))
            })
    }

    pub fn preview_hovered(&self, on_popup: bool, position: (f64, f64), anchor: usize) -> bool {
        if on_popup {
            return self
                .popup
                .as_ref()
                .is_some_and(|popup| popup.detail == Detail::Previews(anchor));
        }

        preview_corridor_contains(self.rail.as_ref(), anchor, position)
    }

    pub fn tip_hovered(&mut self, index: Option<usize>) {
        let tile = index
            .filter(|&index| {
                self.rail
                    .as_ref()
                    .is_some_and(|rail| is_tip_widget(rail.widgets[index].kind))
            })
            .filter(|_| self.app_menu.is_none() && self.drawer.is_none());

        if self.tip.hover == tile {
            return;
        }

        self.tip.hover = tile;
        self.tip.arm = true;
        self.close_tip();
    }

    pub fn close_tip(&mut self) {
        if matches!(self.detail, Some(Detail::AppTip(_) | Detail::Previews(_))) {
            self.detail = None;
        }

        self.previews = None;
    }

    pub fn refresh_tip(&mut self, content: &Content) {
        let Some(Detail::AppTip(index)) = self.detail else {
            return;
        };

        let Some(kind) = self
            .rail
            .as_ref()
            .and_then(|rail| rail.widgets.get(index))
            .map(|widget| widget.kind)
        else {
            return;
        };

        let Some((name, description)) = self
            .tray_tip(index)
            .map(|(name, description)| (name.into(), description.into()))
            .or_else(|| indicator_tip(kind, &content.config, &content.services, &content.clock))
        else {
            return;
        };

        if self
            .tip
            .shown
            .as_ref()
            .is_some_and(|tip| tip.name != name || tip.description != description)
        {
            self.tip.shown = Some(Tip { name, description });

            if let Some(popup) = &mut self.popup {
                popup.dirty = true;
            }
        }
    }

    pub fn show_tip(&mut self, content: &Content, desktop: &Desktop, previews: bool) {
        let Some(index) = self.tip.hover.filter(|_| self.detail.is_none()) else {
            return;
        };

        let Some(rail) = &self.rail else { return };
        let Some(widget) = rail.widgets.get(index) else {
            self.tip.hover = None;
            return;
        };

        if let Some((name, description)) = self
            .tray_tip(index)
            .map(|(name, description)| (name.into(), description.into()))
            .or_else(|| {
                indicator_tip(
                    widget.kind,
                    &content.config,
                    &content.services,
                    &content.clock,
                )
            })
            && (!name.trim().is_empty() || !description.trim().is_empty())
        {
            self.tip.shown = Some(Tip { name, description });
            self.detail = Some(Detail::AppTip(index));
            return;
        }

        let Some(app) = rail.app_at(index) else {
            return;
        };

        let running = matches!(widget.kind, Kind::Dock(windows) if windows.count > 0);

        if previews && running {
            let windows = desktop.app_windows(&app.ids);

            if !windows.is_empty() {
                self.previews = Some(Previews::new(app.key.clone(), windows));
                self.detail = Some(Detail::Previews(index));
                return;
            }
        }

        if !running {
            return;
        }

        self.tip.shown = Some(Tip {
            name: app.name.clone(),
            description: String::new(),
        });
        self.detail = Some(Detail::AppTip(index));
    }
}
