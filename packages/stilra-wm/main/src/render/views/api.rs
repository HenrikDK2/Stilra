//! The declaration of [`ViewsState`].

use super::*;

/// Views behaviour of the compositor.
pub(crate) trait ViewsState: Sized {
    /// Draws `outputs` separately from now on. The first one keeps what `State` holds.
    fn split_views(&mut self, outputs: &[u32]);
    /// Forgets the monitor of `output`, whose planes are off. The last one that is left
    /// shows the whole desktop again.
    fn drop_view(&mut self, output: u32);
    /// The only monitor draws the whole desktop again.
    fn join_views(&mut self);
    /// Follows a change of the output layout: every monitor repaints its area.
    fn place_views(&mut self);
    /// Hands the damage of the desktop to the monitors that show it.
    fn deal_damage(&mut self);
    /// Runs `act` with the parts of the monitor of `output`. Without views, or when that
    /// monitor's turn it is already, that changes nothing.
    fn in_view<T>(&mut self, output: u32, act: impl FnOnce(&mut Self) -> T) -> T;
    /// Runs `act` once with the parts of each monitor, or once without views.
    fn every_view(&mut self, act: impl Fn(&mut Self));
    /// Like [`Self::in_view`], for a frame: the monitor gets images first when it has none.
    fn draw_view<T>(&mut self, output: u32, draw: impl FnOnce(&mut Self) -> T) -> io::Result<T>;
    fn enter_view(&mut self, index: usize);
    fn leave_view(&mut self, index: usize);
    /// The renderer is made for one monitor; another gets its images with its first frame.
    fn give_images(&mut self, index: usize) -> io::Result<()>;
    fn exchange(&mut self, index: usize);
    fn exchange_parts(&mut self, index: usize);
    /// The renderer is gone, and the images of every monitor with it.
    fn forget_view_images(&mut self);
}
