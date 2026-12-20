use stilra_app::ui::Rect;

pub(in crate::app) enum ScrollPaint {
    Redraw,
    Copy {
        pending: bool,
        presented: Option<(Rect, i32)>,
    },
}

impl ScrollPaint {
    pub fn from_env() -> Self {
        if stilra_sys::test_var!("WM_FILES_SCROLL").is_some_and(|mode| mode == "redraw") {
            Self::Redraw
        } else {
            Self::Copy {
                pending: false,
                presented: None,
            }
        }
    }

    pub(super) fn copying(&self, drop: Option<Rect>) -> bool {
        drop.is_none() && matches!(self, Self::Copy { .. })
    }

    pub(in crate::app) fn record_painted(&mut self, updated: Option<(Rect, i32)>) {
        if let Self::Copy { pending, presented } = self {
            *pending = false;
            *presented = updated;
        }
    }

    pub(in crate::app) fn clear_if_noop(
        &mut self,
        damage_empty: bool,
        viewport: bool,
        current: (Rect, i32),
    ) {
        if let Self::Copy { pending, presented } = self
            && damage_empty
            && !viewport
            && *presented == Some(current)
        {
            *pending = false;
        }
    }
}

pub(super) struct PaintOutcome {
    pub slots: Option<usize>,
    pub viewport: bool,
    pub copy_scroll: Option<(Rect, i32)>,
}
