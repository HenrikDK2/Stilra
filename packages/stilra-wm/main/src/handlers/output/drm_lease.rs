//! Lives in `wm_proto_base`; its tests need the whole compositor.
pub(crate) use wm_proto_base::handlers::output::drm_lease::*;

#[cfg(feature = "unit-tests")]
#[stilra_unit::test]
fn destroyed_lease_device_is_pruned_from_fake_leases() {
    use wm_view_model::fake_leases::Binding;

    let mut scene = crate::testing::scene::Scene::new(1);
    let client = scene.clients[0].0.clone();
    let dev = test_device(&client, &scene.display.handle()).unwrap();
    scene.state.displays.leases.bindings.push(Binding {
        device: dev.clone(),
        connector: None,
    });
    assert_eq!(scene.state.displays.leases.bindings.len(), 1);

    destroy_test_device(&mut scene.state, client.id(), &dev);
    assert!(scene.state.displays.leases.bindings.is_empty());
}
