use super::*;
use stilra_app::ui::{Painter, Shapes, Text, Theme};

#[test]
fn browsing_paints_mount_error_and_terminal_action() {
    let mut devices = Devices::default();
    let drive = Drive {
        service: Some("drive".into()),
        name: "USB".into(),
        points: vec!["/mnt".into()],
        ..Drive::default()
    };
    devices.error = Some(DeviceError {
        drive: "drive".into(),
        text: "Device is busy".into(),
        terminal: Some("/mnt".into()),
    });
    let area = Rect::new(0, 0, 260, devices.height(&drive));
    let render = |theme: &Theme| {
        let mut text = Text::hermetic();
        let mut shapes = Shapes::default();
        let mut pixels = vec![0; 260 * 104];
        let mut painter = Painter::new(&mut pixels, (260, 104), 1, &mut shapes);
        paint(
            &devices,
            &mut painter.widgets(&mut text, theme),
            area,
            &drive,
            (&BTreeMap::new(), true),
            (0., &|_| 0.),
        );
        pixels
    };
    let mut theme = Theme::default();
    let original = render(&theme);
    theme.danger = Rgba::opaque(0, 255, 0);
    theme.accent = Rgba::opaque(255, 0, 0);
    let changed = render(&theme);

    let split = terminal_rect(area).y as usize * 260;
    let start = DRIVE_HEIGHT as usize * 260;
    assert!(
        original[start..split] != changed[start..split],
        "missing danger text"
    );
    assert!(
        original[split..] != changed[split..],
        "missing terminal button"
    );
    let (_, action) = devices.click(&drive, &BTreeMap::new(), area, terminal_rect(area).center());
    assert!(matches!(action,Some(Request::Terminal(path)) if path==std::path::Path::new("/mnt")));
}
