//! Declares the rail widgets that take part in desktop layout changes.

use super::Screen;
use crate::{
    rail::widgets::{Kind, Plan, Rail},
    session::desktop::Desktop,
    status::services::Services,
};

use stilra_ui::{
    Rect,
    retained::{Repaint, Widget},
};

#[derive(PartialEq)]
enum Id<'a> {
    Workspace(usize),
    App(&'a str),
    Fixed(usize),
    Separator,
}

#[derive(PartialEq)]
struct Appearance {
    kind: Kind,
    pointer: stilra_ui::interact::State,
    focused: bool,
}

impl Screen {
    pub fn update_desktop(
        &mut self,
        plan: &Plan,
        desktop: &Desktop,
        services: &Services,
        measure: bool,
    ) {
        let Some(mut old) = self.rail.take() else {
            return;
        };

        if old.plan.numbers.len() == plan.numbers.len() && old.plan.apps == plan.apps {
            old.update_desktop(&plan.numbers, desktop, &mut self.dirty);
            self.rail = Some(old);
            return;
        }

        let started = measure.then(std::time::Instant::now);
        let mut next = Rail::new(self.logical.1 as i32, plan.clone(), desktop, services);
        next.set_live(
            self.live_count,
            self.detail == Some(crate::dashboard::popup::Detail::Live),
        );
        self.tip_hovered(None);
        let widgets = next.widgets.len();
        let mut dirty = vec![false; widgets + 1];
        dirty.extend_from_slice(&self.dirty[old.widgets.len() + 1..]);
        dirty[0] = self.dirty[0];

        if !dirty[0] {
            let mut separator_dirty = false;
            self.reflow.layout(
                &mut self.pixels,
                &layout(&old),
                &layout(&next),
                |index| self.dirty.get(index + 1).is_none_or(|&dirty| !dirty),
                |index| {
                    if index < widgets {
                        dirty[index + 1] = true;
                    } else {
                        separator_dirty = true;
                    }
                },
            );

            if separator_dirty {
                self.reflow.expose(next.separator);
            }
        }

        self.dirty = dirty;
        self.rail = Some(next);

        if let Some(started) = started {
            eprintln!("rail-layout {}", started.elapsed().as_nanos());
        }
    }
}

pub(super) fn repaint(width: i32, height: i32, scale: stilra_ui::Scale) -> Repaint {
    let mut repaint = Repaint::default().with_copy_strip(Rect::new(0, 0, 72, height));
    repaint.configure(width, height, scale, 0);

    repaint
}

fn layout(rail: &Rail) -> Vec<Widget<Id<'_>, Appearance>> {
    let fixed_start = rail.dock_start() + rail.plan.apps.len();
    let mut widgets: Vec<_> = rail
        .widgets
        .iter()
        .enumerate()
        .map(|(index, widget)| {
            let id = if let Some(number) = rail.workspace_at(index) {
                Id::Workspace(number)
            } else if let Some(app) = rail.app_at(index) {
                Id::App(&app.key)
            } else {
                Id::Fixed(index - fixed_start)
            };
            let focused = rail.focus.current() == Some(index);

            let bounds = if widget.invisible() {
                Rect::default()
            } else if matches!(widget.kind, Kind::Cell(_) | Kind::Dock(_)) && !focused {
                // The unfocused tiles paint inside their rect, except for the running mark.
                let mut bounds = widget.rect;

                if matches!(widget.kind, Kind::Dock(_)) {
                    bounds.width += bounds.x;
                    bounds.x = 0;
                }

                bounds
            } else {
                widget.paint_bounds()
            };

            Widget::new(
                id,
                Appearance {
                    kind: widget.kind,
                    pointer: stilra_ui::interact::State {
                        hover: rail.pointer.hovered() == Some(index),
                        ..Default::default()
                    },
                    focused,
                },
                bounds,
            )
        })
        .collect();
    widgets.push(Widget::new(
        Id::Separator,
        Appearance {
            kind: Kind::Hidden,
            pointer: Default::default(),
            focused: false,
        },
        rail.separator,
    ));

    widgets
}
