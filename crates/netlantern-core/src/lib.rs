//! Net Lantern core: scan data model, sweep targets, event bus, and the quick scan.

mod diagnose;
pub mod discover;
mod error;
mod events;
pub mod identify;
mod model;
pub mod monitor;
pub mod recorder;
mod scan;
mod store;
mod targets;
mod updates;
mod wifi;

pub use diagnose::{
    classify_portal, explanation, fix, gather_dns, gather_internet, gather_link, gather_router,
    gather_website, headline, judge_dns, judge_internet, judge_link, judge_router, judge_website,
    skipped, verdict, DiagnoseConfig, DiagnoseManager, DiagnoseStart, DiagnosisId, DiagnosisRun,
    DnsLookup, DnsProbe, Finding, InternetProbe, Layer, LayerResult, LayerStatus, LinkProbe,
    PingStats, PortalCheck, RouterProbe, RunState, TcpCheck, Verdict, WebsiteOutcome, WebsiteProbe,
    WifiReading,
};
pub use error::{CoreError, NEW_ROUTER_TEXT, NO_DECISION_TEXT};
pub use events::{Event, EventBus, EventKind};
pub use identify::classify::{classify, Classification, Signals};
pub use identify::names::{announced_name, clean_name, looks_generated};
pub use identify::os::OsGuess;
pub use identify::upnp::{parse_upnp_description, UpnpDescription};
pub use model::{
    DeepFindings, Device, DeviceId, DeviceType, NetworkId, OpenPort, PortInfo, ScanId, ScanMode,
    ScanSnapshot, ScanStage, ScanState, Service, Sighting, API_VERSION,
};
pub use monitor::{
    should_notify, AckOutcome, Alert, AlertEngine, AlertFilter, AlertId, AlertKey, AlertState,
    Check, CheckOutcome, Clock, Decision, DeviceChecks, DeviceTick, EndReason, Incident,
    IncidentId, LossWindow, Metric, MetricPoint, MetricSeries, Monitor, MonitorConfig,
    MonitorState, MonitorStatus, MonitorTick, NoopNotifier, Notifier, Reading, Resolution,
    Retention, Rule, RuleSettings, Sample, SessionId, SessionSpan, Severity, SystemClock, Target,
    TickResult, TimelineEvent, TimelineKind, TokioClock,
};
// `Layer` and `Verdict` also exist in `diagnose`; the recorder's are at
// `recorder::Layer` and `recorder::Verdict`.
pub use recorder::{
    assess, Assessment, Confidence, Culprit, Episode, EpisodeId, EpisodeKind, EpisodeTracker,
    Evidence, LayerState, LinkKind, LinkSnapshot, Missing, Probe, Recorder, RecorderConfig,
    RecorderRetention, RecorderState, RecorderStatus, Second, SubCause, TrackerOutput,
};
pub use scan::{ReplacedRouter, ScanConfig, ScanManager, StartOutcome};
pub use store::{
    Aggregate, Db, DevicePatch, PresenceSighting, Store, StoreError, PHONE_ACCESS_KEY,
};
pub use targets::{scan_targets, MAX_SWEEP_PREFIX};
pub use updates::{UpdateStatus, Updates, RELEASES_API, RELEASES_PAGE_PREFIX, UPDATE_CHECK_KEY};
pub use wifi::{
    analyze_congestion, ChannelLoad, Congestion, CongestionConfig, CurrentLoad, NearbyScan,
    WifiService, WifiStatus,
};
