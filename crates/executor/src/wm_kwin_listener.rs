//! Background D-Bus listener tracking KWin virtual desktop switches.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};

use zbus::blocking::{Connection, MessageIterator};
use zbus::message::{Body, Type as MessageType};
use zbus::names::{InterfaceName, MemberName};

use crate::wm_adapter::WM_CLI_TIMEOUT;

const MATCH_VDM_CHANGED: &str =
    "type='signal',interface='org.kde.KWin.VirtualDesktopManager',member='currentChanged'";
const MATCH_LEGACY_CHANGED: &str =
    "type='signal',interface='org.kde.KWin',member='currentDesktopChanged'";
const MATCH_RULES: [&str; 2] = [MATCH_VDM_CHANGED, MATCH_LEGACY_CHANGED];

// Best-effort tracking: recover from a poisoned mutex rather than cascading panics.
pub(super) fn lock_tracker(tracker: &Mutex<DesktopTracker>) -> MutexGuard<'_, DesktopTracker> {
    tracker.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Debug, Default)]
pub(super) struct DesktopTracker {
    current: Option<u32>,
    last: Option<u32>,
}

impl DesktopTracker {
    pub(super) fn last(&self) -> Option<u32> {
        self.last
    }

    pub(super) fn seed_current(&mut self, initial: u32) {
        if self.current.is_none() {
            self.current = Some(initial);
        }
    }

    pub(super) fn record_transition(&mut self, prev: u32, after: u32, listener_active: bool) {
        // Avoid overwriting a newer state already recorded by an active background listener.
        if prev != after
            && (!listener_active || self.current.is_none() || self.current == Some(prev))
        {
            self.last = Some(prev);
            self.current = Some(after);
        }
    }

    pub(super) fn record_change(&mut self, new_desktop: u32) {
        if let Some(prev) = self.current
            && prev != new_desktop
        {
            self.last = Some(prev);
        }
        self.current = Some(new_desktop);
    }
}

pub(super) struct DesktopListener {
    listener_conn: Option<Connection>,
    shutdown: Arc<AtomicBool>,
    alive: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl DesktopListener {
    pub(super) fn is_alive(&self) -> bool {
        self.alive.load(Ordering::Acquire)
    }

    pub(super) fn spawn(tracker: Arc<Mutex<DesktopTracker>>) -> Result<Self, String> {
        let builder = zbus::blocking::connection::Builder::session()
            .map_err(|err| format!("failed to init desktop listener builder: {err}"))?
            .method_timeout(WM_CLI_TIMEOUT);
        let conn = builder
            .build()
            .map_err(|err| format!("failed to connect desktop listener D-Bus: {err}"))?;

        if !register_match_rules(&conn) {
            close_listener_conn(conn);
            return Err("no KWin desktop match rules registered; skipping desktop listener".into());
        }

        // Subscribe before seeding currentDesktop so switches in the gap are not missed.
        let iter = MessageIterator::from(&conn);
        match query_current_desktop(&conn) {
            Ok(initial) => lock_tracker(&tracker).seed_current(initial),
            Err(err) => eprintln!("[executor] warning: {err}"),
        }

        let shutdown = Arc::new(AtomicBool::new(false));
        let thread_shutdown = Arc::clone(&shutdown);
        let alive = Arc::new(AtomicBool::new(true));
        let thread_alive = Arc::clone(&alive);
        let thread_conn = conn.clone();

        let handle = match thread::Builder::new()
            .name("pressflow-kwin-desktop-listener".into())
            .spawn(move || {
                run_listener_loop(iter, &thread_conn, &thread_shutdown, &tracker);
                thread_alive.store(false, Ordering::Release);
            }) {
            Ok(handle) => handle,
            Err(err) => {
                close_listener_conn(conn);
                return Err(format!("failed to spawn desktop listener thread: {err}"));
            }
        };

        Ok(Self {
            listener_conn: Some(conn),
            shutdown,
            alive,
            handle: Some(handle),
        })
    }
}

impl Drop for DesktopListener {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Release);
        if let Some(conn) = self.listener_conn.take() {
            close_listener_conn(conn);
        }
        if let Some(handle) = self.handle.take()
            && let Err(payload) = handle.join()
        {
            let reason = payload
                .downcast_ref::<&str>()
                .copied()
                .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
                .unwrap_or("unknown panic payload");
            eprintln!("[executor] warning: desktop listener thread panicked on shutdown: {reason}");
        }
    }
}

fn close_listener_conn(conn: Connection) {
    if let Err(err) = conn.close() {
        eprintln!("[executor] warning: failed to close desktop listener connection: {err}");
    }
}

fn register_match_rules(conn: &Connection) -> bool {
    let mut registered = false;
    for rule in MATCH_RULES {
        match conn.call_method(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus"),
            "AddMatch",
            &(rule,),
        ) {
            Ok(_) => registered = true,
            Err(err) => {
                eprintln!("[executor] warning: failed to register KWin match rule '{rule}': {err}");
            }
        }
    }
    registered
}

