/// Test time scale; only the headless backend honors it.
pub fn for_backend(backend: &str) -> u32 {
    if backend == "headless" {
        stilra_os_api::time::scale()
    } else {
        1
    }
}
