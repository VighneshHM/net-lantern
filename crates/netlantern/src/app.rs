//! The `netlantern` executable's startup, as library functions so another
//! build can pass its own extensions.

use std::ffi::OsString;
use std::future::Future;
use std::io::{self, Write};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::cli::Cli;
use crate::host::{
    self, open_backend, Backend, BackendParts, Host, HostError, HostOptions, Started,
};
#[cfg(windows)]
use crate::instance;
use crate::logging::{init as init_log, install_panic_hook, LogGuard, LogOptions};
use crate::notify::desktop_notifier;
use crate::report;
use netlantern_core::{
    CongestionConfig, CoreError, DiagnoseConfig, DiagnoseManager, DiagnoseStart, EventBus,
    NoopNotifier, Notifier, RunState, ScanConfig, ScanManager, ScanMode, ScanState, StartOutcome,
    WifiService,
};
use netlantern_server::{Extension, HostKind, LogTaps, DEFAULT_PORTS};

/// Runs Net Lantern as the `netlantern` executable does, with this process's
/// command line and `extensions`. Must be called inside a Tokio runtime.
pub async fn run(extensions: Vec<Arc<dyn Extension>>) -> ExitCode {
    run_with_args(std::env::args_os(), extensions).await
}

/// [`run`] with the command line given; the first item is the program name.
/// Like any command-line parser it ends the process on `--help`, `--version`
/// or a bad argument.
pub async fn run_with_args(
    args: impl IntoIterator<Item = OsString>,
    extensions: Vec<Arc<dyn Extension>>,
) -> ExitCode {
    run_until(args, extensions, shutdown_signal()).await
}

/// [`run_with_args`] that serves until `shutdown` completes instead of until
/// Ctrl+C. The one-shot modes exit without it.
pub async fn run_until(
    args: impl IntoIterator<Item = OsString>,
    extensions: Vec<Arc<dyn Extension>>,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> ExitCode {
    let cli = Cli::parse_named(args);
    // Held until the process ends: dropping it flushes the log files.
    let _log_guard = init_logging(&cli);
    install_panic_hook();

    if cli.diagnose_once {
        return diagnose_once(&cli).await;
    }
    if cli.wifi_once {
        return wifi_once(&cli).await;
    }
    if cli.scan_once {
        return scan_once(&cli).await;
    }
    if cli.phone_check {
        return phone_check(&cli).await;
    }

    warn_ignored_data_dir(&cli, false);
    let notifier: Arc<dyn Notifier> = if cli.no_notify {
        Arc::new(NoopNotifier)
    } else {
        desktop_notifier(netlantern_server::product_name(&extensions))
    };
    let opts = HostOptions {
        backend: backend(&cli),
        port: cli.port,
        dev_origins: cli.dev_origin.clone(),
        notifier,
        autostart: None,
        host_kind: HostKind::Exe,
        logs: Some(LogTaps {
            lines: Arc::new(crate::logging::recent_lines),
            problems: Arc::new(crate::logging::recent_problems),
        }),
        on_open: Arc::new(|url| announce(&url, true)),
        pipe_name: pipe_name(),
        extensions,
    };
    let host = match Host::start(opts).await {
        Ok(Started::Running(host)) => host,
        Ok(Started::AlreadyRunning) => {
            print_out("Net Lantern is already running; opened its dashboard.");
            return ExitCode::SUCCESS;
        }
        Err(e) => return fail(&e),
    };

    announce(&host.login_url(), !cli.no_browser);

    match host.serve_until(shutdown).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            print_err(&format!("Net Lantern stopped unexpectedly: {e}"));
            ExitCode::FAILURE
        }
    }
}

/// Logs to stderr, and to daily files under `<data folder>/logs` in a real
/// run. Demo and one-shot modes keep no files. Tokens, session ids and the
/// dashboard URL never go through here: the URL is printed to stdout and
/// handed to the browser only.
fn init_logging(cli: &Cli) -> LogGuard {
    let dir = match backend(cli) {
        Backend::Real { data_dir } if !one_shot(cli) => host::data_dir(
            data_dir.as_deref(),
            std::env::var("LOCALAPPDATA").ok().as_deref(),
        )
        .ok()
        .map(|dir| dir.join("logs")),
        _ => None,
    };
    init_log(LogOptions { dir, stderr: true })
}

/// A mode that prints one report and exits.
fn one_shot(cli: &Cli) -> bool {
    cli.scan_once || cli.diagnose_once || cli.wifi_once || cli.phone_check
}

/// The single-instance pipe for this user (overridable for tests).
#[cfg(windows)]
fn pipe_name() -> String {
    instance::pipe_name()
}

#[cfg(not(windows))]
fn pipe_name() -> String {
    String::new()
}

