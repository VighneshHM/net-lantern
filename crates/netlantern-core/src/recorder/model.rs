//! The recorder's plain data: one row per second, the layers, and the verdict.

use netlantern_platform::LinkEvent;
use serde::{Deserialize, Serialize};

use crate::model::NetworkId;

/// The layers of the path, in bottom-up order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Layer {
    Link,
    Router,
    Upstream,
    Isp,
    Internet,
    Dns,
}

/// The result of one probe in one second.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Probe {
    Answered { rtt_ms: f64 },
    NoAnswer,
    NotProbed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkKind {
    Wifi,
    Ethernet,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LinkSnapshot {
    pub kind: LinkKind,
    pub connected: bool,
    pub rssi_dbm: Option<i32>,
    pub bssid: Option<String>,
}

/// One row of the 1 s ring buffer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Second {
    pub at: i64,
    pub link: LinkSnapshot,
    /// Link events that arrived during this second.
    pub events: Vec<LinkEvent>,
    /// Ping, or ARP resolve when the gateway has never answered ping.
    pub router: Probe,
    /// One per private hop between router and ISP, in route order.
    pub upstream: Vec<Probe>,
    /// `NotProbed` when no ISP hop is known.
    pub isp: Probe,
    /// 1.1.1.1 and 8.8.8.8 alternately, TCP 443 when ping is blocked.
    pub internet: Probe,
    /// A TCP check ran alongside this second's internet ping, so a
    /// `NoAnswer` there means both failed (see `assess`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub internet_tcp: bool,
    /// `NotProbed` on seconds without a DNS check.
    pub dns: Probe,
    /// `Some(true)` when the captive-portal probe matched this second.
    pub portal: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LayerState {
    Ok,
    Degraded,
    Failed,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EpisodeKind {
    Outage,
    Degradation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Culprit {
    WifiConnection,
    Adapter,
    Router,
    ModemOrUpstream,
    Isp,
    InternetBeyond,
    WiderInternet,
    Dns,
    SignInPage,
    NotSure,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubCause {
    AccessPointWentAway,
    ThisPcDisconnected,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Confidence {
    High,
    Medium,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Missing {
    Asleep,
    ProbesMissing(Layer),
    MixedEvidence,
    /// A layer below the culprit also missed pings as it failed.
    LowerLayerMissed,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Evidence {
    pub at: i64,
    pub layer: Option<Layer>,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Verdict {
    pub culprit: Culprit,
    pub sub_cause: Option<SubCause>,
    pub confidence: Confidence,
    pub missing: Vec<Missing>,
    pub evidence: Vec<Evidence>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct EpisodeId(pub i64);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Episode {
    pub id: Option<EpisodeId>,
    pub network_id: Option<NetworkId>,
    pub started_at: i64,
    pub ended_at: i64,
    pub kind: EpisodeKind,
    pub verdict: Verdict,
}
