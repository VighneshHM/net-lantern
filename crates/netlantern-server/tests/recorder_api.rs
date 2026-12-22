//! The flight recorder's routes, end to end: a real server on `127.0.0.1:0`
//! with `reqwest` (cookie store on) as the browser. The recorder is built but
//! not started here, so what is served is what the test stored or published.

mod common;

use common::{send, within, Server};
use futures::StreamExt;
use netlantern_core::recorder::{Confidence, Culprit, Episode, EpisodeKind, Layer, Verdict};
use netlantern_core::{Aggregate, EventKind, LinkKind, LinkSnapshot, Probe, Second};
use serde_json::Value;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::Message;

const HOUR_MS: i64 = 3_600_000;
const DAY_MS: i64 = 24 * HOUR_MS;

fn second(at: i64) -> Second {
    Second {
        at,
        link: LinkSnapshot {
            kind: LinkKind::Wifi,
            connected: true,
            rssi_dbm: Some(-50),
            bssid: None,
        },
        events: Vec::new(),
        router: Probe::Answered { rtt_ms: 2.0 },
        upstream: Vec::new(),
        isp: Probe::NotProbed,
        internet: Probe::NoAnswer,
        internet_tcp: false,
        dns: Probe::NotProbed,
        portal: None,
    }
}

fn episode(started_at: i64, ended_at: i64) -> Episode {
    Episode {
        id: None,
        network_id: None,
        started_at,
        ended_at,
        kind: EpisodeKind::Outage,
        verdict: Verdict {
            culprit: Culprit::InternetBeyond,
            sub_cause: None,
            confidence: Confidence::Medium,
            missing: Vec::new(),
            evidence: Vec::new(),
        },
    }
}

async fn get(server: &Server, cookie: &str, path: &str) -> (u16, Value) {
    let client = common::browser();
    let r = send(client.get(server.url(path)).header("cookie", cookie)).await;
    (r.status, r.body)
}

#[tokio::test]
async fn recorder_status_is_served() {
    let s = Server::start("home").await;
    let (_, cookie) = s.login().await;
    let (status, body) = get(&s, &cookie, "/api/recorder").await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["state"], "stopped");
    assert_eq!(body["last"], Value::Null);

    let (status, body) = get(&s, &cookie, "/api/recorder/recent").await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body, serde_json::json!([]));
}

#[tokio::test]
async fn episodes_default_to_the_last_24_hours() {
    let s = Server::start("home").await;
    let (_, cookie) = s.login().await;
    let now = s.state.clock.now_ms();
    let store = &s.state.store;
    store
        .insert_episode(
            &episode(now - HOUR_MS, now - HOUR_MS + 60_000),
            &[second(1)],
        )
        .await
        .unwrap();
    store
        .insert_episode(&episode(now - 3 * DAY_MS, now - 3 * DAY_MS + 5_000), &[])
        .await
        .unwrap();

    let (status, body) = get(&s, &cookie, "/api/recorder/episodes").await;
    assert_eq!(status, 200, "{body}");
    let list = body.as_array().unwrap();
    assert_eq!(list.len(), 1, "{body}");
    assert_eq!(list[0]["kind"], "outage");
    assert!(
        list[0].get("seconds").is_none(),
        "the list omits seconds: {body}"
    );

    let from = now - 4 * DAY_MS;
    let (_, body) = get(&s, &cookie, &format!("/api/recorder/episodes?from={from}")).await;
    assert_eq!(body.as_array().unwrap().len(), 2, "{body}");

    store
        .insert_aggregates(&[Aggregate {
            network_id: None,
            layer: Layer::Router,
            bucket_start: now - HOUR_MS,
            min_ms: Some(1.0),
            avg_ms: Some(2.0),
            max_ms: Some(3.0),
            sent: 10,
            lost: 0,
        }])
        .await
        .unwrap();
    let (status, body) = get(&s, &cookie, "/api/recorder/aggregates").await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body.as_array().unwrap().len(), 1, "{body}");
    assert_eq!(body[0]["layer"], "router");
}

#[tokio::test]
async fn coverage_returns_merged_spans() {
    let s = Server::start("home").await;
    let (_, cookie) = s.login().await;
    let router = |bucket_start| Aggregate {
        network_id: None,
        layer: Layer::Router,
        bucket_start,
        min_ms: Some(1.0),
        avg_ms: Some(2.0),
        max_ms: Some(3.0),
        sent: 10,
        lost: 0,
    };
    s.state
        .store
        .insert_aggregates(&[router(0), router(10_000), router(50_000)])
        .await
        .unwrap();
    let (status, body) = get(&s, &cookie, "/api/recorder/coverage?from=0&to=100000").await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        body,
        serde_json::json!([
            { "start": 0, "end": 20_000 },
            { "start": 50_000, "end": 60_000 }
        ])
    );
}

#[tokio::test]
async fn coverage_rejects_from_after_to() {
    let s = Server::start("home").await;
    let (_, cookie) = s.login().await;
    let (status, body) = get(&s, &cookie, "/api/recorder/coverage?from=2000&to=1000").await;
    assert_eq!(status, 400, "{body}");
    assert_eq!(body["code"], "bad_request");
}