/// What `cli` asks the server to run against.
fn backend(cli: &Cli) -> Backend {
    match &cli.demo {
        Some(scenario) => Backend::Demo {
            scenario: scenario.clone(),
            time_scale: cli.time_scale,
        },
        None => Backend::Real {
            data_dir: cli.data_dir.clone(),
        },
    }
}

/// Prints `e` and returns its exit code: 2 when real scanning is not
/// available here, 1 otherwise.
fn fail(e: &HostError) -> ExitCode {
    print_err(&e.to_string());
    match e {
        HostError::Unsupported => ExitCode::from(2),
        _ => ExitCode::FAILURE,
    }
}

/// `--data-dir` does nothing in demo mode or a one-shot mode (`in_memory`);
/// says so.
fn warn_ignored_data_dir(cli: &Cli, in_memory: bool) {
    if cli.data_dir.is_some() && (cli.demo.is_some() || in_memory) {
        let why = if cli.demo.is_some() {
            "demo mode; demo data stays in memory"
        } else {
            "this one-shot mode; nothing is kept on disk"
        };
        print_err(&format!("Warning: --data-dir is ignored in {why}."));
    }
}

/// The platform, network access and a throwaway store for a one-shot mode.
/// The error is the exit code, after the reason has been printed.
fn build_backend(cli: &Cli) -> Result<BackendParts, ExitCode> {
    warn_ignored_data_dir(cli, true);
    let backend = match &cli.demo {
        Some(scenario) => Backend::Demo {
            scenario: scenario.clone(),
            time_scale: cli.time_scale,
        },
        None => Backend::Memory,
    };
    open_backend(&backend).map_err(|e| fail(&e))
}

/// `--scan-once`: one quick scan (a deep one with `--deep`) against a
/// throwaway store, the result as a table on stdout. No pipe, no server.
async fn scan_once(cli: &Cli) -> ExitCode {
    let (platform, netio, store) = match build_backend(cli) {
        Ok(backend) => backend,
        Err(code) => return code,
    };
    let manager = ScanManager::new(
        platform,
        netio,
        Arc::new(EventBus::new(256)),
        store.clone(),
        ScanConfig::default(),
    );

    let mode = if cli.deep {
        print_err("Deep scan: only scan networks you own or have permission to scan.");
        match manager.set_scan_consent(true).await {
            Ok(_) => ScanMode::Deep,
            Err(CoreError::NotConnected) => {
                print_err("This computer is not connected to a network.");
                return ExitCode::FAILURE;
            }
            Err(e) => {
                print_err(&format!("Could not start the deep scan: {e}"));
                return ExitCode::FAILURE;
            }
        }
    } else {
        ScanMode::Quick
    };

    let started = Instant::now();
    let id = match manager.start(mode).await {
        Ok(StartOutcome::Started(id) | StartOutcome::AlreadyRunning(id)) => id,
        Err(CoreError::NotConnected) => {
            print_err("This computer is not connected to a network.");
            return ExitCode::FAILURE;
        }
        Err(e) => {
            print_err(&format!("Could not start the scan: {e}"));
            return ExitCode::FAILURE;
        }
    };

    let snapshot = loop {
        match manager.snapshot(id).await {
            Ok(Some(s)) if s.state != ScanState::Running => break s,
            Ok(Some(_)) => tokio::time::sleep(Duration::from_millis(100)).await,
            Ok(None) | Err(_) => {
                print_err("The scan stopped without a result.");
                return ExitCode::FAILURE;
            }
        }
    };
    let elapsed = started.elapsed();
    if snapshot.state != ScanState::Done {
        print_err(
            snapshot
                .error
                .as_deref()
                .unwrap_or("The scan did not finish."),
        );
        return ExitCode::FAILURE;
    }

    let devices = match manager.current_network().await {
        Ok(Some(network)) => store.list_devices(network).await,
        Ok(None) => Ok(Vec::new()),
        Err(e) => {
            print_err(&format!("Could not read the scan results: {e}"));
            return ExitCode::FAILURE;
        }
    };
    match devices {
        Ok(devices) => {
            // A closed stdout just ends the output.
            let mut out = report::render(&devices, elapsed);
            if cli.deep {
                out.push('\n');
                for line in report::deep_lines(&devices) {
                    out.push_str(&line);
                    out.push('\n');
                }
            }
            let _ = write!(io::stdout(), "{out}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            print_err(&format!("Could not read the scan results: {e}"));
            ExitCode::FAILURE
        }
    }
}

/// `--diagnose-once`: one diagnosis against a throwaway backend, printed as
/// text. No pipe, no server. The verdict does not change the exit code.
async fn diagnose_once(cli: &Cli) -> ExitCode {
    let (platform, netio, _store) = match build_backend(cli) {
        Ok(backend) => backend,
        Err(code) => return code,
    };
    let wifi = Arc::new(WifiService::new(
        Arc::clone(&platform),
        CongestionConfig::default(),
    ));
    let manager = DiagnoseManager::new(
        platform,
        netio,
        wifi,
        Arc::new(EventBus::new(256)),
        DiagnoseConfig::default(),
    );
    let (DiagnoseStart::Started(id) | DiagnoseStart::AlreadyRunning(id)) = manager.start().await;
    match manager.wait(id).await {
        Some(run) if run.state != RunState::Failed => {
            let _ = write!(io::stdout(), "{}", report::diagnosis_report(&run));
            ExitCode::SUCCESS
        }
        Some(run) => stopped(run.error.as_deref()),
        None => stopped(None),
    }
}

fn stopped(error: Option<&str>) -> ExitCode {
    print_err(&format!(
        "The diagnosis stopped: {}",
        error.unwrap_or("no result was recorded")
    ));
    ExitCode::FAILURE
}

/// `--wifi-once`: the current connection and one nearby scan, as text. A
/// location-permission message is a normal report, so the exit code is 0.
async fn wifi_once(cli: &Cli) -> ExitCode {
    let (platform, _netio, _store) = match build_backend(cli) {
        Ok(backend) => backend,
        Err(code) => return code,
    };
    let wifi = WifiService::new(platform, CongestionConfig::default());
    let status = wifi.status().await;
    let nearby = wifi.nearby(Duration::ZERO).await;
    let _ = write!(io::stdout(), "{}", report::wifi_report(&status, &nearby));
    ExitCode::SUCCESS
}

/// `--phone-check`: the network category and this program's firewall rules for
/// the dashboard port, as text. Only reads; changes no setting.
async fn phone_check(cli: &Cli) -> ExitCode {
    let (platform, _netio, _store) = match build_backend(cli) {
        Ok(backend) => backend,
        Err(code) => return code,
    };
    let exe = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(e) => {
            print_err(&format!(
                "Could not tell where Net Lantern is running from: {e}"
            ));
            return ExitCode::FAILURE;
        }
    };
    let port = cli.port.unwrap_or(*DEFAULT_PORTS.start());
    let category = platform.network_category().await;
    let firewall = platform.firewall_status(&exe, port).await;
    let _ = write!(
        io::stdout(),
        "{}",
        report::phone_report(&category, &firewall)
    );
    ExitCode::SUCCESS
}

