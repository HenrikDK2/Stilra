# Choose an app API

Start with a working caller. Check its Cargo features against your app and follow the [architecture contracts](architecture.md#contracts).

## Windows and outputs

| Task | Example |
| --- | --- |
| Show a prompt or menu | [Seek](../../packages/launcher/stilra-seek/src/main.rs) uses `Overlay::dialog`. The [power menu](../../packages/on-screen-display/osd/src/power.rs) uses `Overlay::menu`. |
| Manage a scaled window and popups | [Files](../../packages/file-manager/files/src/app/window.rs) pairs each `DesktopShell` role with its scale. Its [runtime](../../packages/file-manager/files/src/app/services.rs) watches configuration. |
| Draw on multiple outputs | The [screenshot editor](../../packages/screenshot/editor/src/lib.rs) binds `LayerViews` and completes an initial roundtrip. |
| Handle output changes | Compare the [live picker](../../packages/wm/wm-portal-picker/src/feed.rs) and [one-shot topology query](../../packages/wm/wm-portal/src/compositor/wm/topology.rs). Each owns its response to `Done`. |

## Widgets

Start with [`MenuStack::default()`](../../libs/toolkit/ui/src/widgets/menu/stack.rs) for one popup root. Use [`MenuStack::new(view)`](../../packages/file-manager/files/src/app/menu.rs) to preserve a custom view.

[Files](../../packages/file-manager/files/src/app/viewer.rs) uses `ImageView::embedded` for immediate image switches. The [standalone viewer](../../packages/image-viewer/image-viewer/src/main.rs) keeps configured transitions with `ImageView::new`.

## Background work

[Task Manager](../../packages/task-manager/task-manager/src/runtime.rs) creates a bounded `Completions` queue, starts a lane and registers `Runtime::on_completions` before submitting work. Keep both queue capacities explicit. On failed control submission, clear pending state and report the failure.

[Files mounts](../../packages/file-manager/files/src/app/network/service.rs) prepare a service, register events and call `start()` on demand. [`SystemHandle`](../../libs/facade/app/src/system_bus.rs) can accept startup while waiting for the bus. Handle command errors separately.

After attachment fails, repeated starts return the error kind without replaying registrations. Reconnection retries attachment and notifies successful services before returning the first error. [Dispatch](../../libs/facade/app/src/runtime.rs) propagates that error, which can end the runtime loop.

## Verify

Test state changes with [delayed image replies](../../libs/toolkit/ui/src/widgets/image_view/switch_tests.rs) or [menu navigation](../../libs/toolkit/ui/src/widgets/menu/stack/tests.rs). Use [journeys](testing.md#harness) for visible behavior across processes.
