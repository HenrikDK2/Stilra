use super::*;
use std::sync::Arc;

#[path = "test_client.rs"]
mod test_client;
use test_client::Wire;

fn table(modifier: u64) -> Shared {
    let mut formats = FORMATS.to_vec();
    formats.push((*b"XR24", modifier, 1));
    Arc::new(Feedback::with_formats(formats).unwrap())
}

fn candidate(device: &Rc<u8>, feedback: Option<Shared>) -> io::Result<Selected<u8>> {
    Ok(Selected {
        device: device.clone(),
        feedback,
    })
}

#[stilra_unit::test]
fn hardware_replacement_reconsiders_a_successfully_opened_linear_copier() {
    let mut copier = Copier::default();
    let fallback = Rc::new(1);
    let hardware = Rc::new(2);
    copier.prepare_with(|| candidate(&fallback, None)).unwrap();
    assert!(
        copier
            .reconsider_with(|| candidate(&hardware, Some(table(7))))
            .unwrap()
    );
    assert!(Rc::ptr_eq(
        &copier.selected.as_ref().unwrap().device,
        &hardware
    ));
    assert_eq!(
        copier
            .available_feedback()
            .unwrap()
            .formats
            .last()
            .unwrap()
            .1,
        7
    );
}

#[stilra_unit::test]
fn ordinary_fallback_preparation_preserves_a_healthy_copier() {
    let mut copier = Copier::default();
    let hardware = Rc::new(1);
    copier
        .prepare_with(|| candidate(&hardware, Some(table(7))))
        .unwrap();
    copier.reset();
    assert!(
        !copier
            .prepare_with(|| panic!("a healthy fallback copier must be kept"))
            .unwrap()
    );
    assert!(Rc::ptr_eq(
        &copier.selected.as_ref().unwrap().device,
        &hardware
    ));
    assert_eq!(copier.accepted_formats().last().unwrap().1, 7);
}

#[stilra_unit::test]
fn refused_candidate_preserves_selected_device_and_both_feedback_views() {
    let mut copier = Copier::default();
    let hardware = Rc::new(1);
    let feedback = table(7);
    copier
        .prepare_with(|| candidate(&hardware, Some(feedback.clone())))
        .unwrap();
    let result = copier.reconsider_with(|| Err(io::Error::other("capability query refused")));
    assert!(result.is_err());
    assert!(Rc::ptr_eq(
        &copier.selected.as_ref().unwrap().device,
        &hardware
    ));
    assert!(Arc::ptr_eq(copier.accepted.as_ref().unwrap(), &feedback));
    assert!(std::ptr::eq(
        copier.available_feedback().unwrap(),
        feedback.as_ref()
    ));
}

#[stilra_unit::test]
fn linear_reopen_keeps_acceptance_without_readvertising_the_old_table() {
    let mut copier = Copier::default();
    let old = Rc::new(1);
    let linear = Rc::new(2);
    copier
        .prepare_with(|| candidate(&old, Some(table(7))))
        .unwrap();
    assert!(!copier.failed_device(&old));
    assert!(copier.unavailable());
    assert_eq!(copier.accepted_formats().last().unwrap().1, 7);
    copier.reset();
    copier.prepare_with(|| candidate(&linear, None)).unwrap();
    assert!(copier.available_feedback().is_none());
    assert_eq!(copier.accepted_formats().last().unwrap().1, 7);
}

#[stilra_unit::test]
fn late_old_copy_failure_preserves_the_new_selected_device() {
    let mut copier = Copier::default();
    let old = Rc::new(1);
    let next = Rc::new(2);
    copier
        .prepare_with(|| candidate(&old, Some(table(7))))
        .unwrap();
    let pending_copy_owner = old.clone();
    assert!(!copier.failed_device(&old));
    copier.reset();
    copier
        .prepare_with(|| candidate(&next, Some(table(8))))
        .unwrap();
    assert!(
        copier.failed_device(&pending_copy_owner),
        "the newer device permits one retry"
    );
    assert!(Rc::ptr_eq(&copier.selected.as_ref().unwrap().device, &next));
    assert_eq!(
        copier
            .available_feedback()
            .unwrap()
            .formats
            .last()
            .unwrap()
            .1,
        8
    );
    assert!(!copier.failed_device(&next));
    assert!(copier.unavailable());
    assert!(
        !copier.failed_device(&pending_copy_owner),
        "there is no replacement to retry on"
    );
}

