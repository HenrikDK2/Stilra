//! Popup body painting, body fitting and positioner setup.

use super::*;

impl Detail {
    pub(super) fn paint(
        self,
        painter: &mut Painter,
        content: &mut Content,
        data: &mut crate::dashboard::details::DetailData<'_>,
        (visible, body): (Rect, Rect),
        sample: u64,
    ) {
        if self == Detail::ZeroTier {
            data.zerotier.paint(
                &mut painter.widgets(&mut content.text, &content.config.theme),
                body,
                visible,
            );
        } else if self == Detail::Live {
            crate::dashboard::paint::live_popover(
                painter,
                content,
                (visible, body),
                data.live,
                sample,
            );
        } else if let (Detail::AppMenu(_), Some(menu)) = (self, data.menu.as_deref_mut()) {
            painter.set_clip(painter.clip().intersection(body));
            crate::rail::paint::app_menu(painter, body, menu, content, sample);
        } else if let (Detail::AppTip(_), Some(tip)) = (self, data.tip) {
            crate::dashboard::paint::app_tip(painter, content, tip, visible);
        } else if let (Detail::Previews(_), Some(previews)) = (self, data.previews) {
            let mut brush = painter.widgets(&mut content.text, &content.config.theme);
            previews.paint(&mut brush, &mut content.icons, sample);
        } else if self == Detail::Calendar {
            crate::dashboard::paint::calendar_popup(
                painter,
                content,
                data.calendar,
                (visible, body),
                sample,
            );
        } else {
            crate::dashboard::paint::detail(painter, body, self, content, data.desktop);
        }
    }
}

impl Popup {
    /// ZeroTier's own disclosure shortens the page it reserves; the popup height
    /// change animates underneath it.
    pub(super) fn fit_body(
        body: &mut Rect,
        clip: &mut Option<clip::PanelClip>,
        (surface, size): (&WlSurface, (i32, i32)),
        (fit, detail): (i32, Detail),
        data: &crate::dashboard::details::DetailData<'_>,
    ) {
        let shrink = if detail == Detail::Live {
            0
        } else {
            data.zerotier.reserved_height() - data.zerotier.height()
        };

        if let Some(clip) = clip {
            body.height = clip.apply(surface, size, fit - shrink);
        }

        if matches!(detail, Detail::AppMenu(_)) {
            body.height = body.height.min(fit);
        }
    }
}

impl Screen {
    pub(super) fn positioner(
        shell: &xdg_wm_base::XdgWmBase,
        queue: &QueueHandle<State>,
        detail: Detail,
        anchor: Rect,
        (width, height): (i32, i32),
    ) -> xdg_positioner::XdgPositioner {
        let position = shell.create_positioner(queue, ());
        position.set_size(width, height);
        position.set_anchor_rect(anchor.x, anchor.y, anchor.width, anchor.height);

        if matches!(detail, Detail::AppMenu(_)) {
            position.set_anchor(xdg_positioner::Anchor::TopRight);
            position.set_gravity(xdg_positioner::Gravity::BottomRight);
        } else {
            position.set_anchor(xdg_positioner::Anchor::Right);
            position.set_gravity(xdg_positioner::Gravity::Right);
        }

        position.set_offset(0, detail.vertical_offset(height, anchor));
        position.set_constraint_adjustment(
            xdg_positioner::ConstraintAdjustment::SlideY
                | xdg_positioner::ConstraintAdjustment::ResizeX,
        );

        position
    }

    /// Whether the open popup already has this detail, anchor and requested size.
    pub(super) fn popup_unchanged(&self, anchor: Option<Rect>, size: (i32, i32)) -> bool {
        self.popup
            .as_ref()
            .map(|popup| (popup.detail, popup.anchor, popup.requested))
            == self
                .detail
                .zip(anchor)
                .map(|(detail, anchor)| (detail, anchor, size))
    }
}
