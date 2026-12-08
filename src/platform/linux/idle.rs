//! The system-wide input idle time (ms) for the presence keepalive (cloud/keepalive.rs), so work in other apps keeps the
//! status Active, as `GetLastInputInfo` does on Windows. Asked of, in this order:
//! * GNOME (X11 and Wayland): `org.gnome.Mutter.IdleMonitor.GetIdletime` on `/org/gnome/Mutter/IdleMonitor/Core`.
//! * KDE and others: `org.freedesktop.ScreenSaver.GetSessionIdleTime` (`/ScreenSaver`, `/org/freedesktop/ScreenSaver`).
//! * Plain X11 (no Wayland session): the MIT-SCREEN-SAVER extension's `ms_since_user_input`. Under Wayland XWayland only
//!   sees input to X clients, so it is not asked there.
//!
//! The source that answered is kept; when none does, None (the keepalive falls back to the window's own input) and the
//! sources are tried again after `RETRY`.
use std::sync::Mutex;
use std::time::{Duration, Instant};

const RETRY: Duration = Duration::from_secs(300);
/// The longest wait for one D-Bus answer (the job loop waits on it).
const DBUS_WAIT_MS: u64 = 500;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Source { Mutter, ScreenSaver(&'static str), X11 }

#[derive(Default)]
struct State { found: Option<Source>, none_since: Option<Instant> }

static STATE: Mutex<State> = Mutex::new(State { found: None, none_since: None });

/// The sources to try, in order: the GNOME / freedesktop ones on the session bus, then X11 when not on Wayland.
fn sources(wayland: bool) -> Vec<Source> {
    let mut v = vec![Source::Mutter, Source::ScreenSaver("/ScreenSaver"), Source::ScreenSaver("/org/freedesktop/ScreenSaver")];
    if !wayland { v.push(Source::X11) }
    v
}

/// Milliseconds since the last keyboard / pointer input anywhere in the session, or None where no source answers.
pub(crate) fn idle_ms() -> Option<u64> {
    let mut st = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(s) = st.found {
        if let Some(ms) = ask(s) { return Some(ms) }
        st.found = None;
    }
    if st.none_since.is_some_and(|t| t.elapsed() < RETRY) { return None }
    let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some();
    for s in sources(wayland) {
        if let Some(ms) = ask(s) {
            crate::cloud::dbg_conn(&format!("presence keepalive: system idle time from {s:?}"));
            *st = State { found: Some(s), none_since: None };
            return Some(ms);
        }
    }
    if st.none_since.is_none() { crate::cloud::dbg_conn("presence keepalive: no system idle time source, the window's own input counts"); }
    st.none_since = Some(Instant::now());
    None
}

fn ask(s: Source) -> Option<u64> {
    match s {
        Source::Mutter => dbus(|c| async move {
            let r = c.call_method(Some("org.gnome.Mutter.IdleMonitor"), "/org/gnome/Mutter/IdleMonitor/Core",
                Some("org.gnome.Mutter.IdleMonitor"), "GetIdletime", &()).await.ok()?;
            r.body().deserialize::<u64>().ok()
        }),
        Source::ScreenSaver(path) => dbus(move |c| async move {
            let r = c.call_method(Some("org.freedesktop.ScreenSaver"), path, Some("org.freedesktop.ScreenSaver"), "GetSessionIdleTime", &())
                .await.ok()?;
            r.body().deserialize::<u32>().ok().map(u64::from)
        }),
        Source::X11 => x11_idle_ms(),
    }
}

fn dbus<F, Fut>(f: F) -> Option<u64>
where F: FnOnce(zbus::Connection) -> Fut + Send + 'static, Fut: std::future::Future<Output = Option<u64>> + Send + 'static {
    super::block(DBUS_WAIT_MS, async move { f(super::bus().await?).await }).flatten()
}

fn x11_idle_ms() -> Option<u64> {
    use x11rb::connection::Connection;
    use x11rb::protocol::screensaver::ConnectionExt;
    let (c, n) = x11rb::connect(None).ok()?;
    let root = c.setup().roots.get(n)?.root;
    let info = c.screensaver_query_info(root).ok()?.reply().ok()?;
    Some(u64::from(info.ms_since_user_input))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn x11_is_not_asked_under_wayland() {
        assert!(!sources(true).contains(&Source::X11));
        assert_eq!(sources(false).first(), Some(&Source::Mutter));
        assert_eq!(sources(false).last(), Some(&Source::X11));
    }
}
