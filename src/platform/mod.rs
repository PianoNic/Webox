//! OS integration: config dir / arguments / links (`system`), tray + taskbar (`tray`), toast windows (`notify`),
//! the embedded sign-in webview (`webview`), the browser's native messaging host (`nmhost`) and the Linux pieces (`linux`).
pub mod system;
pub mod tray;
pub mod notify; // toast windows + tray
pub mod webview;
pub mod nmhost;
pub mod updater; // app updates from the GitHub releases
pub mod hidden; // test runs nobody sees (--screenshot, WEBOX_TEST_HIDDEN=1)
pub mod memprobe; // heap accounting for memory work (feature profile-mem)
pub mod telemetry; // crash and error reports to GlitchTip (Sentry protocol), off without a DSN
#[cfg(target_os = "linux")]
pub mod linux; // tray (SNI), notifications, launcher badge, X11 helpers
#[cfg(target_os = "macos")]
pub mod macos; // open / reveal, Notification Center, the settings folder
