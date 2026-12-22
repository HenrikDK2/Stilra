//! `tools/scripts/dev/run`, built once by Cargo for its tests. The source stays beside its shim,
//! which compiles it with plain rustc.

#[path = "../../../scripts/dev/lib/run.rs"]
mod run;

fn main() -> std::process::ExitCode {
    run::main()
}
