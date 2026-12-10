//! Environment of the private headless session.

use crate::host::Host;

pub(crate) fn session_env(host: &Host, runtime: &str) -> Vec<(&'static str, String)> {
    let mesa = host.mesa.display();
    vec![
        ("STILRA_SESSION_BACKEND", "headless".into()),
        ("STILRA_HEADLESS_RENDERER", "vulkan".into()),
        ("WM_VK_RENDER_NODE", "0".into()),
        ("VK_DRIVER_FILES", host.lavapipe_icd()),
        ("LP_NUM_THREADS", "2".into()),
        ("LIBGL_ALWAYS_SOFTWARE", "1".into()),
        ("LIBGL_DRIVERS_PATH", format!("{mesa}/lib/dri")),
        (
            "__EGL_VENDOR_LIBRARY_FILENAMES",
            format!("{mesa}/share/glvnd/egl_vendor.d/50_mesa.json"),
        ),
        ("WM_TEST_ANIMATIONS", "off".into()),
        ("GDK_BACKEND", "wayland".into()),
        ("PULSE_SERVER", format!("unix:{runtime}/pulse")),
    ]
}
