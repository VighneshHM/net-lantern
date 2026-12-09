//! The extension seams the private build plugs into: routes served behind the
//! guard, the route-prefix check at build, and the retention rule.

mod common;

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Arc;
use std::time::Duration;

use axum::routing::get;
use axum::{Json, Router};
use common::{send, Server};
use netlantern_core::RecorderRetention;
use netlantern_server::{largest_recorder_retention, router_with, AppState, Extension};
use serde_json::json;

const DAY: Duration = Duration::from_secs(24 * 3600);

struct Named {
    name: &'static str,
    path: &'static str,
    retention: Option<RecorderRetention>,
}

impl Named {
    fn ping(name: &'static str, path: &'static str) -> Arc<dyn Extension> {
        Arc::new(Self {
            name,
            path,
            retention: None,
        })
    }

    fn retaining(aggregates: u64, episodes: u64) -> Arc<dyn Extension> {
        Arc::new(Self {
            name: "r",
            path: "/api/x/r/ping",
            retention: Some(RecorderRetention {
                aggregates: DAY * aggregates as u32,
                episodes: DAY * episodes as u32,
            }),
        })
    }
}

impl Extension for Named {
    fn name(&self) -> &'static str {
        self.name
    }

    fn routes(&self) -> Router<AppState> {
        Router::new().route(self.path, get(|| async { Json(json!({ "pong": true })) }))
    }

    fn recorder_retention(&self) -> Option<RecorderRetention> {
        self.retention
    }
}

/// A server whose router carries `extensions`.
async fn serve_with(extensions: Vec<Arc<dyn Extension>>) -> Server {
    Server::with_extensions(extensions).await
}

#[tokio::test]
async fn extension_routes_are_served_behind_the_guard() {
    let server = serve_with(vec![Named::ping("test", "/api/x/test/ping")]).await;
    let (client, cookie) = server.login().await;

    let ok = send(
        client
            .get(server.url("/api/x/test/ping"))
            .header("cookie", &cookie),
    )
    .await;
    assert_eq!(ok.status, 200);
    assert_eq!(ok.body, json!({ "pong": true }));

    // No session: refused like any built-in route.
    let anonymous = send(common::browser().get(server.url("/api/x/test/ping"))).await;
    assert_eq!(anonymous.status, 401);

    // A foreign Host (DNS rebinding), even with the cookie.
    let rebound = send(
        common::browser()
            .get(server.url("/api/x/test/ping"))
            .header("cookie", &cookie)
            .header("host", format!("evil.example:{}", server.port)),
    )
    .await;
    assert_eq!(rebound.status, 403);
}

#[tokio::test]
async fn an_extension_route_outside_its_prefix_is_rejected_at_build() {
    let state = Server::start("home").await.state;
    for path in ["/api/devices", "/api/x/other/ping", "/api/x/bad", "/ping"] {
        let state = state.clone();
        let panic = catch_unwind(AssertUnwindSafe(|| {
            router_with(state, &[Named::ping("bad", path)])
        }))
        .expect_err(path);
        let message = panic
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| panic.downcast_ref::<&str>().map(|s| s.to_string()))
            .unwrap();
        assert!(message.contains("\"bad\""), "{message}");
        assert!(message.contains("/api/x/bad/"), "{message}");
        assert!(message.contains(path), "{message}");
    }
    // Inside its prefix, deeper paths and path parameters are fine.
    let _ = router_with(state, &[Named::ping("bad", "/api/x/bad/a/{id}")]);
}

#[tokio::test]
async fn an_extension_name_that_is_not_a_simple_identifier_is_rejected() {
    let state = Server::start("home").await.state;
    for name in ["", "Pro", "a/b", "a b", "..", "x-y"] {
        let state = state.clone();
        assert!(
            catch_unwind(AssertUnwindSafe(|| router_with(
                state,
                &[Named::ping(name, "/api/x/ok/ping")]
            )))
            .is_err(),
            "{name:?}"
        );
    }
}

#[test]
fn largest_recorder_retention_wins() {
    let default = RecorderRetention::default();
    assert_eq!(largest_recorder_retention(&[]), default);
    assert_eq!(
        largest_recorder_retention(&[Named::ping("a", "/api/x/a/p")]),
        default
    );
    // Per field: the largest of the default and every extension's value.
    assert_eq!(
        largest_recorder_retention(&[
            Named::retaining(400, 90),
            Named::ping("a", "/api/x/a/p"),
            Named::retaining(10, 400),
        ]),
        RecorderRetention {
            aggregates: DAY * 400,
            episodes: DAY * 400,
        }
    );
    // An extension never shortens the default.
    assert_eq!(
        largest_recorder_retention(&[Named::retaining(1, 1)]),
        default
    );
}