#[tokio::test]
async fn episode_detail_includes_seconds_and_404s_when_missing() {
    let s = Server::start("home").await;
    let (_, cookie) = s.login().await;
    let now = s.state.clock.now_ms();
    let id = s
        .state
        .store
        .insert_episode(
            &episode(now - 2_000, now),
            &[second(now - 1_000), second(now)],
        )
        .await
        .unwrap();

    let (status, body) = get(&s, &cookie, &format!("/api/recorder/episodes/{}", id.0)).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["episode"]["id"], id.0);
    assert_eq!(body["seconds"].as_array().unwrap().len(), 2);

    let (status, body) = get(&s, &cookie, "/api/recorder/episodes/9999").await;
    assert_eq!(status, 404, "{body}");
    assert_eq!(body["code"], "not_found");
}

#[tokio::test]
async fn bad_ranges_are_400() {
    let s = Server::start("home").await;
    let (_, cookie) = s.login().await;
    for base in ["/api/recorder/episodes", "/api/recorder/aggregates"] {
        for query in [
            "from=2000&to=1000",
            "from=0&to=34560001000",
            "from=abc",
            "from=-5&to=-10",
            "from=-9223372036854775808",
        ] {
            let (status, body) = get(&s, &cookie, &format!("{base}?{query}")).await;
            assert_eq!(status, 400, "{base}?{query}: {body}");
            assert_eq!(body["code"], "bad_request");
        }
        // A lone `to`, and a negative range, are fine.
        for query in ["to=1000", "from=-10&to=-5"] {
            let (status, body) = get(&s, &cookie, &format!("{base}?{query}")).await;
            assert_eq!(status, 200, "{base}?{query}: {body}");
        }
        // Exactly 400 days is allowed.
        let (status, body) = get(&s, &cookie, &format!("{base}?from=0&to={}", 400 * DAY_MS)).await;
        assert_eq!(status, 200, "{body}");
    }
}

#[tokio::test]
async fn recorder_routes_need_a_session() {
    let s = Server::start("home").await;
    let client = common::browser();
    for path in [
        "/api/recorder",
        "/api/recorder/recent",
        "/api/recorder/episodes",
        "/api/recorder/episodes/1",
        "/api/recorder/aggregates",
    ] {
        let r = send(client.get(s.url(path))).await;
        assert_eq!(r.status, 401, "{path}");
    }
}

#[tokio::test]
async fn episode_events_reach_the_websocket() {
    let s = Server::start("home").await;
    let (_, cookie) = s.login().await;
    let mut request = format!("ws://127.0.0.1:{}/api/events", s.port)
        .into_client_request()
        .unwrap();
    request
        .headers_mut()
        .insert("cookie", cookie.parse().unwrap());
    request
        .headers_mut()
        .insert("origin", s.origin().parse().unwrap());
    let (mut ws, _) = within("the handshake", tokio_tungstenite::connect_async(request))
        .await
        .unwrap();

    s.state
        .bus
        .publish(EventKind::RecorderEpisodeStarted { at: 5 });
    s.state.bus.publish(EventKind::RecorderEpisodeEnded {
        episode: episode(5, 9),
    });
    s.state
        .bus
        .publish(EventKind::RecorderEpisodeDiscarded { started_at: 11 });

    let mut seen = Vec::new();
    within("the recorder events", async {
        while seen.len() < 3 {
            let Some(Ok(Message::Text(text))) = ws.next().await else {
                continue;
            };
            let v: Value = serde_json::from_str(&text).unwrap();
            if v["type"].as_str().unwrap().starts_with("recorder.") {
                seen.push(v);
            }
        }
    })
    .await;
    assert_eq!(seen[0]["type"], "recorder.episode_started");
    assert_eq!(seen[0]["data"]["at"], 5);
    assert_eq!(seen[1]["type"], "recorder.episode_ended");
    assert_eq!(seen[1]["data"]["episode"]["started_at"], 5);
    assert_eq!(seen[2]["type"], "recorder.episode_discarded");
    assert_eq!(seen[2]["data"]["started_at"], 11);
}

#[tokio::test]
async fn delete_all_data_clears_the_recorder_and_restarts_it() {
    let s = Server::start("home").await;
    let (client, cookie) = s.login().await;
    s.state.recorder.start();
    within("a recorded second", async {
        while s.state.recorder.recent().is_empty() {
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    })
    .await;
    let now = s.state.clock.now_ms();
    s.state
        .store
        .insert_episode(&episode(now - 2_000, now), &[second(now)])
        .await
        .unwrap();
    // (`from=0` would be over the 400-day limit against today's clock.)
    let list = format!("/api/recorder/episodes?from={}", now - DAY_MS);
    let (_, body) = get(&s, &cookie, &list).await;
    assert_eq!(body.as_array().unwrap().len(), 1, "{body}");

    let reset_at = s.state.clock.now_ms();
    let r = send(
        client
            .post(s.url("/api/data/reset"))
            .header("cookie", &cookie)
            .json(&serde_json::json!({ "confirm": "delete all data" })),
    )
    .await;
    assert_eq!(r.status, 204, "{}", r.body);

    // The recorder runs again at once, so a second from the new run may
    // already be there; none from before the reset may be.
    let (_, recent) = get(&s, &cookie, "/api/recorder/recent").await;
    for sec in recent.as_array().unwrap() {
        assert!(sec["at"].as_i64().unwrap() >= reset_at, "{sec}");
    }
    let (_, body) = get(&s, &cookie, &list).await;
    assert_eq!(body, serde_json::json!([]));
    // Recording again: the state follows the first tick of the new run.
    within("the recorder to record again", async {
        loop {
            let (_, status) = get(&s, &cookie, "/api/recorder").await;
            if status["state"] == "recording" {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    })
    .await;
    s.state.recorder.stop().await;
}
