# Choose an app API

Start with a working caller. Check its Cargo features against your app and follow the [architecture contracts](architecture.md#contracts).

## Windows and outputs

| Task | Example |
| --- | --- |
| Show a prompt or menu | [Seek](../../packages/stilra-launcher/main/src/main.rs) uses `Overlay::dialog`. The [power menu](../../packages/stilra-osd/main/src/power.rs) uses `Overlay::menu`. |
| Manage a scaled window and popups | [Files](../../packages/stilra-files/main/src/app/window.rs) pairs each `DesktopShell` role with its scale. Its [runtime](../../packages/stilra-files/main/src/app/services.rs) watches configuration. |
| Draw on multiple outputs | The [screenshot editor](../../packages/stilra-screenshot/editor/src/lib.rs) binds `LayerViews` and completes an initial roundtrip. |
| Handle output changes | Compare the [live picker](../../packages/stilra-wm/portal-picker/src/feed.rs) and [one-shot topology query](../../packages/stilra-wm/portal/src/compositor/wm/topology.rs). Each owns its response to `Done`. |

`DesktopShell::bind_seat` handles pointer and key repeat (zero rate disarms held keys). `shell.frost` enables effects. [Task Manager](../../packages/stilra-task-manager/main/src/runtime.rs) uses `Clipboard::watched`. Replaced selections finish accepted transfers within their deadlines.

[Files settings](../../packages/stilra-files/main/src/app/theme.rs) use [`visit_entries`](../../libs/services/config/src/lexer.rs) for nested blocks with line diagnostics. Use `block_settings` for direct color settings.

## Widgets

Start with [`MenuStack::default()`](../../libs/toolkit/ui/src/widgets/menu/stack.rs) for one popup root. Use [`MenuStack::new(view)`](../../packages/stilra-files/main/src/app/menu.rs) to preserve a custom view. Call `invalidate_layout` after font changes. Scale and row changes invalidate measurements automatically.

Derive hints from [`app_keymap! { shortcuts … }`](../../packages/stilra-files/main/src/app/bindings.rs) with the same overrides as input.

[Files](../../packages/stilra-files/main/src/app/viewer.rs) uses `ImageView::embedded` for immediate image switches. The [standalone viewer](../../packages/stilra-image-viewer/main/src/main.rs) keeps configured transitions with `ImageView::new`. Both share `ImageLayout`; call `advance` while `animating`, bind pinch with `Seat::bind_pinch` and use `ImageMotion::embedded` for zoom-only glides. [`ImageLoader`](../../libs/facade/app/src/image_view.rs) prefetches next then previous (switch `image-view-prefetch`, 192 MiB). Reuse requires unchanged file metadata throughout decode and on access. Retained loaders need `ImageLoader::cancel` on close. Thumbnails, previews and the lock wallpaper ask `JpegScale::for_ratio`; reduced JPEG scales use a scaled inverse DCT (switch `jpeg-dct-scale`).

## Background work

[Task Manager](../../packages/stilra-task-manager/main/src/runtime.rs) creates a bounded `Completions` queue, starts a lane and registers `Runtime::on_completions` before submitting work. Keep both queue capacities explicit. On failed control submission, clear pending state and report the failure.

[Files mounts](../../packages/stilra-files/main/src/app/network/service.rs) prepare a service, register events and call `start()` on demand. [`SystemHandle`](../../libs/facade/app/src/system_bus.rs) can accept startup while waiting for the bus. Handle command errors separately.

After attachment fails, repeated starts return the error kind without replaying registrations. Reconnection retries attachment and notifies successful services before returning the first error. [Dispatch](../../libs/facade/app/src/runtime.rs) propagates that error, which can end the runtime loop.

## Verify

Test state changes with [delayed image replies](../../libs/toolkit/ui/src/widgets/image_view/switch_tests.rs) or [menu navigation](../../libs/toolkit/ui/src/widgets/menu/stack/tests.rs). Use [journeys](testing.md#harness) for visible behavior across processes. [`FilesFixture::system`](../../libs/support/journey/src/files_a/fixture.rs) keeps the default palette. Opt into animation and viewer registration independently.
