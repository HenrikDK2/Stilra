//! Stand-in `nix`: only the integration test's child PATH contains it.
use std::os::unix::process::CommandExt;
use std::process::Command;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    assert!(
        args.first().map(String::as_str) == Some("develop")
            && args.get(1).map(String::as_str) == Some("."),
        "expected `develop .`"
    );
    assert!(
        std::env::var_os("CARGO_TARGET_DIR").is_none()
            && std::env::var_os("STILRA_DEV_ENV").is_none(),
        "target shell must not inherit build variables"
    );
    let (mut isolated, mut locked) = (false, false);
    let mut rest = &args[..];
    while let Some((head, tail)) = rest.split_first() {
        rest = tail;
        match head.as_str() {
            "-i" | "--ignore-environment" => isolated = true,
            "--no-update-lock-file" => locked = true,
            "--command" => break,
            _ => {}
        }
    }
    assert!(
        isolated && locked && !rest.is_empty(),
        "bad nix develop flags"
    );
    println!(
        "entered target shell: {}",
        std::env::current_dir().unwrap().display()
    );
    let error = Command::new(&rest[0]).args(&rest[1..]).exec();
    eprintln!("exec {}: {error}", rest[0]);
    std::process::exit(127);
}
