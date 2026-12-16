//! Compositor tests in one test binary: hostile clients, in-process cases, input wake, the
//! renderer on lavapipe and the report CLI. Cases are named `<file>::<case>`.

mod hostile_limits;
mod hostile_new_id;
mod inprocess;
mod input_wake_pass;
mod motion_cost;
mod renderer_lavapipe;
mod report_cli;
