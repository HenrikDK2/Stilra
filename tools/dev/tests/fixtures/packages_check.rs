//! Stand-in for `cloud-packages`: an uncached native package set. Checking it must never
//! download packages.

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();

    if args.join(" ") != "native --check" {
        eprintln!("unexpected package preparation");
        return std::process::ExitCode::from(2);
    }

    std::process::ExitCode::FAILURE
}