#[stilra_unit::test]
fn linear_reopen_sends_consistent_feedback_to_existing_and_new_listeners() {
    let mut wire = Wire::new();
    let old = Rc::new(1);
    let linear = Rc::new(2);
    wire.copier()
        .prepare_with(|| candidate(&old, Some(table(7))))
        .unwrap();
    wire.request(1);
    assert!(wire.last(1).contains(&(u32::from_le_bytes(*b"XR24"), 7)));
    wire.copier().failed_device(&old);
    wire.pump();
    assert!(wire.last(1).iter().all(|(_, modifier)| *modifier == 0));
    wire.copier().reset();
    wire.copier()
        .prepare_with(|| candidate(&linear, None))
        .unwrap();
    wire.request(2);
    assert_eq!(wire.last(1), wire.last(2));
    assert_eq!(wire.copier().accepted_formats().last().unwrap().1, 7);
}

#[stilra_unit::test]
fn successful_selection_updates_live_feedback_and_rejection_sends_nothing() {
    let mut wire = Wire::new();
    let first = Rc::new(1);
    let second = Rc::new(2);
    wire.copier()
        .prepare_with(|| candidate(&first, Some(table(7))))
        .unwrap();
    wire.request(1);
    let count = wire.packet_count();
    assert!(
        wire.copier()
            .reconsider_with(|| Err(io::Error::other("table allocation refused")))
            .is_err()
    );
    wire.pump();
    assert_eq!(wire.packet_count(), count);
    wire.copier()
        .reconsider_with(|| candidate(&second, None))
        .unwrap();
    wire.pump();
    assert_eq!(wire.packet_count(), count + 1);
    assert!(wire.last(1).iter().all(|(_, modifier)| *modifier == 0));
    wire.copier()
        .reconsider_with(|| candidate(&first, Some(table(8))))
        .unwrap();
    wire.pump();
    assert_eq!(wire.last(1).last().unwrap().1, 8);
    assert_eq!(wire.copier().accepted_formats().last().unwrap().1, 8);
}

fn with_half_float(modifier: u64) -> Shared {
    let mut formats = FORMATS.to_vec();

    for &(fourcc, _, _) in HALF_FLOAT {
        formats.push((fourcc, modifier, 1));
    }

    Arc::new(Feedback::with_formats(formats).unwrap())
}

fn offers_half_float(offered: &[(u32, u64)]) -> bool {
    HALF_FLOAT
        .iter()
        .all(|&(fourcc, _, _)| offered.contains(&(u32::from_le_bytes(fourcc), 7)))
}

#[stilra_unit::test]
fn half_float_is_withdrawn_when_the_renderer_device_is_lost_or_replaced() {
    let mut wire = Wire::new();
    let renderer = Rc::new(1);
    let software = Rc::new(2);
    wire.copier()
        .prepare_with(|| candidate(&renderer, Some(with_half_float(7))))
        .unwrap();
    wire.request(1);
    assert!(offers_half_float(wire.last(1)));

    // The renderer's device is lost: listeners see the linear table again.
    wire.copier().failed_device(&renderer);
    wire.pump();
    assert!(wire.last(1).iter().all(|(_, modifier)| *modifier == 0));

    // A replacement without a Vulkan renderer offers no half-float either.
    wire.copier().reset();
    wire.copier()
        .reconsider_with(|| candidate(&software, Some(table(7))))
        .unwrap();
    wire.pump();
    assert!(!wire.last(1).iter().any(|&(fourcc, _)| {
        HALF_FLOAT
            .iter()
            .any(|&(half, _, _)| u32::from_le_bytes(half) == fourcc)
    }));
}

#[stilra_unit::test]
fn half_float_returns_with_the_next_vulkan_renderer() {
    let mut wire = Wire::new();
    let first = Rc::new(1);
    let second = Rc::new(2);
    wire.copier()
        .prepare_with(|| candidate(&first, Some(with_half_float(7))))
        .unwrap();
    wire.request(1);
    wire.copier().failed_device(&first);
    wire.pump();
    wire.copier().reset();
    wire.copier()
        .reconsider_with(|| candidate(&second, Some(with_half_float(7))))
        .unwrap();
    wire.pump();
    assert!(offers_half_float(wire.last(1)));
}
