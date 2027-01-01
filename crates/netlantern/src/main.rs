//! The `netlantern` executable. It serves the dashboard on 127.0.0.1, prints a
//! one-time login URL and opens it in the browser. A second launch asks the
//! running one to open its dashboard instead of starting another server.
//! `--demo` runs against a simulated network; without it Net Lantern scans the
//! real one (Windows only). `--scan-once`, `--diagnose-once`, `--wifi-once` and
//! `--phone-check` print one report and exit.

use std::process::ExitCode;

#[tokio::main]
async fn main() -> ExitCode {
    netlantern::app::run(vec![]).await
}
