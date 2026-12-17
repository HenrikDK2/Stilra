use super::test_client::Pair;

#[stilra_unit::test]
fn unused_import_is_invalidated_exactly_once() {
    let mut pair = Pair::new();
    let parent = pair.window(0);
    let (export, handle) = pair.export(0, &parent);
    let import = pair.import(1, &handle);
    export.destroy();
    pair.pump();
    pair.pump();
    assert_eq!(pair.destroyed(1, &import), 1);
    import.destroy();
    pair.pump();
    assert_eq!(pair.destroyed(1, &import), 1);
}

#[stilra_unit::test]
fn one_import_parents_multiple_children_until_its_teardown() {
    for unexport in [false, true] {
        let mut pair = Pair::new();
        let parent = pair.window(0);
        let children = [pair.window(1), pair.window(1)];
        let (export, handle) = pair.export(0, &parent);
        let import = pair.import(1, &handle);
        for child in &children {
            import.set_parent_of(&child.surface);
        }
        pair.pump();
        for child in &children {
            assert_eq!(pair.parent(child), Some(parent.id));
        }
        if unexport {
            export.destroy();
        } else {
            import.destroy();
        }
        pair.pump();
        pair.pump();
        for child in &children {
            assert_eq!(pair.parent(child), None);
        }
        assert_eq!(pair.destroyed(1, &import), usize::from(unexport));
    }
}

#[stilra_unit::test]
fn destroying_an_old_import_preserves_the_new_parent() {
    for same_parent in [false, true] {
        let mut pair = Pair::new();
        let first = pair.window(0);
        let second = pair.window(0);
        let child = pair.window(1);
        let (_, first_handle) = pair.export(0, &first);
        let (_, second_handle) = pair.export(0, &second);
        let old = pair.import(1, &first_handle);
        let new = pair.import(
            1,
            if same_parent {
                &first_handle
            } else {
                &second_handle
            },
        );
        old.set_parent_of(&child.surface);
        new.set_parent_of(&child.surface);
        pair.pump();
        let expected = Some(if same_parent { first.id } else { second.id });
        assert_eq!(pair.parent(&child), expected);
        old.destroy();
        pair.pump();
        assert_eq!(pair.parent(&child), expected);
        new.destroy();
        pair.pump();
        assert_eq!(pair.parent(&child), None);
    }
}

#[stilra_unit::test]
fn destroying_an_old_export_preserves_the_new_parent() {
    for same_parent in [false, true] {
        let mut pair = Pair::new();
        let first = pair.window(0);
        let second = pair.window(0);
        let child = pair.window(1);
        let (old_export, first_handle) = pair.export(0, &first);
        let (_, second_handle) = pair.export(0, if same_parent { &first } else { &second });
        let old = pair.import(1, &first_handle);
        let new = pair.import(1, &second_handle);
        old.set_parent_of(&child.surface);
        new.set_parent_of(&child.surface);
        pair.pump();
        old_export.destroy();
        pair.pump();
        assert_eq!(
            pair.parent(&child),
            Some(if same_parent { first.id } else { second.id })
        );
        assert_eq!(pair.destroyed(1, &old), 1);
        assert_eq!(pair.destroyed(1, &new), 0);
    }
}

#[stilra_unit::test]
fn native_parent_override_survives_foreign_teardown() {
    for unexport in [false, true] {
        for clear_parent in [false, true] {
            let mut pair = Pair::new();
            let foreign = pair.window(0);
            let native = pair.window(1);
            let child = pair.window(1);
            let (export, handle) = pair.export(0, &foreign);
            let import = pair.import(1, &handle);
            import.set_parent_of(&child.surface);
            child.top.set_parent(if clear_parent {
                None
            } else {
                Some(&native.top)
            });
            pair.pump();
            if unexport {
                export.destroy();
            } else {
                import.destroy();
            }
            pair.pump();
            assert_eq!(pair.parent(&child), (!clear_parent).then_some(native.id));
        }
    }
}

