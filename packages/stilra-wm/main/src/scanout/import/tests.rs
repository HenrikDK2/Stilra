//! Importing must not evict a framebuffer the scene already selected.

use super::{Assignment, FbSource, Imports, MAX_IMPORTS, Prop};
use crate::scanout::FakeDevice;
use std::os::fd::AsFd;

#[stilra_unit::test]
fn importing_an_overlay_cannot_evict_the_already_selected_primary() {
    let scene = crate::testing::scene::Scene::new(1);
    let mut device: FakeDevice = "default".parse().unwrap();
    let file = stilra_sys::memory::anonymous_file().unwrap();
    let source = FbSource {
        width: 8,
        height: 4,
        format: *b"XR24",
        modifier: 0,
        planes: [Some((file.as_fd(), 0, 32)), None, None, None],
    };
    let mut imports = Imports::default();
    let mut import = |imports: &mut Imports, request: &[Assignment]| {
        imports
            .fb(&mut device, &scene.test_buffer(0), &source, request)
            .unwrap()
    };
    let primary = import(&mut imports, &[]);
    let request = [Assignment {
        plane: 1,
        prop: Prop::FbId,
        value: primary.into(),
    }];
    for _ in 1..MAX_IMPORTS {
        import(&mut imports, &[]);
    }

    let overlay = import(&mut imports, &request);
    assert!(imports.entries.iter().any(|(_, fb)| *fb == primary));
    assert!(imports.entries.iter().any(|(_, fb)| *fb == overlay));
    assert_eq!(imports.entries.len(), MAX_IMPORTS);

    // Cancelled requests stop protecting their unused framebuffers.
    import(&mut imports, &[]);
    assert!(!imports.entries.iter().any(|(_, fb)| *fb == primary));
}
