//! How an overlay presents its surface.

use super::place::TopPlacement;
use stilra_wlclient::{Size, layer::LayerBuilder};

#[derive(Clone, Copy)]
pub(super) struct WindowDialog {
    pub size: Size,
    pub drag: stilra_ui::Rect,
}

pub(super) enum Role<'a> {
    Layer(LayerBuilder<'a>),
    Proportional(TopPlacement<'a>),
    Dialog {
        name: &'a str,
        title: &'a str,
        dialog: WindowDialog,
    },
}
