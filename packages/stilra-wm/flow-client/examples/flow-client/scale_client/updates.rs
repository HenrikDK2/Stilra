//! Only configures of the same role supersede one another.
use super::Role;

type Rect = (i32, i32, i32, i32);

#[derive(Default)]
struct Surface {
    rect: Option<Rect>,
    scale: Option<u32>,
    serial: Option<u32>,
    redraw: bool,
}

#[derive(Default)]
pub(crate) struct Surfaces([Surface; 3]);

pub(super) struct Draw {
    pub rect: Rect,
    pub scale: u32,
    pub serial: Option<u32>,
}

impl Surfaces {
    pub(crate) fn configure(&mut self, role: Role, serial: u32, rect: Rect) {
        let surface = &mut self.0[role as usize];
        surface.rect = Some(rect);
        surface.serial = Some(serial);
        surface.redraw = true;
    }

    pub(crate) fn scale(&mut self, role: Role, scale: u32) {
        let surface = &mut self.0[role as usize];
        if surface.scale.unwrap_or(120) != scale {
            surface.scale = Some(scale);
            surface.redraw = surface.rect.is_some();
        }
    }

    pub(super) fn take(&mut self) -> Option<(Role, Draw)> {
        for role in [Role::Window, Role::Popup, Role::Layer] {
            let surface = &mut self.0[role as usize];
            if std::mem::take(&mut surface.redraw) {
                let draw = Draw {
                    rect: surface.rect?,
                    scale: surface.scale.unwrap_or(120),
                    serial: surface.serial.take(),
                };
                return Some((role, draw));
            }
        }

        None
    }
}

#[test]
fn independent_configures_and_scale_only_redraws() {
    let mut updates = Surfaces::default();
    updates.scale(Role::Popup, 150);
    assert!(updates.take().is_none());
    updates.configure(Role::Popup, 1, (4, 8, 20, 20));
    updates.configure(Role::Window, 2, (0, 0, 320, 240));
    updates.configure(Role::Window, 3, (0, 0, 640, 480));
    let (_, window) = updates.take().unwrap();
    assert_eq!(
        (window.serial, window.scale, window.rect.2),
        (Some(3), 120, 640)
    );
    let (_, popup) = updates.take().unwrap();
    assert_eq!((popup.serial, popup.scale, popup.rect.0), (Some(1), 150, 4));

    updates.scale(Role::Window, 180);
    let (_, redraw) = updates.take().unwrap();
    assert_eq!(
        (redraw.serial, redraw.scale, redraw.rect.2),
        (None, 180, 640)
    );
    updates.scale(Role::Window, 180);
    assert!(updates.take().is_none());
}
