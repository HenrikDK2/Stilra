//! `wm-portal [--ensure]`. Spawned by wm; `--ensure` is the D-Bus activation
//! fallback.
#![forbid(unsafe_code)]

use stilra_app::command_status;

fn main() {
    if !stilra_log::in_session() {
        std::process::exit(1);
    }

    let _logs = stilra_log::init("wm-portal");

    let arguments: Vec<String> = std::env::args().skip(1).collect();

    match arguments.as_slice() {
        [] => command_status("wm-portal", || {
            stilra_app::profiling::on_exit("wm-portal", wm_portal::serve)?;
            Ok(0)
        }),
        [flag] if flag == "--ensure" => command_status("wm-portal --ensure", || {
            if stilra_app::profiling::on_exit("wm-portal", wm_portal::ensure)? {
                Ok(0)
            } else {
                Err("portal did not appear".into())
            }
        }),
        _ => {
            stilra_log::warn!("app", "usage: wm-portal [--ensure]");
            stilra_log::flush();
            std::process::exit(2)
        }
    }
}
