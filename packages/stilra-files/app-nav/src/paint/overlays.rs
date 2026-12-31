use stilra_app::{
    ui::{Brush, Damage, Text, Theme},
    wl::Error,
};

use files_app_state::window::ConfirmationContent;

use crate::app::{
    flash::{Flash, TargetHit},
    layout::Layout,
    network::Network,
    ops_ui::{self, Layer, Operations},
    picker::{self, Picker},
    window::Window,
};

type Modals<'a> = (&'a Operations, &'a Flash, Option<&'a Picker>, &'a Network);
type Tints<'a, O, D, C> = (&'a O, &'a D, &'a C);

pub(super) fn paint_modals<O, D, C>(
    brush: &mut Brush,
    (layout, layer): (Layout, Layer),
    (ops, flash, picker, network): Modals<'_>,
    (operation, drive, chooser): Tints<'_, O, D, C>,
) where
    O: Fn(ops_ui::Target) -> f32,
    D: Fn(TargetHit) -> f32,
    C: Fn(picker::Target) -> f32,
{
    ops.paint_overlay(brush, layout, layer, operation);
    flash.paint(brush, layout, layer, drive);

    if let Some(picker) = picker {
        picker.paint_modal(brush, layout.full, layout.dialog, layer, chooser);
    }

    network.paint(brush, layout.full, layout.dialog, layer);
}

/// The main surface state the glass layer is painted from.
pub(super) struct Glass<'a> {
    pub layout: Layout,
    pub text: &'a mut Text,
    pub theme: &'a Theme,
    pub damage: &'a mut Damage,
}

/// Paint the operation sheet, else the open modals' cards, on the glass layer.
pub(super) fn paint_glass<W: files_app_state::window::WaylandPaint, O, D, C>(
    window: &mut Window<W>,
    glass: Glass<'_>,
    modals: Modals<'_>,
    tints: Tints<'_, O, D, C>,
) -> Result<(bool, Layer), Error>
where
    O: Fn(ops_ui::Target) -> f32,
    D: Fn(TargetHit) -> f32,
    C: Fn(picker::Target) -> f32,
{
    let Glass {
        layout,
        text,
        theme,
        damage,
    } = glass;
    let (ops, flash, picker, network) = modals;
    let open = ops.overlay() || flash.open() || picker.is_some_and(Picker::modal) || network.open();
    let draw = |brush: &mut Brush| paint_modals(brush, (layout, Layer::Card), modals, tints);
    let draw: Option<&dyn Fn(&mut Brush)> = open.then_some(&draw);

    let before = window.overlay_layer;
    let content = ConfirmationContent {
        layout,
        text,
        theme,
    };
    let painted = window.paint_confirmations(ops, content, tints.0, draw)?;

    // A card falling back to the main surface needs a complete repaint.
    if before == Layer::Scrim && painted.1 != Layer::Scrim {
        damage.add(layout.full);
    }

    Ok(painted)
}