fn decode_desktop(body: &Body, context: &str) -> Result<u32, String> {
    let desktop: i32 = body
        .deserialize()
        .map_err(|err| format!("failed to decode {context}: {err}"))?;
    u32::try_from(desktop).map_err(|err| format!("invalid {context} value {desktop}: {err}"))
}

fn resolve_desktop_id(conn: &Connection, id: &str) -> Result<u32, String> {
    let reply = conn
        .call_method(
            Some("org.kde.KWin"),
            "/VirtualDesktopManager",
            Some("org.freedesktop.DBus.Properties"),
            "Get",
            &("org.kde.KWin.VirtualDesktopManager", "desktops"),
        )
        .map_err(|err| format!("failed to query KWin desktops property: {err}"))?;
    let body = reply.body();
    let desktops_value: zbus::zvariant::OwnedValue = body
        .deserialize()
        .map_err(|err| format!("failed to decode KWin desktops variant: {err}"))?;
    let desktops: Vec<(u32, String, String)> = desktops_value
        .try_into()
        .map_err(|err| format!("failed to decode KWin desktops list: {err}"))?;
    desktops
        .into_iter()
        .find_map(|(pos, desktop_id, _)| (desktop_id == id).then_some(pos + 1))
        .ok_or_else(|| format!("unknown KWin desktop id '{id}'"))
}

fn query_current_desktop(conn: &Connection) -> Result<u32, String> {
    let reply = conn
        .call_method(
            Some("org.kde.KWin"),
            "/KWin",
            Some("org.kde.KWin"),
            "currentDesktop",
            &(),
        )
        .map_err(|err| format!("failed to query KWin currentDesktop: {err}"))?;
    decode_desktop(&reply.body(), "KWin currentDesktop")
}

fn run_listener_loop(
    iter: MessageIterator,
    conn: &Connection,
    shutdown: &AtomicBool,
    tracker: &Mutex<DesktopTracker>,
) {
    for msg in iter {
        if shutdown.load(Ordering::Acquire) {
            break;
        }
        let msg = match msg {
            Ok(msg) => msg,
            Err(err) => {
                if !shutdown.load(Ordering::Acquire) {
                    eprintln!("[executor] warning: desktop listener D-Bus error: {err}");
                }
                // D-Bus disconnected or connection closed; exit cleanly without spin-looping.
                break;
            }
        };
        if msg.message_type() != MessageType::Signal {
            continue;
        }
        let header = msg.header();
        let iface = header.interface().map(InterfaceName::as_str);
        let member = header.member().map(MemberName::as_str);

        let result = match (iface, member) {
            (Some("org.kde.KWin.VirtualDesktopManager"), Some("currentChanged")) => {
                // Resolve the signal's desktop ID to preserve intermediate switches before locking.
                let desktop_id: Result<String, _> = msg.body().deserialize();
                Some(match desktop_id {
                    Ok(id) => {
                        resolve_desktop_id(conn, &id).or_else(|_| query_current_desktop(conn))
                    }
                    Err(_) => query_current_desktop(conn),
                })
            }
            (Some("org.kde.KWin"), Some("currentDesktopChanged")) => {
                Some(decode_desktop(&msg.body(), "currentDesktopChanged"))
            }
            _ => None,
        };

        match result {
            Some(Ok(desktop)) => lock_tracker(tracker).record_change(desktop),
            Some(Err(err)) if !shutdown.load(Ordering::Acquire) => {
                eprintln!("[executor] warning: {err}");
            }
            Some(Err(_)) | None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracker_records_changes_and_ignores_duplicates() {
        let mut tracker = DesktopTracker::default();
        tracker.record_change(2);
        assert_eq!(tracker.current, Some(2));
        assert_eq!(tracker.last, None);

        tracker.record_change(4);
        assert_eq!(tracker.current, Some(4));
        assert_eq!(tracker.last, Some(2));

        tracker.record_change(4);
        assert_eq!(tracker.current, Some(4));
        assert_eq!(tracker.last, Some(2));
    }

    #[test]
    fn tracker_accepts_adapter_transition_without_live_listener() {
        let mut tracker = DesktopTracker::default();
        tracker.record_transition(1, 2, false);
        assert_eq!(tracker.current, Some(2));
        assert_eq!(tracker.last, Some(1));

        // User manually switched to 3 without a live listener; adapter observes 3 -> 4.
        tracker.record_transition(3, 4, false);
        assert_eq!(tracker.current, Some(4));
        assert_eq!(tracker.last, Some(3));
    }

    #[test]
    fn tracker_ignores_stale_adapter_transition_with_live_listener() {
        let mut tracker = DesktopTracker::default();
        tracker.record_change(3);
        tracker.record_transition(1, 2, true);
        assert_eq!(tracker.current, Some(3));
        assert_eq!(tracker.last, None);
    }
}
