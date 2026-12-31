#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use std::path::{Path, PathBuf};

use stilra_desktop_picker::file_picker::PickerOutcome;

use super::*;

fn commands() -> [Command; 4] {
    [
        Command::Copy,
        Command::Save(PathBuf::from("destination")),
        Command::ChooseDestination(Intent::Remember),
        Command::ChooseDestination(Intent::SaveAs),
    ]
}

fn selected() -> Reply {
    Reply::Finished(Ok(PickerOutcome::Selected(vec![PathBuf::from("chosen")])))
}

#[test]
fn closing_discards_every_queued_export_and_picker_command() {
    for command in commands() {
        let mut lifecycle = Lifecycle::default();
        lifecycle.queue(command);

        lifecycle.close();

        assert!(lifecycle.closed());
        assert!(lifecycle.take_command().is_none());
        assert!(!lifecycle.accepts_input());
    }
}

#[test]
fn closed_editor_rejects_new_work_in_the_same_input_batch() {
    let mut lifecycle = Lifecycle::default();
    lifecycle.close();

    for command in commands() {
        lifecycle.queue(command);
        assert!(lifecycle.take_command().is_none());
    }

    for at in [None, Some(100)] {
        assert!(lifecycle.request_capture(Target::Screen(7), at).is_none());
    }

    for intent in [Intent::Remember, Intent::SaveAs] {
        assert!(!lifecycle.start_destination(intent));
    }

    assert!(lifecycle.capture_due(u64::MAX).is_none());
    assert!(!lifecycle.destination_pending());
    assert!(lifecycle.closed());
}

#[test]
fn closing_discards_capture_deadlines_before_and_after_they_are_due() {
    for now in [99, 100, 101] {
        let mut lifecycle = Lifecycle::default();
        assert!(matches!(
            lifecycle.request_capture(Target::Screen(7), Some(100)),
            Some(CaptureAction::Wait(100))
        ));

        lifecycle.close();

        assert!(lifecycle.capture_due(now).is_none());
        assert!(lifecycle.capture_due(u64::MAX).is_none());
    }
}

#[test]
fn active_captures_keep_immediate_and_delayed_delivery() {
    let mut lifecycle = Lifecycle::default();
    assert!(matches!(
        lifecycle.request_capture(Target::Screen(3), None),
        Some(CaptureAction::Now(Target::Screen(3)))
    ));
    assert!(matches!(
        lifecycle.request_capture(Target::Screen(4), Some(100)),
        Some(CaptureAction::Wait(100))
    ));
    assert!(matches!(
        lifecycle.capture_due(99),
        Some(CaptureAction::Wait(100))
    ));
    assert!(matches!(
        lifecycle.capture_due(100),
        Some(CaptureAction::Now(Target::Screen(4)))
    ));
    assert!(lifecycle.capture_due(101).is_none());
}

#[test]
fn late_picker_results_cannot_resume_a_closed_editor() {
    for intent in [Intent::Remember, Intent::SaveAs] {
        let mut lifecycle = Lifecycle::default();
        assert!(lifecycle.start_destination(intent));
        assert!(lifecycle.destination_pending());

        lifecycle.close();

        assert!(lifecycle.destination_reply(selected()).is_none());
        assert!(lifecycle.take_command().is_none());
        assert!(!lifecycle.destination_pending());
        assert!(!lifecycle.accepts_input());
    }
}

#[test]
fn cancelled_picker_and_failed_launch_resume_the_open_editor() {
    let mut lifecycle = Lifecycle::default();
    assert!(lifecycle.start_destination(Intent::Remember));
    assert!(!lifecycle.accepts_input());
    assert!(!lifecycle.start_destination(Intent::SaveAs));
    lifecycle.queue(Command::Copy);
    assert!(lifecycle.take_command().is_none());

    assert!(matches!(
        lifecycle.destination_reply(Reply::Finished(Ok(PickerOutcome::Cancelled))),
        Some((
            Intent::Remember,
            Reply::Finished(Ok(PickerOutcome::Cancelled))
        ))
    ));
    assert!(lifecycle.accepts_input());
    assert!(lifecycle.destination_reply(selected()).is_none());
    assert!(lifecycle.start_destination(Intent::SaveAs));

    lifecycle.destination_failed();

    assert!(lifecycle.accepts_input());
    lifecycle.queue(Command::Copy);
    assert!(matches!(lifecycle.take_command(), Some(Command::Copy)));
}

#[test]
fn successful_picker_and_export_commands_are_consumed_once() {
    let mut lifecycle = Lifecycle::default();
    assert!(lifecycle.start_destination(Intent::SaveAs));
    assert!(matches!(
        lifecycle.destination_reply(selected()),
        Some((Intent::SaveAs, Reply::Finished(Ok(PickerOutcome::Selected(paths)))))
            if paths == [PathBuf::from("chosen")]
    ));
    assert!(lifecycle.destination_reply(selected()).is_none());
    assert!(lifecycle.accepts_input());

    lifecycle.queue(Command::Save(PathBuf::from("chosen")));
    assert!(
        matches!(lifecycle.take_command(), Some(Command::Save(path)) if path == Path::new("chosen"))
    );
    assert!(lifecycle.take_command().is_none());
    lifecycle.close();
    lifecycle.close();
    assert!(lifecycle.closed());
}

#[test]
fn waiting_consumes_only_escape_and_discards_the_deadline() {
    let mut state = Lifecycle::default();
    state.request_capture(Target::Screen(1), Some(100));
    assert!(state.waiting());
    assert!(!state.accepts_input());
    state.wait_key(28);
    assert!(state.waiting());
    state.wait_key(1);
    assert!(state.closed());
    assert!(state.capture_due(101).is_none());
}

#[test]
fn cancelling_export_blocks_publication_and_late_completion() {
    let mut state = Lifecycle::default();
    let gate = state.begin_export().unwrap();
    state.queue(Command::Copy);
    assert!(state.take_command().is_none());
    assert!(state.begin_export().is_none());
    state.wait_key(1);
    assert!(state.closed());
    assert!(gate.publish().is_err());
    assert!(!state.finish_export());
}

#[test]
fn publication_wins_over_late_escape_and_failure_restores_input() {
    let mut state = Lifecycle::default();
    let gate = state.begin_export().unwrap();
    gate.publish().unwrap();
    state.wait_key(1);
    assert!(!state.closed());
    assert!(!state.accepts_input());
    assert!(state.finish_export());
    assert!(state.accepts_input());
}
