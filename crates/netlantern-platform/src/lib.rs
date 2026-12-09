mod iface_select;
mod link;
mod net;
mod netio;
mod platform;
pub mod sim;
pub mod startup;
mod tcp;
mod types;
mod wifi;
#[cfg(windows)]
pub mod win;

pub use iface_select::{choose_interface, neighbor_mac, neighbor_state, AdapterInfo};
pub use link::{disconnect_reason, DisconnectReason, LinkEvent};
pub use net::{ptr_name, RealNetIo};
pub use netio::{
    lan_url_allowed, HttpResponse, MdnsHost, MdnsService, NetIo, NetbiosInfo, SsdpReply,
};
pub use platform::{
    ArpEntry, FirewallProfileStatus, FirewallRuleState, FirewallStatus, FirewallVerdict, HopReply,
    Interface, InterfaceKind, NeighborState, NetworkCategory, PingReply, Platform, PlatformError,
    TcpProbe,
};
pub use sim::{ScenarioError, SimNetwork};
pub use tcp::tcp_connect_probe;
pub use types::{MacAddr, ParseMacError};
pub use wifi::{
    channel_from_mhz, channel_width_mhz, phy_label, rssi_from_quality, security_label,
    NearbyNetwork, WifiBand, WifiConnection, LOCATION_PERMISSION,
};
#[cfg(windows)]
pub use win::WindowsPlatform;
