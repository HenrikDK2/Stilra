use super::{
    ActiveField, ControlFlow, Frame, Input, Menu, MenuExit, PointerHit, PointerPaint, Result, Size,
    TextStorage,
};

use stilra_sys::peercred::PeerProcess;

impl Menu<'_> {
    /// Return a handle to the compositor after the menu closes.
    pub fn run<M, L>(
        self,
        model: &mut M,
        layout: impl Fn(Size) -> L,
        input: (
            impl FnMut(&mut M, Input, &L),
            impl Fn(&M, &L, f64, f64) -> PointerHit<usize>,
        ),
        mut update: impl FnMut(&mut M) -> ControlFlow<(), bool>,
        mut paint: impl FnMut(&M, &mut stilra_ui::Brush, &L, PointerPaint<'_>),
    ) -> Result<Option<PeerProcess>> {
        self.run_inner(
            model,
            layout,
            input,
            |model, _| {
                update(model)
                    .map_continue(|dirty| (dirty, None))
                    .map_break(|()| MenuExit::Dismiss)
            },
            (
                |model, brush, layout, _, pointer| paint(model, brush, layout, pointer),
                None::<fn(&mut M, Option<Input>) -> Option<ActiveField<'_>>>,
            ),
        )
        .map(|(compositor, _)| compositor)
    }

    /// Run a dialog with credential fields. The accessor can move focus on pointer
    /// input before returning an edit, its focus state and its clipboard export policy.
    pub fn run_edit<M, L>(
        self,
        model: &mut M,
        layout: impl Fn(Size) -> L,
        input: (
            impl FnMut(&mut M, Input, &L),
            impl Fn(&M, &L, f64, f64) -> PointerHit<usize>,
        ),
        mut update: impl FnMut(&mut M) -> ControlFlow<(), bool>,
        (paint, field): (
            impl FnMut(&M, &mut stilra_ui::Brush, &L, bool, PointerPaint<'_>),
            impl FnMut(&mut M, Option<Input>) -> Option<ActiveField<'_>>,
        ),
    ) -> Result<Option<PeerProcess>> {
        self.run_edit_timed(
            model,
            layout,
            input,
            |model, _| {
                update(model)
                    .map_continue(|dirty| (dirty, None))
                    .map_break(|()| MenuExit::Dismiss)
            },
            (paint, field),
        )
        .map(|(compositor, _)| compositor)
    }

    /// Run an editable menu with deadline-driven updates. Returns the compositor
    /// handle and a fresh activation token when the selected action requests one.
    /// The update callback receives current modifiers, including releases between key presses.
    pub fn run_edit_timed<M, L, B: TextStorage>(
        self,
        model: &mut M,
        layout: impl Fn(Size) -> L,
        input: (
            impl FnMut(&mut M, Input, &L),
            impl Fn(&M, &L, f64, f64) -> PointerHit<usize>,
        ),
        update: impl FnMut(&mut M, stilra_wlclient::KeyMods) -> Frame,
        (paint, field): (
            impl FnMut(&M, &mut stilra_ui::Brush, &L, bool, PointerPaint<'_>),
            impl FnMut(&mut M, Option<Input>) -> Option<ActiveField<'_, B>>,
        ),
    ) -> Result<(Option<PeerProcess>, Option<String>)> {
        self.run_inner(model, layout, input, update, (paint, Some(field)))
    }
}
