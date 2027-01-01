#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::super::{Layer, Target};
use super::{geometry::Geometry, *};
use crate::layout::Layout;
use files_core::Kind as EntryKind;
use stilra_app::keymap as bindings;
use stilra_app::{
    ui::{Rect, Scale, Shapes, Text, Theme, Widgets, widgets::Decision},
    wl::{KeyEvent, Size},
};

fn edit() -> CompressEdit {
    CompressEdit {
        sources: vec![],
        parent: PathBuf::new(),
        name: TextEdit::new("Archive".into(), 7),
        format: ArchiveFormat::Zip,
        passwords: None,
        checked: Ease::default(),
        focus: Focus::Name,
        menu: false,
        keyboard: false,
        summary: ("Source".into(), Some(" · 153.9 MB".into())),
        renamed: None,
        ring: [Ease::default(); 7],
        open: Ease::default(),
        measure_id: 0,
    }
}

fn press(edit: &mut CompressEdit, sym: u32) -> Option<Decision> {
    edit.key(
        KeyEvent {
            key: 0,
            sym,
            text: (32..127)
                .contains(&sym)
                .then(|| char::from_u32(sym).unwrap()),
            mods: Default::default(),
            repeated: false,
        },
        &Entries::default(),
    )
}

fn click(edit: &mut CompressEdit, layout: Layout, rect: Rect) -> Option<Decision> {
    let (x, y) = rect.center();
    edit.click(layout, x, y, &Entries::default())
}

#[test]
fn moved_compress_card_keeps_targets_and_yields_drag_to_the_format_menu() {
    let mut layout = Layout::initial(Size::new(1280, 800), 240, Default::default(), None, None);
    let mut ops = Operations::default();
    assert!(ops.archive_drag_area(layout).is_none());
    ops.compress = Some(edit());
    let (card, heading) = ops.archive_drag_area(layout).unwrap();
    layout.dialog = layout.full.offset(160, -90);
    let (moved, handle) = ops.archive_drag_area(layout).unwrap();
    assert_eq!(moved, card.offset(160, -90));
    assert_eq!(handle, heading.offset(160, -90));
    let edit = ops.compress.as_mut().unwrap();
    let geometry = Geometry::new(layout, edit);
    click(edit, layout, geometry.suffix);
    assert_eq!(
        ops.archive_drag_area(layout),
        Some((moved, Rect::default()))
    );
    let edit = ops.compress.as_mut().unwrap();
    click(edit, layout, geometry.menu().options(0).nth(1).unwrap().1);
    assert!(edit.format == ArchiveFormat::ALL[1]);
    assert_eq!(ops.archive_drag_area(layout), Some((moved, handle)));
}

#[test]
fn format_menu_stays_over_its_anchor_and_captures_outside_clicks() {
    for (width, height, sidebar) in [(640, 420, 400), (640, 600, 264), (1280, 800, 240)] {
        let layout = Layout::initial(
            Size::new(width, height),
            sidebar,
            Default::default(),
            None,
            None,
        );
        let mut edit = edit();
        let geometry = Geometry::new(layout, &edit);
        assert_eq!(geometry.modal.bounds().center(), layout.full.center());
        click(&mut edit, layout, geometry.suffix);
        let menu = geometry.menu_area();
        assert_eq!(menu.x, geometry.suffix.x);
        assert_eq!(menu.width, geometry.suffix.width);
        assert!(menu.bottom() < geometry.suffix.y);
        assert_eq!(
            Geometry::new(layout, &edit).modal.bounds(),
            geometry.modal.bounds()
        );
        assert_eq!(click(&mut edit, layout, geometry.actions[1]), None);
        assert!(!edit.menu);
        for (index, area) in geometry.menu().options(0) {
            click(&mut edit, layout, geometry.suffix);
            click(&mut edit, layout, area);
            assert!(edit.format == ArchiveFormat::ALL[index] && !edit.menu);
        }
        click(&mut edit, layout, geometry.encrypt);
        assert!(edit.passwords.is_none());
        assert_eq!(
            click(&mut edit, layout, geometry.actions[0]),
            Some(Decision::Cancel)
        );
    }
}

#[test]
fn escape_closes_menu_before_dialog_and_tab_skips_unavailable_options() {
    let mut edit = edit();
    press(&mut edit, bindings::TAB);
    press(&mut edit, bindings::DOWN);
    assert!(edit.menu);
    edit.sync_rings(false);
    assert_eq!(edit.open.amount(0), 1.);
    assert!(!edit.easing(0));
    press(&mut edit, bindings::DOWN);
    assert_eq!(press(&mut edit, bindings::ESC), None);
    assert!(!edit.menu && edit.format == ArchiveFormat::Gzip);
    press(&mut edit, bindings::TAB);
    assert!(edit.focus == Focus::Cancel);
    assert_eq!(press(&mut edit, bindings::ESC), Some(Decision::Cancel));
}

