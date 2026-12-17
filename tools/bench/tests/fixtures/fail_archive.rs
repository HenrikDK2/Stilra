//! Stand-in `python3` that fails the archive step.
fn main() {
    eprintln!("injected archive failure");
    std::process::exit(71);
}
