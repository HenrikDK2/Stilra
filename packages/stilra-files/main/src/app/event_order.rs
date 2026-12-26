//! Ordering contracts at the Wayland event loop boundary. The app owns live
//! Wayland proxies, so check wiring separately from state machine tests.
fn body<'a>(source: &'a str, method: &str) -> &'a str {
    source
        .split_once(method)
        .unwrap()
        .1
        .split("\n    }")
        .next()
        .unwrap()
}

fn before(code: &str, first: &str, later: &str) {
    assert!(code.find(first).expect(first) < code.find(later).expect(later));
}

#[test]
fn offscreen_measurement_invalidates_before_visibility_return() {
    before(
        body(
            include_str!("navigation/folder_sizes.rs"),
            "fn folder_sized",
        ),
        "viewport.invalidate()",
        "from.max(to)",
    );
}

#[test]
fn listing_submission_precedes_draft_dismissal() {
    let visit = body(include_str!("navigation.rs"), "fn navigate(");
    before(visit, "self.lanes.load(", "self.dismiss_name()");
    assert!(visit.contains("self.report("));
}

#[test]
fn icons_only_after_listing_install() {
    let replies = include_str!("services/replies.rs");
    assert!(
        !replies.contains(
            "self.listed(token, result, watch);\n                self.queue_file_types()"
        )
    );
    assert!(
        body(include_str!("navigation.rs"), "fn install_listing")
            .contains("self.queue_file_types()")
    );
}

#[test]
fn reveal_does_not_consume_paint_state() {
    let dispatch = body(
        include_str!("instance/request.rs"),
        "fn apply_window_request",
    );
    assert!(!dispatch.contains("pending_list_trace"));
    assert!(dispatch.contains("request.directory"));
}

#[test]
fn picker_drains_signal_watch() {
    let picker = include_str!("instance.rs")
        .split_once("fn run_picker")
        .unwrap()
        .1
        .split_once("fn run(")
        .unwrap()
        .0;
    before(picker, "SIGNAL", "poll.wait()");
    assert!(picker.contains("stop_requested()"));
}

#[test]
fn accepted_reply_survives_preferences_error() {
    let picker = include_str!("instance.rs")
        .split_once("fn run_picker")
        .unwrap()
        .1
        .split_once("fn run(")
        .unwrap()
        .0;
    before(picker, "reply_paths(", "save_picker_widths(");
    assert!(!picker.contains("save_picker_widths(&config)?"));
    assert!(picker.contains("warn!"));
}

#[test]
fn sidebar_focus_clears_before_typing() {
    let key = body(include_str!("input/keys.rs"), "fn key(");
    before(key, "clear_sidebar_focus()", "self.filter.begin(");
}

#[test]
fn grip_ends_on_both_focus_losses() {
    assert!(
        body(include_str!("window/focus.rs"), "fn leave_keyboard").contains("sidebar_drag = None")
    );
    assert!(
        body(
            include_str!("input/sidebar_grip.rs"),
            "fn sidebar_grip_pointer"
        )
        .contains("PointerEvent::Leave")
    );
}

#[test]
fn configured_popup_placement_reaches_hit_testing() {
    let configured = body(include_str!("window.rs"), "fn xdg_configure");
    assert!(configured.contains("configure.x") && configured.contains("configure.y"));
    assert!(body(include_str!("menu/submenu.rs"), "fn open_submenu").contains("child.position"));
}

#[test]
fn idle_suspend_trims_without_waiting_for_frame() {
    before(
        body(include_str!("paint/idle.rs"), "fn is_animating"),
        "Visibility::Suspended",
        "awaiting_frame",
    );
}

#[test]
fn close_waits_for_flash_ack() {
    before(
        body(include_str!("services.rs"), "fn update("),
        "finish_flash_on_close()",
        "ControlFlow::Break",
    );
}

#[test]
fn clipboard_and_device_tokens_are_independent() {
    let clipboard = include_str!("ops_ui/clipboard.rs");
    let devices = include_str!("sidebar/devices/events.rs");
    assert!(devices.contains("crate::app::next_token()"));
    assert!(clipboard.contains("const TOKEN: u64 = u64::MAX - 1;"));
    let busy = super::next_token();
    let paste = super::next_token();
    assert_ne!(busy, paste);
    assert_ne!(busy, u64::MAX - 1);
}

