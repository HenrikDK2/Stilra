use stilra_app::{keymap::*, wl::KeyEvent};

#[test]
fn reverse_tab_resolves_the_shift_binding_even_without_a_separate_shift_event() {
    let shortcuts = [
        (Binding::parse("Tab").unwrap(), Some(1)),
        (Binding::parse("Shift+Tab").unwrap(), Some(2)),
        (Binding::parse("Ctrl+Shift+Tab").unwrap(), None),
    ];

    for (sym, mods, expected) in [
        (TAB, NONE, Some(1)),
        (TAB, SHIFT, Some(2)),
        (ISO_LEFT_TAB, NONE, Some(2)),
        (ISO_LEFT_TAB, SHIFT, Some(2)),
        (ISO_LEFT_TAB, CTRL, None),
    ] {
        let binding = Binding::event(KeyEvent {
            key: 15,
            sym,
            text: None,
            mods,
            repeated: false,
        });
        assert_eq!(binding.resolve(&shortcuts, |_| Some(3)), expected);
    }
}

#[test]
fn repeat_layer_configure_repairs_copy_but_window_activation_is_idle() {
    use stilra_app::{Size, wl::wayland_client};
    struct Model;
    impl stilra_app::Model for Model {
        fn paint(&mut self, _: Size, _: &mut stilra_app::OutputMemory) {}
    }
    stilra_app::shell_client!(Driver, Model);
    let _launch = || {
        Driver::run(
            stilra_app::App::layer(
                "test",
                stilra_app::Layer::Top,
                stilra_app::Size::new(80, 40),
            ),
            |_, _, _| Model,
        )
    };
    let mut size = Size::new(80, 40);
    let same = size;
    assert!(Driver::configure_size(&mut size, same, true, true));
    assert!(!Driver::configure_size(&mut size, same, true, false));
    assert!(Driver::configure_size(
        &mut size,
        Size::new(40, 0),
        true,
        false
    ));
    assert_eq!(size, Size::new(40, 40));
}
