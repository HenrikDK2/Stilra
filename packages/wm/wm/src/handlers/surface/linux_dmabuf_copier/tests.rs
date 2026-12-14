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

#[test]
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

#[test]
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

#[test]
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

#[test]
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

#[test]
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

#[test]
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

#[test]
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
