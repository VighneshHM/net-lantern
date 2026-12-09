//! Link events from Windows: WLAN notifications for Wi-Fi connects,
//! disconnects and roams, and IP Helper change notifications for interfaces
//! going up or down and addresses changing. Registered lazily on the first
//! subscriber, unregistered on drop. No admin rights needed.

use std::collections::HashMap;
use std::ffi::c_void;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tokio::sync::broadcast;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::NetworkManagement::IpHelper::{
    CancelMibChangeNotify2, GetIpInterfaceEntry, MibAddInstance, MibDeleteInstance,
    MibInitialNotification, NotifyIpInterfaceChange, NotifyUnicastIpAddressChange,
    MIB_IPINTERFACE_ROW, MIB_NOTIFICATION_TYPE, MIB_UNICASTIPADDRESS_ROW,
};
use windows::Win32::NetworkManagement::Ndis::NET_LUID_LH;
use windows::Win32::NetworkManagement::WiFi::{
    dot11_radio_state_off, wlan_notification_acm_connection_complete,
    wlan_notification_acm_disconnected, wlan_notification_acm_interface_removal,
    wlan_notification_msm_associated, wlan_notification_msm_connected,
    wlan_notification_msm_radio_state_change, wlan_notification_msm_roaming_end, WlanCloseHandle,
    WlanOpenHandle, WlanRegisterNotification, L2_NOTIFICATION_DATA,
    WLAN_CONNECTION_NOTIFICATION_DATA, WLAN_MSM_NOTIFICATION_DATA, WLAN_NOTIFICATION_SOURCE_ACM,
    WLAN_NOTIFICATION_SOURCE_MSM, WLAN_PHY_RADIO_STATE,
};
use windows::Win32::Networking::WinSock::AF_INET;

use crate::{disconnect_reason, DisconnectReason, LinkEvent, MacAddr};

/// How many events a slow subscriber may fall behind by.
const CAPACITY: usize = 64;

/// The WLAN API client version for Windows Vista and later.
const CLIENT_VERSION: u32 = 2;

/// How long after the radio goes off or the adapter is removed a disconnect
/// with no clear reason is still put down to this PC.
const PC_SIDE_WINDOW: Duration = Duration::from_secs(10);

/// `IF_TYPE_SOFTWARE_LOOPBACK`: loopback changes are not link changes.
const IF_TYPE_LOOPBACK: u64 = 24;

/// The Windows link-event stream. The OS registrations start on the first
/// [`LinkEventSource::subscribe`] and end when this is dropped.
pub struct LinkEventSource {
    tx: broadcast::Sender<LinkEvent>,
    watch: OnceLock<Watch>,
}

impl Default for LinkEventSource {
    fn default() -> Self {
        LinkEventSource {
            tx: broadcast::channel(CAPACITY).0,
            watch: OnceLock::new(),
        }
    }
}

impl LinkEventSource {
    /// A new receiver; the first call registers with Windows.
    pub fn subscribe(&self) -> broadcast::Receiver<LinkEvent> {
        let rx = self.tx.subscribe();
        self.watch.get_or_init(|| Watch::start(self.tx.clone()));
        rx
    }
}

/// State the callbacks share. Callbacks run on Windows thread-pool threads.
struct Shared {
    tx: broadcast::Sender<LinkEvent>,
    /// The BSSID from the latest MSM associate/connect, for the next
    /// `WifiConnected`.
    assoc_bssid: Mutex<Option<String>>,
    /// The BSSID last reported in the stream, the `from` of the next roam.
    known_bssid: Mutex<Option<String>>,
    /// When the radio last went off or the adapter was removed (Unix ms, 0 = never).
    pc_side_at: AtomicI64,
    /// Last seen `Connected` per interface LUID.
    connected: Mutex<HashMap<u64, bool>>,
    /// A callback failure is logged only once.
    logged: AtomicBool,
}

impl Shared {
    fn send(&self, event: LinkEvent) {
        // No receivers is fine: nobody is listening right now.
        let _ = self.tx.send(event);
    }

