//! `wm-portal [--ensure]`. Spawned by wm; `--ensure` is the D-Bus activation
//! fallback.
#![forbid(unsafe_code)]

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();

    let code = match arguments.as_slice() {
        [] => match wm_portal::serve() {
            Ok(()) => 0,
            Err(error) => {
                eprintln!("wm-portal: {error}");
                1
            }
        },
        [flag] if flag == "--ensure" => match wm_portal::ensure() {
            Ok(true) => 0,
            Ok(false) => {
                eprintln!("wm-portal --ensure: portal did not appear");
                1
            }
            Err(error) => {
                eprintln!("wm-portal --ensure: {error}");
                1
            }
        },
        _ => {
            eprintln!("usage: wm-portal [--ensure]");
            2
        }
    };

    std::process::exit(code)
}
