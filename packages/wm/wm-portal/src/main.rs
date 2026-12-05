//! `wm-portal [--ensure]`. Spawned by wm; `--ensure` is the D-Bus activation
//! fallback.
#![forbid(unsafe_code)]

use stilra_app::command_status;

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();

    match arguments.as_slice() {
        [] => command_status("wm-portal", || {
            wm_portal::serve()?;
            Ok(0)
        }),
        [flag] if flag == "--ensure" => command_status("wm-portal --ensure", || {
            if wm_portal::ensure()? {
                Ok(0)
            } else {
                Err("portal did not appear".into())
            }
        }),
        _ => {
            eprintln!("usage: wm-portal [--ensure]");
            std::process::exit(2)
        }
    }
}
