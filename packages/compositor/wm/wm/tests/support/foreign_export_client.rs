//! `xdg-foreign-v2` mode of the protocols client.
//!
//! `proto-export`: maps window `first` and `second`, exports `first`, imports
//! the handle and parents `second` to it (prints `parented`), withdraws the
//! export (prints `imported destroyed`), then imports an unknown handle
//! (prints `imported destroyed` again).
use super::protocols_client::{Probe, map_window};
use super::*;
use std::sync::{Arc, Mutex};
use wayland_client::globals::GlobalList;
use wayland_protocols::xdg::foreign::zv2::client::{
    zxdg_exported_v2 as exported, zxdg_exporter_v2 as exporter, zxdg_imported_v2 as imported,
    zxdg_importer_v2 as importer,
};

type Queue = wayland_client::EventQueue<Probe>;

/// The handle string from `zxdg_exported_v2.handle`.
type Handle = Arc<Mutex<Option<String>>>;

pub(super) fn run(
    globals: &GlobalList,
    queue: &mut Queue,
    probe: &mut Probe,
) -> Result<(), Box<dyn std::error::Error>> {
    let q = &queue.handle();
    let exporter: exporter::ZxdgExporterV2 = globals.bind(q, 1..=1, ())?;
    let importer: importer::ZxdgImporterV2 = globals.bind(q, 1..=1, ())?;
    let (first, _first_role, _first_file) = map_window(globals, queue, probe)?;
    probe.configured = false;
    let (second, _second_role, _second_file) = map_window(globals, queue, probe)?;

    let handle = Handle::default();
    let export = exporter.export_toplevel(&first, q, handle.clone());
    queue.roundtrip(probe)?;
    let name = handle.lock().unwrap().clone().ok_or("no handle")?;

    let import = importer.import_toplevel(name, q, ());
    import.set_parent_of(&second);
    queue.roundtrip(probe)?;
    eprintln!("parented");

    export.destroy();
    queue.roundtrip(probe)?;

    importer.import_toplevel("no-such-handle".into(), q, ());
    queue.roundtrip(probe)?;

    Ok(())
}

impl Dispatch<exported::ZxdgExportedV2, Handle> for Probe {
    fn event(
        _: &mut Self,
        _: &exported::ZxdgExportedV2,
        event: exported::Event,
        handle: &Handle,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let exported::Event::Handle { handle: name } = event {
            *handle.lock().unwrap() = Some(name);
        }
    }
}

impl Dispatch<imported::ZxdgImportedV2, ()> for Probe {
    fn event(
        _: &mut Self,
        _: &imported::ZxdgImportedV2,
        event: imported::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let imported::Event::Destroyed = event {
            eprintln!("imported destroyed");
        }
    }
}

delegate_noop!(Probe: ignore exporter::ZxdgExporterV2);
delegate_noop!(Probe: ignore importer::ZxdgImporterV2);