#[test]
fn masked_fields_capture_input_and_reject_mismatch_at_minimum_size() {
    let layout = Layout::initial(Size::new(640, 420), 400, Default::default(), None, None);
    let mut edit = edit();
    for sym in [bindings::TAB, bindings::TAB, 0x20] {
        press(&mut edit, sym);
    }
    let geometry = Geometry::new(layout, &edit);
    assert!(geometry.password.x < layout.sidebar.right());
    assert!(geometry.confirm.bottom() + 28 <= geometry.actions[0].y);
    assert!(edit.focus == Focus::Password);
    click(&mut edit, layout, geometry.suffix);
    assert!(!edit.menu);
    press(&mut edit, 'a' as u32);
    press(&mut edit, bindings::ENTER);
    assert!(edit.focus == Focus::Confirm);
    press(&mut edit, 'b' as u32);
    assert_eq!(press(&mut edit, bindings::ENTER), None);
    assert_eq!(click(&mut edit, layout, geometry.actions[1]), None);
    let mut ops = Operations::default();
    ops.compress = Some(edit);
    let mut text = Text::hermetic();
    for units in [120, 138, 240] {
        let scale = Scale::from_units(units);
        let bounds = layout.full.scaled(scale).raster();
        let mut pixels = vec![0; (bounds.width * bounds.height) as usize];
        Widgets::new(&mut text, &Theme::default(), &mut Shapes::default()).draw(
            &mut pixels,
            layout.full,
            scale,
            |b| ops.paint_compress(b, layout, Layer::All, &|_| 0.),
        );
        for field in [geometry.password, geometry.confirm] {
            let (x, y) = field.center();
            assert!(ops.over_password(x, y));
        }
    }
    let (x, y) = geometry.actions[1].center();
    assert!(ops.compress_target(layout, x, y).is_none());
    assert!(ops.text_edit().is_none());
    let edit = ops.compress.as_mut().unwrap();
    press(edit, 0xff08);
    press(edit, 'a' as u32);
    assert_eq!(press(edit, bindings::ENTER), Some(Decision::Accept));
    assert!(matches!(
        ops.compress_target(layout, x, y),
        Some(Target::CompressAction(1))
    ));
}

#[test]
fn archive_subtitle_keeps_the_size_beside_an_open_format_menu() {
    let mut text = Text::hermetic();
    let layout = Layout::initial(Size::new(640, 600), 264, Default::default(), None, None);
    let mut edit = edit();
    edit.menu = true;
    let width = Geometry::new(layout, &edit).name.width - 48;
    edit.summary.0 = "Long archive source ".repeat(10);
    let subtitle = paint::subtitle(&mut text, &edit, width);
    assert!(subtitle.ends_with(" · 153.9 MB"));
    assert!(text.measure(&subtitle, stilra_app::ui::widgets::Modal::BODY) <= width);

    edit.summary = ("3 items".into(), None);
    assert_eq!(paint::subtitle(&mut text, &edit, width), "3 items");
}

#[test]
fn refresh_uses_in_memory_entries_without_disk_probes() {
    let mut entries = Entries::default();
    entries.push(OsStr::new("Archive.zip"), EntryKind::File);
    entries.push(OsStr::new("Archive (2).zip"), EntryKind::File);
    entries.view(files_core::Sort::default(), false, "");

    let mut edit = edit();
    // Point parent at a non-existent path so any disk stat would disagree with `entries`.
    edit.parent = PathBuf::from("/nonexistent/path/for/h67/test");
    edit.refresh(&entries);
    assert_eq!(edit.renamed.as_deref(), Some("Archive (3).zip"));

    // Switching format via key uses in-memory entries as well.
    edit.pick_format(ArchiveFormat::Tar, &entries);
    assert_eq!(edit.renamed, None);
}

#[test]
fn compress_measured_drops_stale_request_ids() {
    let mut edit = edit();
    edit.measure_id = 42;
    edit.summary = ("folder".into(), None);

    // Stale measurement from an earlier dialog must be ignored.
    assert!(!edit.apply_measured(41, Some(999)));
    assert_eq!(edit.summary.1, None);

    // Matching measurement updates the summary.
    assert!(edit.apply_measured(42, Some(1_500)));
    assert_eq!(edit.summary.1.as_deref(), Some(" · 1.5 KB"));
}
