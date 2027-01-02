//! Net Lantern HTTP/WebSocket server: the security layer (launch tokens, sessions,
//! Host/Origin guard), the structured error type, the REST routes, the
//! WebSocket event stream, the embedded UI, binding a port to serve on, and
//! phone access (a second listener on the LAN).

mod assets;
mod auth;
mod debug_info;
mod error;
mod extension;
mod guard;
mod phone;
mod refusals;
mod routes;
mod serve;
mod state;
mod ws;

pub use auth::{Auth, AuthLimits, SessionKind};
pub use debug_info::Redactor;
pub use error::ApiError;
pub use extension::{
    largest_recorder_retention, product_name, Extension, StopFuture, PRODUCT_NAME,
};
pub use guard::{guard, AccessPolicy, GuardState, SESSION_COOKIE};
pub use phone::{
    LanBinder, LoopbackLanBinder, PhoneAccess, PhoneState, PhoneStatus, RealLanBinder,
};
pub use refusals::RefusalLog;
pub use routes::{router, router_with};
pub use serve::{bind, run, ServeError, DEFAULT_PORTS};
pub use state::{AppState, Autostart, HostInfo, HostKind, LogTaps, MonitorParts};
