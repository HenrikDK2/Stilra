//! Popup body painting, body fitting and positioner setup.

use super::*;

/// The revealed part of a popup and its whole body.
#[derive(Clone, Copy)]
pub(super) struct PopupArea {
    pub visible: Rect,
    pub body: Rect,
}

/// The surface a popup body is clipped on and the height it fits.
pub(super) struct FitTarget<'a> {
    pub surface: &'a WlSurface,
    pub size: (i32, i32),
    pub fit: i32,
    pub detail: Detail,
}

pub(super) fn paint_detail(
    detail: Detail,
    painter: &mut Painter,
    content: &mut Content,
    data: &mut crate::details::DetailData<'_>,
    area: PopupArea,
    sample: u64,
) {
    let PopupArea { visible, body } = area;
    if detail == Detail::ZeroTier {
        data.zerotier.paint(
            &mut painter.widgets(&mut content.text, &content.config.theme),
            body,
            visible,
        );
    } else if detail == Detail::Live {
        crate::dashboard_paint::live_popover(painter, content, (visible, body), data.live, sample);
    } else if let (Detail::AppMenu(_), Some(menu)) = (detail, data.menu.as_deref_mut()) {
        painter.set_clip(painter.clip().intersection(body));
        panel_rail::paint::app_menu(painter, body, menu, content, sample);
    } else if let (Detail::AppTip(_), Some(tip)) = (detail, data.tip) {
        crate::dashboard_paint::app_tip(painter, content, tip, visible);
    } else if let (Detail::Previews(_), Some(previews)) = (detail, data.previews) {
        let mut brush = painter.widgets(&mut content.text, &content.config.theme);
        previews.paint(&mut brush, &mut content.icons, sample);
    } else if detail == Detail::Calendar {
        crate::dashboard_paint::calendar_popup(
            painter,
            content,
            data.calendar,
            (visible, body),
            sample,
        );
    } else {
        crate::dashboard_paint::detail(painter, body, detail, content, data.desktop);
    }
}

impl Popup {
    /// ZeroTier's own disclosure shortens the page it reserves; the popup height
    /// change animates underneath it.
    pub(super) fn fit_body(
        body: &mut Rect,
        clip: &mut Option<PanelClip>,
        target: FitTarget<'_>,
        data: &crate::details::DetailData<'_>,
    ) {
        let FitTarget {
            surface,
            size,
            fit,
            detail,
        } = target;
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
    pub(super) fn positioner<S: crate::PanelQueue>(
        shell: &xdg_wm_base::XdgWmBase,
        queue: &QueueHandle<S>,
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

        position.set_offset(
            0,
            detail.vertical_offset(
                height,
                anchor,
                panel_dashboard_ui::live::popover::HEADER_CENTER,
            ),
        );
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