    fn fail_once(&self, what: &str) {
        if !self.logged.swap(true, Ordering::Relaxed) {
            tracing::warn!("link event callback failed: {what}");
        }
    }
}

/// The live registrations. Dropping it unregisters everything before the
/// shared state is freed.
struct Watch {
    shared: *const Shared,
    wlan: Option<HANDLE>,
    interfaces: Option<HANDLE>,
    addresses: Option<HANDLE>,
}

// SAFETY: the handles are plain OS handles usable from any thread, and
// `shared` points to a `Shared` (which is `Sync`) owned by this `Watch`.
unsafe impl Send for Watch {}
// SAFETY: as above; `Watch` has no `&self` methods that touch the handles.
unsafe impl Sync for Watch {}

impl Watch {
    /// Register every source it can; a source that fails is logged and skipped.
    fn start(tx: broadcast::Sender<LinkEvent>) -> Watch {
        let shared = Box::into_raw(Box::new(Shared {
            tx,
            assoc_bssid: Mutex::new(None),
            known_bssid: Mutex::new(None),
            pc_side_at: AtomicI64::new(0),
            connected: Mutex::new(HashMap::new()),
            logged: AtomicBool::new(false),
        }));
        let ctx = shared as *const c_void;
        Watch {
            shared,
            wlan: register_wlan(ctx),
            interfaces: register_interfaces(ctx),
            addresses: register_addresses(ctx),
        }
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        // SAFETY: each handle came from a successful registration and is
        // released exactly once. WlanCloseHandle and CancelMibChangeNotify2
        // both wait for running callbacks, so none touch `shared` afterwards.
        unsafe {
            if let Some(h) = self.wlan.take() {
                WlanCloseHandle(h, None);
            }
            for h in [self.interfaces.take(), self.addresses.take()]
                .into_iter()
                .flatten()
            {
                let _ = CancelMibChangeNotify2(h);
            }
            drop(Box::from_raw(self.shared as *mut Shared));
        }
    }
}

fn register_wlan(ctx: *const c_void) -> Option<HANDLE> {
    let mut negotiated = 0u32;
    let mut handle = HANDLE::default();
    // SAFETY: both out-pointers are valid locals.
    let rc = unsafe { WlanOpenHandle(CLIENT_VERSION, None, &mut negotiated, &mut handle) };
    if rc != 0 {
        tracing::info!(code = rc, "no WLAN link events (WlanOpenHandle failed)");
        return None;
    }
    // SAFETY: the handle is open; `ctx` outlives the registration because
    // `Watch::drop` closes the handle before freeing it.
    let rc = unsafe {
        WlanRegisterNotification(
            handle,
            WLAN_NOTIFICATION_SOURCE_ACM | WLAN_NOTIFICATION_SOURCE_MSM,
            true,
            Some(on_wlan),
            Some(ctx),
            None,
            None,
        )
    };
    if rc != 0 {
        tracing::info!(
            code = rc,
            "no WLAN link events (WlanRegisterNotification failed)"
        );
        // SAFETY: the handle is open and closed exactly once, here.
        unsafe { WlanCloseHandle(handle, None) };
        return None;
    }
    Some(handle)
}

fn register_interfaces(ctx: *const c_void) -> Option<HANDLE> {
    let mut handle = HANDLE::default();
    // SAFETY: `handle` is a valid out-pointer; `ctx` outlives the registration
    // because `Watch::drop` cancels it first.
    let rc = unsafe {
        NotifyIpInterfaceChange(AF_INET, Some(on_interface), Some(ctx), false, &mut handle)
    };
    if rc.is_err() {
        tracing::info!(code = rc.0, "no interface link events");
        return None;
    }
    Some(handle)
}

