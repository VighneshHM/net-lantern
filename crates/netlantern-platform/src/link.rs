//! Link events: the Wi-Fi and interface changes the platform reports as they
//! happen, plus the pure mapping from a WLAN reason code to who caused a
//! disconnect.

use serde::{Deserialize, Serialize};

/// Which side ended a Wi-Fi connection, as far as the reason code says.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DisconnectReason {
    /// The network went away: it vanished, stopped answering or dropped us.
    AccessPointWentAway,
    /// The user, Windows or the Wi-Fi driver on this PC ended the connection.
    ThisPcDisconnected,
    /// The reason code says neither, or there was none.
    Unknown,
}

/// One change to the laptop's network link. `at` is Unix milliseconds on
/// Windows and scenario milliseconds in the simulator.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum LinkEvent {
    WifiDisconnected {
        at: i64,
        reason: DisconnectReason,
        /// The WLAN reason code Windows reported, when there was one.
        raw_reason: Option<u32>,
    },
    WifiConnected {
        at: i64,
        bssid: Option<String>,
    },
    WifiRoamed {
        at: i64,
        from: Option<String>,
        to: Option<String>,
    },
    InterfaceDown {
        at: i64,
    },
    InterfaceUp {
        at: i64,
    },
    AddressChanged {
        at: i64,
    },
}

/// `WLAN_REASON_CODE_*` values (`wlanapi.h`), spelled out so this pure mapping
/// builds and is tested on every platform. The Windows module checks each one
/// against the `windows` crate's constant.
pub mod reason_code {
    /// The network is no longer available.
    pub const NETWORK_NOT_AVAILABLE: u32 = 0x0002_800B;
    /// The network is not visible any more.
    pub const NOT_VISIBLE: u32 = 0x0002_8002;
    /// No access point is visible: its beacons stopped.
    pub const NO_VISIBLE_AP: u32 = 0x0003_8014;
    /// The association was lost and no access point was found to roam to.
    pub const ROAMING_FAILURE: u32 = 0x0003_8008;
    /// The user or Windows cancelled the connection.
    pub const USER_CANCELLED: u32 = 0x0003_8001;
    /// The Wi-Fi driver failed an operation.
    pub const DRIVER_OPERATION_FAILURE: u32 = 0x0003_800C;
    /// Windows disconnected because the profile was changed or deleted.
    pub const PROFILE_CHANGED_OR_DELETED: u32 = 0x0002_800C;
}

/// Who ended the connection, from a `WLAN_REASON_CODE`. Only codes that clearly
/// name a side map to one; everything else is `Unknown`, so the PC is never
/// blamed on a guess.
///
/// Ruling: `WLAN_REASON_CODE_DRIVER_DISCONNECTED` (0x3800B) and
/// `WLAN_REASON_CODE_NO_AUTO_CONNECTION` (0x28001) are `Unknown`, not this PC.
/// Windows logs the driver code for unexplained drops, AP-side loss included,
/// and the verdict must never blame "your PC" on a guess.
pub fn disconnect_reason(wlan_reason_code: u32) -> DisconnectReason {
    use reason_code::*;
    match wlan_reason_code {
        NETWORK_NOT_AVAILABLE | NOT_VISIBLE | NO_VISIBLE_AP | ROAMING_FAILURE => {
            DisconnectReason::AccessPointWentAway
        }
        USER_CANCELLED | DRIVER_OPERATION_FAILURE | PROFILE_CHANGED_OR_DELETED => {
            DisconnectReason::ThisPcDisconnected
        }
        _ => DisconnectReason::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reason_codes_map_to_the_two_sides() {
        use DisconnectReason::*;
        let table: &[(u32, DisconnectReason)] = &[
            // The network is no longer available.
            (0x0002_800B, AccessPointWentAway),
            // The network is not visible any more.
            (0x0002_8002, AccessPointWentAway),
            // No access point visible: the AP's beacons stopped.
            (0x0003_8014, AccessPointWentAway),
            // Association lost, nothing to roam to.
            (0x0003_8008, AccessPointWentAway),
            // A security failure while roaming names neither side.
            (0x0003_8009, Unknown),
            // The user or Windows cancelled the connection.
            (0x0003_8001, ThisPcDisconnected),
            // The driver disconnected: Windows also logs this for AP-side
            // drops, so it names neither side (ruling, see disconnect_reason).
            (0x0003_800B, Unknown),
            // The driver failed an operation.
            (0x0003_800C, ThisPcDisconnected),
            // Windows disconnected: the profile changed or was deleted.
            (0x0002_800C, ThisPcDisconnected),
            // Auto-connect is off: not evidence of who ended the link (ruling).
            (0x0002_8001, Unknown),
            // No reason, the generic unknown code, and anything else.
            (0, Unknown),
            (0x0001_0001, Unknown),
            (0x0003_8002, Unknown),
            (0x0004_8000, Unknown),
            (u32::MAX, Unknown),
        ];
        for (code, expected) in table {
            assert_eq!(disconnect_reason(*code), *expected, "code {code:#x}");
        }
    }

    #[test]
    fn link_events_serialize_tagged_and_snake_case() {
        let event = LinkEvent::WifiDisconnected {
            at: 5000,
            reason: DisconnectReason::AccessPointWentAway,
            raw_reason: Some(0x0002_800B),
        };
        let json = serde_json::to_value(&event).unwrap();
        assert_eq!(
            json,
            serde_json::json!({"type": "wifi_disconnected", "at": 5000,
                "reason": "access_point_went_away", "raw_reason": 0x0002_800B})
        );
        assert_eq!(serde_json::from_value::<LinkEvent>(json).unwrap(), event);
        assert_eq!(
            serde_json::to_value(LinkEvent::InterfaceUp { at: 1 }).unwrap(),
            serde_json::json!({"type": "interface_up", "at": 1})
        );
    }
}
