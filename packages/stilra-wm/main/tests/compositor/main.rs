//! Compositor tests in one test binary: hostile clients, in-process cases, input wake, the
//! renderer on lavapipe, the environment of started programs, the report CLI and greeter
//! dumpability. Cases are named `<file>::<case>`.

mod child_env;
mod greeter_dumps;
mod hostile_limits;
mod hostile_new_id;
mod inprocess;
mod input_wake_pass;
mod launcher_link;
mod plugged_while_locked;
mod renderer_lavapipe;
mod report_cli;
mod wallpaper;