fn register_addresses(ctx: *const c_void) -> Option<HANDLE> {
    let mut handle = HANDLE::default();
    // SAFETY: as in `register_interfaces`.
    let rc = unsafe {
        NotifyUnicastIpAddressChange(AF_INET, Some(on_address), Some(ctx), false, &mut handle)
    };
    if rc.is_err() {
        tracing::info!(code = rc.0, "no address link events");
        return None;
    }
    Some(handle)
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

/// Run a callback body against the shared state; a panic is caught (it must
/// never unwind into Windows) and logged once.
///
/// # Safety
/// `ctx` must be the `Shared` pointer a live `Watch` registered.
unsafe fn guarded(ctx: *const c_void, what: &str, body: impl FnOnce(&Shared)) {
    if ctx.is_null() {
        return;
    }
    // SAFETY: per the contract, `ctx` points to a `Shared` that outlives the
    // registration.
    let shared = unsafe { &*(ctx as *const Shared) };
    if catch_unwind(AssertUnwindSafe(|| body(shared))).is_err() {
        shared.fail_once(what);
    }
}

/// Copy a notification payload out as `T` when it is big enough.
///
/// # Safety
/// `data` must be a live `L2_NOTIFICATION_DATA` whose `pData` holds
/// `dwDataSize` bytes.
unsafe fn payload<T: Copy>(data: &L2_NOTIFICATION_DATA) -> Option<T> {
    if data.pData.is_null() || (data.dwDataSize as usize) < std::mem::size_of::<T>() {
        return None;
    }
    // SAFETY: the buffer holds at least `size_of::<T>()` bytes; no alignment assumed.
    Some(unsafe { data.pData.cast::<T>().read_unaligned() })
}

unsafe extern "system" fn on_wlan(data: *mut L2_NOTIFICATION_DATA, ctx: *mut c_void) {
    if data.is_null() {
        return;
    }
    // SAFETY: Windows passes the context registered by `register_wlan`, and a
    // notification that stays valid for the duration of the callback.
    unsafe {
        guarded(ctx, "WLAN notification", |shared| {
            handle_wlan(shared, &*data)
        })
    };
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn handle_wlan(shared: &Shared, data: &L2_NOTIFICATION_DATA) {
    let code = data.NotificationCode as i32;
    if data.NotificationSource == WLAN_NOTIFICATION_SOURCE_ACM {
        if code == wlan_notification_acm_disconnected.0 {
            // SAFETY: an ACM disconnected notification carries this struct.
            let conn = unsafe { payload::<WLAN_CONNECTION_NOTIFICATION_DATA>(data) };
            let raw_reason = conn.map(|c| c.wlanReasonCode);
            let mut reason = raw_reason.map_or(DisconnectReason::Unknown, disconnect_reason);
            let now = now_ms();
            let pc_side_at = shared.pc_side_at.swap(0, Ordering::Relaxed);
            if reason == DisconnectReason::Unknown
                && pc_side_at > 0
                && now - pc_side_at <= PC_SIDE_WINDOW.as_millis() as i64
            {
                reason = DisconnectReason::ThisPcDisconnected;
            }
            *lock(&shared.known_bssid) = None;
            shared.send(LinkEvent::WifiDisconnected {
                at: now,
                reason,
                raw_reason,
            });
        } else if code == wlan_notification_acm_connection_complete.0 {
            // SAFETY: a connection-complete notification carries this struct.
            let conn = unsafe { payload::<WLAN_CONNECTION_NOTIFICATION_DATA>(data) };
            // It also fires for failed attempts; only a success is a connect.
            if conn.is_some_and(|c| c.wlanReasonCode != 0) {
                return;
            }
            let bssid = lock(&shared.assoc_bssid).clone();
            *lock(&shared.known_bssid) = bssid.clone();
            shared.send(LinkEvent::WifiConnected {
                at: now_ms(),
                bssid,
            });
        } else if code == wlan_notification_acm_interface_removal.0 {
            shared.pc_side_at.store(now_ms(), Ordering::Relaxed);
        }
    } else if data.NotificationSource == WLAN_NOTIFICATION_SOURCE_MSM {
        if code == wlan_notification_msm_associated.0 || code == wlan_notification_msm_connected.0 {
            // SAFETY: MSM association notifications carry this struct.
            if let Some(msm) = unsafe { payload::<WLAN_MSM_NOTIFICATION_DATA>(data) } {
                *lock(&shared.assoc_bssid) = Some(MacAddr(msm.dot11MacAddr).to_string());
            }
        } else if code == wlan_notification_msm_roaming_end.0 {
            // SAFETY: a roaming-end notification carries this struct.
            let Some(msm) = (unsafe { payload::<WLAN_MSM_NOTIFICATION_DATA>(data) }) else {
                return;
            };
            if msm.wlanReasonCode != 0 {
                return;
            }
            let to = Some(MacAddr(msm.dot11MacAddr).to_string());
            *lock(&shared.assoc_bssid) = to.clone();
            let from = std::mem::replace(&mut *lock(&shared.known_bssid), to.clone());
            if from != to {
                shared.send(LinkEvent::WifiRoamed {
                    at: now_ms(),
                    from,
                    to,
                });
            }
        } else if code == wlan_notification_msm_radio_state_change.0 {
            // SAFETY: a radio-state notification carries this struct.
            if let Some(radio) = unsafe { payload::<WLAN_PHY_RADIO_STATE>(data) } {
                if radio.dot11SoftwareRadioState == dot11_radio_state_off
                    || radio.dot11HardwareRadioState == dot11_radio_state_off
                {
                    shared.pc_side_at.store(now_ms(), Ordering::Relaxed);
                }
            }
        }
    }
}

fn is_loopback(luid: &NET_LUID_LH) -> bool {
    // SAFETY: every bit pattern of the union is a valid u64.
    let value = unsafe { luid.Value };
    (value >> 48) & 0xFFFF == IF_TYPE_LOOPBACK
}

unsafe extern "system" fn on_interface(
    ctx: *const c_void,
    row: *const MIB_IPINTERFACE_ROW,
    kind: MIB_NOTIFICATION_TYPE,
) {
    if row.is_null() || kind == MibInitialNotification {
        return;
    }
    // SAFETY: the context is the one `register_interfaces` passed, and `row`
    // is valid for the duration of the callback.
    unsafe {
        guarded(ctx, "interface notification", |shared| {
            let row = &*row;
            if is_loopback(&row.InterfaceLuid) {
                return;
            }
            // The notification row carries only the family, LUID and index;
            // its other fields (`Connected` included) are not filled in, so
            // the current state is read back with GetIpInterfaceEntry.
            let now_up = if kind == MibDeleteInstance {
                false
            } else {
                match interface_connected(row) {
                    Some(up) => up,
                    // Gone already, or unreadable: nothing reliable to report.
                    None => return,
                }
            };
            let key = row.InterfaceLuid.Value;
            let before = lock(&shared.connected).insert(key, now_up);
            if let Some(event) = interface_change(kind, before, now_up, now_ms()) {
                shared.send(event);
            }
        })
    };
}

/// Whether the interface named by a notification row is connected now, read
/// with `GetIpInterfaceEntry`; `None` when the lookup fails.
fn interface_connected(notified: &MIB_IPINTERFACE_ROW) -> Option<bool> {
    let mut entry = MIB_IPINTERFACE_ROW {
        Family: notified.Family,
        InterfaceLuid: notified.InterfaceLuid,
        InterfaceIndex: notified.InterfaceIndex,
        ..Default::default()
    };
    // SAFETY: `entry` is a valid, initialised row naming the interface by
    // family, LUID and index, as GetIpInterfaceEntry requires.
    let rc = unsafe { GetIpInterfaceEntry(&mut entry) };
    if rc.is_err() {
        return None;
    }
    Some(entry.Connected)
}

/// The event for one interface notification, given the interface's last known
/// state (`None` when never seen). A parameter change on an interface never
/// seen before is only recorded: there is nothing to compare it with.
fn interface_change(
    kind: MIB_NOTIFICATION_TYPE,
    before: Option<bool>,
    now_up: bool,
    at: i64,
) -> Option<LinkEvent> {
    let changed = match before {
        Some(was) => was != now_up,
        None => kind == MibAddInstance || kind == MibDeleteInstance,
    };
    if !changed {
        return None;
    }
    Some(if now_up {
        LinkEvent::InterfaceUp { at }
    } else {
        LinkEvent::InterfaceDown { at }
    })
}

unsafe extern "system" fn on_address(
    ctx: *const c_void,
    row: *const MIB_UNICASTIPADDRESS_ROW,
    kind: MIB_NOTIFICATION_TYPE,
) {
    if kind == MibInitialNotification {
        return;
    }
    // SAFETY: the context is the one `register_addresses` passed, and `row`
    // (when not null) is valid for the duration of the callback.
    unsafe {
        guarded(ctx, "address notification", |shared| {
            if !row.is_null() && is_loopback(&(*row).InterfaceLuid) {
                return;
            }
            shared.send(LinkEvent::AddressChanged { at: now_ms() });
        })
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::link::reason_code;
    use windows::Win32::NetworkManagement::IpHelper::MibParameterNotification;
    use windows::Win32::NetworkManagement::WiFi as wifi;

    #[test]
    fn reason_codes_match_the_windows_crate() {
        assert_eq!(
            reason_code::NETWORK_NOT_AVAILABLE,
            wifi::WLAN_REASON_CODE_NETWORK_NOT_AVAILABLE
        );
        assert_eq!(reason_code::NOT_VISIBLE, wifi::WLAN_REASON_CODE_NOT_VISIBLE);
        assert_eq!(
            reason_code::NO_VISIBLE_AP,
            wifi::WLAN_REASON_CODE_NO_VISIBLE_AP
        );
        assert_eq!(
            reason_code::ROAMING_FAILURE,
            wifi::WLAN_REASON_CODE_ROAMING_FAILURE
        );
        assert_eq!(
            reason_code::USER_CANCELLED,
            wifi::WLAN_REASON_CODE_USER_CANCELLED
        );
        assert_eq!(
            reason_code::DRIVER_OPERATION_FAILURE,
            wifi::WLAN_REASON_CODE_DRIVER_OPERATION_FAILURE
        );
        assert_eq!(
            reason_code::PROFILE_CHANGED_OR_DELETED,
            wifi::WLAN_REASON_CODE_PROFILE_CHANGED_OR_DELETED
        );
    }

    #[test]
    fn interface_changes_report_only_real_flips() {
        let up = Some(LinkEvent::InterfaceUp { at: 1 });
        let down = Some(LinkEvent::InterfaceDown { at: 1 });
        assert_eq!(interface_change(MibAddInstance, None, true, 1), up);
        assert_eq!(interface_change(MibDeleteInstance, None, false, 1), down);
        assert_eq!(
            interface_change(MibParameterNotification, Some(true), false, 1),
            down
        );
        assert_eq!(
            interface_change(MibParameterNotification, Some(false), true, 1),
            up
        );
        assert_eq!(
            interface_change(MibParameterNotification, Some(true), true, 1),
            None
        );
        assert_eq!(
            interface_change(MibParameterNotification, None, false, 1),
            None
        );
    }

    #[test]
    fn an_unknown_interface_reads_as_none() {
        let row = MIB_IPINTERFACE_ROW {
            Family: AF_INET,
            InterfaceIndex: u32::MAX,
            ..Default::default()
        };
        assert_eq!(interface_connected(&row), None);
    }

    /// Prints real link events for 30 s while the author toggles Wi-Fi.
    #[tokio::test]
    #[ignore = "watches this machine's real link for 30 s"]
    async fn real_events_print_for_30_s() {
        let source = LinkEventSource::default();
        let mut events = source.subscribe();
        let end = tokio::time::Instant::now() + Duration::from_secs(30);
        println!("watching link events for 30 s; toggle Wi-Fi now");
        while let Ok(event) = tokio::time::timeout_at(end, events.recv()).await {
            println!("{event:?}");
        }
    }
}
