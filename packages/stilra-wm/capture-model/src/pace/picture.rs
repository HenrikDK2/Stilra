//! What one slot write shows, read from its stream.

use super::Delivery;
use crate::{cursor::Draw, stream::Stream};
use wm_capture::slot::{self, Picture, covered};
use wm_core_api::layout::Rect;
use wm_settings::config::ExcludeMode;

pub fn picture(
    stream: &Stream,
    delivery: &Delivery<'_>,
    bounds: Rect,
    stride: usize,
    cursor: Option<Draw>,
) -> Picture {
    let (mask, exclusion) = (delivery.mask, delivery.exclusion);
    let card = if delivery.locked {
        Some([0, 0, 0, 255])
    } else {
        slot::card(stream.shown).or_else(|| (exclusion == Some(ExcludeMode::Mask)).then_some(mask))
    };
    let blur = exclusion == Some(ExcludeMode::Blur);
    let covered = if card.is_none() && !blur {
        covered::project(stream.placement, Some(bounds), delivery.covered)
    } else {
        Vec::new()
    };

    Picture {
        placement: stream.placement,
        bounds,
        card,
        mask,
        blur,
        covered,
        scaler: stream.scaler.clone(),
        stride,
        cursor,
    }
}