#[stilra_unit::test]
fn exported_surface_loss_invalidates_all_imports_exactly_once() {
    for disconnect in [false, true] {
        let mut pair = Pair::new();
        let parent = pair.window(0);
        let child = pair.window(1);
        let (_, handle) = pair.export(0, &parent);
        let used = pair.import(1, &handle);
        let unused = pair.import(1, &handle);
        used.set_parent_of(&child.surface);
        pair.pump();
        if disconnect {
            pair.disconnect(0);
        } else {
            parent.destroy();
            pair.pump();
        }
        pair.pump();
        assert_eq!(pair.parent(&child), None, "disconnect={disconnect}");
        assert_eq!(pair.destroyed(1, &used), 1, "disconnect={disconnect}");
        assert_eq!(pair.destroyed(1, &unused), 1, "disconnect={disconnect}");
    }
}

#[stilra_unit::test]
fn backend_import_retirement_releases_only_its_owned_children() {
    let mut pair = Pair::new();
    let parent = pair.window(0);
    let owned = pair.window(1);
    let replaced = pair.window(1);
    let (_, handle) = pair.export(0, &parent);
    let old = pair.import(1, &handle);
    let new = pair.import(1, &handle);
    old.set_parent_of(&replaced.surface);
    old.set_parent_of(&owned.surface);
    new.set_parent_of(&replaced.surface);
    pair.pump();
    // Exercise cleanup's dead-object path without a client destroy request.
    pair.retire_import(&owned, &old);
    assert_eq!(pair.parent(&owned), None);
    assert_eq!(pair.parent(&replaced), Some(parent.id));
    new.destroy();
    pair.pump();
    assert_eq!(pair.parent(&replaced), None);
}

#[stilra_unit::test]
fn child_loss_does_not_end_the_imports_other_relationships() {
    let mut pair = Pair::new();
    let parent = pair.window(0);
    let first = pair.window(1);
    let second = pair.window(1);
    let (_, handle) = pair.export(0, &parent);
    let import = pair.import(1, &handle);
    import.set_parent_of(&first.surface);
    import.set_parent_of(&second.surface);
    pair.pump();
    first.destroy();
    pair.pump();
    assert_eq!(pair.parent(&second), Some(parent.id));
    assert_eq!(pair.destroyed(1, &import), 0);
    import.destroy();
    pair.pump();
    assert_eq!(pair.parent(&second), None);
}

#[stilra_unit::test]
fn importer_disconnect_leaves_the_export_reusable() {
    let mut pair = Pair::new();
    let parent = pair.window(0);
    let child = pair.window(1);
    let (export, handle) = pair.export(0, &parent);
    let import = pair.import(1, &handle);
    import.set_parent_of(&child.surface);
    pair.pump();
    pair.disconnect(1);
    assert!(
        pair.state
            .surfaces
            .iter()
            .all(|surface| surface.id != child.id)
    );
    let child = pair.window(0);
    let import = pair.import(0, &handle);
    import.set_parent_of(&child.surface);
    pair.pump();
    assert_eq!(pair.parent(&child), Some(parent.id));
    export.destroy();
    pair.pump();
    assert_eq!(pair.parent(&child), None);
    assert_eq!(pair.destroyed(0, &import), 1);
}

#[stilra_unit::test]
fn a_stale_handle_is_invalidated_once_and_cannot_change_parenting() {
    let mut pair = Pair::new();
    let foreign = pair.window(0);
    let native = pair.window(1);
    let child = pair.window(1);
    let (export, handle) = pair.export(0, &foreign);
    export.destroy();
    pair.pump();
    let import = pair.import(1, &handle);
    assert_eq!(pair.destroyed(1, &import), 1);
    child.top.set_parent(Some(&native.top));
    import.set_parent_of(&child.surface);
    pair.pump();
    assert_eq!(pair.parent(&child), Some(native.id));
    assert_eq!(pair.destroyed(1, &import), 1);
}

#[stilra_unit::test]
fn role_reuse_detaches_the_previous_foreign_relationship() {
    let mut pair = Pair::new();
    let foreign = pair.window(0);
    let native = pair.window(1);
    let mut child = pair.window(1);
    let (_, handle) = pair.export(0, &foreign);
    let import = pair.import(1, &handle);
    import.set_parent_of(&child.surface);
    pair.pump();
    assert_eq!(pair.parent(&child), Some(foreign.id));
    pair.recreate_role(1, &mut child);
    assert_eq!(pair.parent(&child), None);
    child.top.set_parent(Some(&native.top));
    pair.pump();
    import.destroy();
    pair.pump();
    assert_eq!(pair.parent(&child), Some(native.id));
}