/// Prints the dashboard URL on stdout (the e2e harness reads this line), then
/// opens it in the browser if asked. The URL carries a one-time token, so it
/// is never logged.
fn announce(url: &str, open: bool) {
    print_out(&format!("Net Lantern running at {url}"));
    if open {
        if let Err(e) = webbrowser::open(url) {
            log_browser_failure(&e);
        }
    }
}

/// Logs why the browser did not open. Only the error is logged, never the URL.
fn log_browser_failure(e: &io::Error) {
    tracing::warn!("could not open the browser: {e}");
}

/// Completes on Ctrl+C.
async fn shutdown_signal() {
    if tokio::signal::ctrl_c().await.is_ok() {
        tracing::info!("shutting down");
    } else {
        // No handler means no clean way to stop; keep serving.
        std::future::pending::<()>().await;
    }
}

// `println!` and `eprintln!` panic when the stream is closed; a launcher that
// went away must not take the server down.
fn print_out(line: &str) {
    let _ = writeln!(io::stdout(), "{line}");
}

fn print_err(line: &str) {
    let _ = writeln!(io::stderr(), "{line}");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_launch_or_phone_url_reaches_the_logs() {
        let url = "http://127.0.0.1:7878/?t=0123456789abcdef";
        let lines = crate::logging::capture_lines(|| {
            // The launch announcement, and the on_open callback a second
            // launch triggers.
            announce(url, false);
            let on_open: Arc<dyn Fn(String) + Send + Sync> = Arc::new(|url| announce(&url, false));
            on_open(url.to_string());
            // The failure path logs the error only.
            log_browser_failure(&io::Error::other("no browser found"));
            tracing::info!("canary-marker");
        });
        // The capture works, and saw the failure line.
        assert!(
            lines.iter().any(|l| l.contains("canary-marker")),
            "{lines:?}"
        );
        assert!(
            lines
                .iter()
                .any(|l| l.contains("could not open the browser")),
            "{lines:?}"
        );
        assert!(
            lines
                .iter()
                .all(|l| !l.contains("?t=") && !l.contains("0123456789abcdef")),
            "{lines:?}"
        );
    }
}
