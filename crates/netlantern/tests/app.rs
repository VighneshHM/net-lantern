//! The startup library function, as another build would call it: with an
//! extension of its own, in process.

#![cfg(windows)]

use std::ffi::OsString;
use std::process::ExitCode;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::routing::get;
use axum::Router;
use netlantern::{app, host};
use netlantern_server::{AppState, Auth, Extension};
use tokio::sync::oneshot;
use tokio::time::timeout;

const WAIT: Duration = Duration::from_secs(30);

/// Serves `/api/x/probe/ping` and hands the run's `Auth` to the test, which
/// issues the same kind of one-time token the printed URL carries.
struct Probe {
    started: Mutex<Option<oneshot::Sender<Arc<Auth>>>>,
}

impl Extension for Probe {
    fn name(&self) -> &'static str {
        "probe"
    }

    fn routes(&self) -> Router<AppState> {
        Router::new().route("/api/x/probe/ping", get(|| async { "pong" }))
    }

    fn start(&self, state: &AppState) {
        if let Some(started) = self.started.lock().unwrap().take() {
            let _ = started.send(Arc::clone(&state.auth));
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn run_accepts_extensions_and_serves_their_routes() {
    // A pipe of its own, so a running Net Lantern cannot turn this into
    // "already running". This is the only test in this binary.
    std::env::set_var(
        "NETLANTERN_PIPE_NAME",
        format!(r"\\.\pipe\netlantern-test-app-{}", std::process::id()),
    );
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let args = [
        "netlantern",
        "--demo",
        "--no-browser",
        "--no-notify",
        "--port",
        &port.to_string(),
    ]
    .map(OsString::from);

    let (started, auth) = oneshot::channel();
    let (stop, stopped) = oneshot::channel::<()>();
    let probe = Arc::new(Probe {
        started: Mutex::new(Some(started)),
    });
    let run = tokio::spawn(app::run_until(args, vec![probe], async {
        let _ = stopped.await;
    }));
    let auth = timeout(WAIT, auth)
        .await
        .expect("the extension was not started in time")
        .expect("run ended before starting the extension");

    let client = reqwest::Client::builder()
        .cookie_store(true)
        .no_proxy()
        .timeout(WAIT)
        .build()
        .unwrap();
    // Signs in as the dashboard does: posts the login URL's token.
    let url = host::login_url(&auth, port);
    let (_, token) = url.split_once("?t=").unwrap();
    let signed_in = client
        .post(format!("http://127.0.0.1:{port}/api/session"))
        .json(&serde_json::json!({ "token": token }))
        .send()
        .await
        .unwrap();
    assert_eq!(signed_in.status(), 204);
    let pong = client
        .get(format!("http://127.0.0.1:{port}/api/x/probe/ping"))
        .send()
        .await
        .unwrap();
    assert_eq!(pong.status(), 200);
    assert_eq!(pong.text().await.unwrap(), "pong");
    // The connections are closed, so shutdown has nothing to wait for.
    drop(client);

    stop.send(()).unwrap();
    let code = timeout(WAIT, run)
        .await
        .expect("run did not stop in time")
        .expect("run panicked");
    assert_eq!(format!("{code:?}"), format!("{:?}", ExitCode::SUCCESS));
}
