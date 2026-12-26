//! Workspace storage across a mixed tiled and floating window lifecycle.

use super::*;
use crate::{config::Config, keymap::Mods};

#[test]
fn workspace_storage_follows_placement() {
    let config = Config::parse("", Mods::SUPER).unwrap();
    let mut model = Desktop::new(config.layouts, 1920, 1080);
    for offset in [0, 24] {
        for i in 0..24 {
            model.switch(i % 4);
            let floating = (i % 3 == 0).then_some(Rect::new(100, 100, 640, 480));
            let id = offset + i as u32 + 1;
            model.insert_with_geometry(id, None, floating);
            assert_eq!(model.workspace_of(id), Some(i % 4));
            assert_eq!(model.tiled(id), floating.is_none());
        }

        for workspace in 0..4 {
            model.switch(workspace);
            let current = model.current().unwrap();
            let target = (workspace + 1) % 4;
            model.send(target);
            assert_eq!(model.workspace_of(current), Some(target));
        }

        model.switch(0);
        let first = model.current().unwrap();
        assert!(model.set_minimized(first, true));
        assert!(model.set_minimized(first, false));
        for id in offset + 1..=offset + 24 {
            model.remove(id);
            assert_eq!(model.workspace_of(id), None);
        }

        assert_eq!(model.current(), None);
        for space in &model.spaces[4..] {
            assert_eq!(space.windows.capacity(), 0);
        }
        for space in &model.spaces[1..] {
            assert_eq!(space.minimized.capacity(), 0);
        }
    }
}

#[test]
fn overview_filters_fullscreen_only_while_the_window_has_focus() {
    let config = Config::parse("", Mods::SUPER).unwrap();
    let mut model = Desktop::new(config.layouts, 1920, 1080);
    model.insert_with_geometry(1, None, None);
    model.insert_with_geometry(2, None, None);
    model.set_fullscreen(2, true);
    assert_eq!(
        model
            .workspace_scene(0)
            .map(|(id, ..)| id)
            .collect::<Vec<_>>(),
        [2],
    );
    model.spaces[0].focus_selection = FocusSelection::Unfocused;
    assert_eq!(model.current_on(0), None);
    assert_eq!(model.workspace_scene(0).count(), 2);

    model.switch(1);
    assert_eq!(model.workspace_scene(0).count(), 2);
}