#[test]
fn archive_menu_dismissal_precedes_key_and_button_dispatch() {
    before(
        body(include_str!("input/keys.rs"), "fn key("),
        "cancel_menu_probe()",
        "self.network_key(",
    );
    before(
        body(include_str!("input/pointer.rs"), "fn pointer("),
        "cancel_menu_probe()",
        "self.network_pointer(",
    );
}

#[test]
fn no_recursive_submission_after_lane_rejection() {
    let queue = include_str!("ops_ui/queue.rs");
    assert!(!body(queue, "fn submit_operation").contains("self.start_operation()"));
    assert!(body(queue, "fn start_operation(&mut self, mut submit").contains("while"));
    assert!(
        !body(queue, "fn submit_operation(&mut self, job: Box<Job>,").contains("start_operation(")
    );
}

#[test]
fn creation_selection_waits_for_success() {
    let reply = body(include_str!("ops_ui.rs"), "fn operation_reply");
    before(reply, "Notice::Done(", "select_created(");
    assert!(
        !body(include_str!("ops_ui/names.rs"), "fn commit_name").contains("OsString::from(value)")
    );
}

#[test]
fn shared_watch_retirement_waits_for_both_loaders() {
    let retire = body(
        include_str!("navigation.rs"),
        "fn release_directory_watches",
    );
    assert!(retire.contains("places_pending") && retire.contains("release_unused"));
    let release = body(include_str!("navigation/watches.rs"), "fn release_unused");
    before(
        release,
        "self.pending.is_some() || places_pending",
        "retired.drain",
    );
    assert!(!include_str!("services/replies.rs").contains("self.watch.remove("));
}

#[test]
fn delayed_thumbnail_ack_cannot_clear_video_write() {
    let queue = body(include_str!("grid/thumbnails/video.rs"), "fn queue_video");
    before(queue, "thumbs.next_video()", "self.lanes.video(");
    let next = body(include_str!("grid/thumbnails/video.rs"), "fn next_video");
    before(next, "Flush::Queued", "self.video.jobs.front()");
}

#[test]
fn clipboard_transfers_keep_their_own_queue_ticket() {
    let clipboard = include_str!("ops_ui/clipboard.rs");
    assert!(!clipboard.contains("position(Option::is_none)"));
    assert!(!clipboard.contains("const PASTE_TOKEN"));
    assert!(clipboard.contains("next_token()"));
}

#[test]
fn query_navigation_only_repaints_unchanged_text() {
    before(
        body(include_str!("input/keys.rs"), "fn query_changed"),
        "text_changed()",
        "apply_filter_preserving",
    );
}

#[test]
fn save_checks_are_worker_only() {
    assert!(!include_str!("picker/save.rs").contains(".symlink_metadata()"));
    assert!(include_str!("picker/input.rs").contains("Task::CheckSave"));
}

#[test]
fn picker_enablement_uses_selection_index() {
    let enabled = body(include_str!("picker/input.rs"), "fn picker_enabled");
    assert!(!enabled.contains(".visible()"));
    assert!(enabled.contains(".has_selection("));
    let selected = body(include_str!("picker/input.rs"), "fn has_selection");
    assert!(!selected.contains(".visible()") && selected.contains(".selection()"));
}

#[test]
fn marquee_press_is_lazy_and_scroll_updates_only_changed_rows() {
    let marquee = include_str!("input/marquee.rs");
    assert!(!body(marquee, "fn begin_marquee").contains(".selection()"));
    assert!(body(marquee, "fn move_marquee").contains("changed_rows("));
}

#[test]
fn browsing_still_paints_mounted_device_errors() {
    let paint = include_str!("sidebar/devices.rs")
        .split_once("pub(super) fn paint(")
        .unwrap()
        .1;
    assert!(!paint.contains("if browsing {\n        return;"));
    assert!(paint.contains("devices.error_for(drive)"));
}

#[test]
fn narrow_connected_labels_keep_the_host() {
    let paint = body(include_str!("sidebar/paint.rs"), "fn paint_share");
    assert!(paint.contains("host") && !paint.contains("_ => \"Connected\""));
}

#[test]
fn measured_cache_is_only_a_sort_hint() {
    let sized = include_str!("../../../ops/src/listing/sized.rs");
    assert!(!sized.contains("entries.set_directory_size(id, Some(bytes))"));
}

#[test]
fn journey_results_do_not_reuse_stale_products() {
    let manifest = include_str!("../../Cargo.toml");
    assert!(!manifest.contains(".target/flow") && !manifest.contains("integration = true"));
}
