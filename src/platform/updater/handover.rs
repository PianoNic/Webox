//! The hand-over from the program that installed an update to the one it starts. The old program starts the new one with
//! `--updated --wait-pid <its pid> [--window x,y,w,h,max,tray]` and exits at once (`std::process::exit`, never to the tray).
//! The new one waits for that pid to be gone before it creates a window, a tray icon or the single-instance mutex (main.rs),
//! kills it after `WAIT_MAX` only when it really is the old Webox (same program file, or its `.old` copy), and then opens one
//! window where the old one was (`--window`, Windows). A start by an older Webox passes only `--updated`: then the old
//! program is found through its tray window (tray/imp.rs `running_pid`).
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// The old program's process id (decimal).
pub const WAIT_PID_FLAG: &str = "--wait-pid";
/// The old main window: `x,y,w,h,max,tray` (physical pixels of its normal rectangle, 0/1 flags).
pub const WINDOW_FLAG: &str = "--window";
/// How long the new program waits for the old one before it ends it.
pub const WAIT_MAX: Duration = Duration::from_secs(15);
/// Test hook (`WEBOX_TEST_RESTART=<seconds>`): fakes a finished install after that many seconds, so the real restart runs
/// (updater::test_ready). Never passed on to the started program.
pub const TEST_RESTART_ENV: &str = "WEBOX_TEST_RESTART";

/// Where and how the old main window was.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WinState { pub x: i32, pub y: i32, pub w: i32, pub h: i32, pub max: bool, pub tray: bool }

impl WinState {
    pub fn to_arg(&self) -> String { format!("{},{},{},{},{},{}", self.x, self.y, self.w, self.h, self.max as u8, self.tray as u8) }
    pub fn parse(s: &str) -> Option<WinState> {
        let v: Vec<&str> = s.split(',').map(str::trim).collect();
        let [x, y, w, h, max, tray] = v[..] else { return None };
        let flag = |f: &str| match f { "0" => Some(false), "1" => Some(true), _ => None };
        let st = WinState { x: x.parse().ok()?, y: y.parse().ok()?, w: w.parse().ok()?, h: h.parse().ok()?, max: flag(max)?, tray: flag(tray)? };
        // A window smaller than this or absurdly large is a broken argument: the default size is better.
        (st.w >= 100 && st.h >= 100 && st.w <= 100_000 && st.h <= 100_000).then_some(st)
    }
}

/// What the command line says about an update hand-over.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Handover { pub updated: bool, pub wait_pid: Option<u32>, pub window: Option<WinState> }

/// Reads the hand-over flags from the arguments (without the program name).
pub fn parse(args: &[String]) -> Handover {
    let mut h = Handover::default();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            super::UPDATED_FLAG => h.updated = true,
            WAIT_PID_FLAG => { i += 1; h.wait_pid = args.get(i).and_then(|p| p.parse().ok()).filter(|p| *p != 0); }
            WINDOW_FLAG => { i += 1; h.window = args.get(i).and_then(|w| WinState::parse(w)); }
            _ => {}
        }
        i += 1;
    }
    h
}

/// This run's hand-over (from `std::env::args`).
pub fn current() -> &'static Handover {
    static H: std::sync::OnceLock<Handover> = std::sync::OnceLock::new();
    H.get_or_init(|| parse(&std::env::args().skip(1).collect::<Vec<_>>()))
}

/// The old window's place, once (the first frame that has the window handle applies it).
#[cfg_attr(not(windows), allow(dead_code))] // placed on Windows only
pub fn take_window() -> Option<WinState> {
    static TAKEN: AtomicBool = AtomicBool::new(false);
    if TAKEN.swap(true, Ordering::Relaxed) { return None; }
    current().window
}

/// The command line of the started program: the hand-over flags, then the old arguments minus the earlier hand-over and
/// everything that belonged to the old start only (autostart's "minimized", the link it was opened with).
pub fn child_args(old: &[String], pid: u32, win: Option<WinState>) -> Vec<String> {
    let mut out = vec![super::UPDATED_FLAG.to_string(), WAIT_PID_FLAG.to_string(), pid.to_string()];
    if let Some(w) = win { out.push(WINDOW_FLAG.into()); out.push(w.to_arg()); }
    let mut i = 0;
    while i < old.len() {
        let a = old[i].as_str();
        let low = a.to_lowercase();
        if a == WAIT_PID_FLAG || a == WINDOW_FLAG || low == "/protocoluri" || low == "--protocol-uri" { i += 2; continue; }
        let once = a == super::UPDATED_FLAG || low == "/minimized" || low == "--minimized" || low.starts_with("/autostartedwithwindows")
            || low == "--autostarted" || low.starts_with("/protocoluri=") || a.contains("://");
        if !once { out.push(old[i].clone()); }
        i += 1;
    }
    out
}

/// True when `candidate` is the program file `exe` or the copy an update renamed it to (`webox.exe.old`, `Webox.app.old`).
/// Case-insensitive on Windows.
pub fn same_program(candidate: &Path, exe: &Path) -> bool {
    let norm = |p: &Path| -> Vec<String> {
        p.components().map(|c| {
            let s = c.as_os_str().to_string_lossy();
            let s = if cfg!(windows) { s.to_lowercase() } else { s.into_owned() };
            s.strip_suffix(".old").map(str::to_string).unwrap_or(s)
        }).collect()
    };
    let (a, b) = (norm(candidate), norm(exe));
    !a.is_empty() && a == b
}

/// How the wait for the old program ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Waited { Gone, Killed, StillRunning }

/// Waits up to `max` for `pid` to end. True when it is gone (or never was).
pub fn wait_gone(pid: u32, max: Duration) -> bool { sys::wait(pid, max) }

/// Waits for the old program `pid` (up to `max`); ends it when it is still there and runs `exe` (or its `.old` copy).
/// A pid that by now belongs to another program counts as gone.
pub fn await_old(pid: u32, exe: &Path, max: Duration) -> Waited {
    if pid == std::process::id() { return Waited::Gone; }
    // Unix reports the resolved path (macOS: /var/... is /private/var/...), so compare against the resolved program path.
    // Windows keeps the path as given (canonicalize would add a \\?\ prefix the process image name doesn't have).
    #[cfg(unix)]
    let resolved = exe.parent().and_then(|d| std::fs::canonicalize(d).ok()).zip(exe.file_name()).map(|(d, n)| d.join(n));
    #[cfg(unix)]
    let exe = resolved.as_deref().unwrap_or(exe);
    let ours = |pid| sys::image(pid).is_none_or(|p| same_program(&p, exe));
    if !ours(pid) || wait_gone(pid, max) { return Waited::Gone; }
    if !ours(pid) { return Waited::Gone; }
    crate::cloud::dbg_conn(&format!("update: the old program ({pid}) did not exit within {} s, ending it", max.as_secs()));
    if sys::kill(pid) && wait_gone(pid, Duration::from_secs(3)) { Waited::Killed } else { Waited::StillRunning }
}

/// main.rs, before any window: the old program of an update is gone. True when it still runs (it could not be ended).
pub fn settle() -> bool {
    let h = current();
    if !h.updated { return false; }
    let Ok(exe) = std::env::current_exe() else { return false };
    #[cfg(windows)]
    let pid = h.wait_pid.or_else(crate::platform::tray::running_pid); // started by an older Webox: its tray window names it
    #[cfg(not(windows))]
    let pid = h.wait_pid;
    let Some(pid) = pid else { return false };
    let t0 = Instant::now();
    let r = await_old(pid, &exe, WAIT_MAX);
    crate::cloud::dbg_conn(&format!("update: old program {pid}: {r:?} after {} ms", t0.elapsed().as_millis()));
    r == Waited::StillRunning
}

#[cfg(windows)]
mod sys {
    use std::path::PathBuf;
    use std::time::Duration;
    use windows::core::PWSTR;
    use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
    use windows::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, TerminateProcess, WaitForSingleObject,
        PROCESS_ACCESS_RIGHTS, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE};

    struct Proc(HANDLE);
    impl Drop for Proc { fn drop(&mut self) { unsafe { let _ = CloseHandle(self.0); } } }
    fn open(pid: u32, rights: PROCESS_ACCESS_RIGHTS) -> Option<Proc> { unsafe { OpenProcess(rights, false, pid) }.ok().map(Proc) }

    /// No such process (or no access to it, which a process of the same user never is): gone.
    pub fn wait(pid: u32, max: Duration) -> bool {
        let Some(p) = open(pid, PROCESS_SYNCHRONIZE) else { return true };
        unsafe { WaitForSingleObject(p.0, max.as_millis().min(u32::MAX as u128 - 1) as u32) == WAIT_OBJECT_0 }
    }
    pub fn image(pid: u32) -> Option<PathBuf> {
        let p = open(pid, PROCESS_QUERY_LIMITED_INFORMATION)?;
        let mut buf = vec![0u16; 32_768];
        let mut len = buf.len() as u32;
        unsafe { QueryFullProcessImageNameW(p.0, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len) }.ok()?;
        Some(PathBuf::from(String::from_utf16_lossy(&buf[..len as usize])))
    }
    pub fn kill(pid: u32) -> bool { open(pid, PROCESS_TERMINATE).is_some_and(|p| unsafe { TerminateProcess(p.0, 1) }.is_ok()) }
}

#[cfg(unix)]
mod sys {
    use std::path::PathBuf;
    use std::time::{Duration, Instant};
    mod c { extern "C" { pub fn kill(pid: i32, sig: i32) -> i32; } }
    const ESRCH: i32 = 3; // the same on Linux and macOS

    fn alive(pid: u32) -> bool {
        let Ok(p) = i32::try_from(pid) else { return false };
        if unsafe { c::kill(p, 0) } == 0 { return true; }
        std::io::Error::last_os_error().raw_os_error() != Some(ESRCH)
    }
    /// Not our child, so no waitpid: a short poll. A zombie (ended, not yet reaped by its parent) counts as alive on Linux
    /// only until /proc says so.
    pub fn wait(pid: u32, max: Duration) -> bool {
        let t0 = Instant::now();
        loop {
            if !alive(pid) || zombie(pid) { return true; }
            if t0.elapsed() >= max { return false; }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    #[cfg(target_os = "linux")]
    fn zombie(pid: u32) -> bool {
        std::fs::read_to_string(format!("/proc/{pid}/stat")).ok().and_then(|s| s.rsplit_once(')').map(|(_, r)| r.trim_start().starts_with('Z'))).unwrap_or(false)
    }
    #[cfg(not(target_os = "linux"))]
    fn zombie(_: u32) -> bool { false }
    #[cfg(target_os = "linux")]
    pub fn image(pid: u32) -> Option<PathBuf> {
        let p = std::fs::read_link(format!("/proc/{pid}/exe")).ok()?;
        let s = p.to_string_lossy();
        Some(s.strip_suffix(" (deleted)").map(PathBuf::from).unwrap_or(p))
    }
    #[cfg(target_os = "macos")]
    pub fn image(pid: u32) -> Option<PathBuf> {
        extern "C" { fn proc_pidpath(pid: i32, buf: *mut std::ffi::c_void, size: u32) -> i32; }
        let mut buf = vec![0u8; 4096];
        let n = unsafe { proc_pidpath(i32::try_from(pid).ok()?, buf.as_mut_ptr().cast(), buf.len() as u32) };
        (n > 0).then(|| PathBuf::from(String::from_utf8_lossy(&buf[..n as usize]).into_owned()))
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    pub fn image(_: u32) -> Option<PathBuf> { None }
    pub fn kill(pid: u32) -> bool { i32::try_from(pid).is_ok_and(|p| unsafe { c::kill(p, 9) } == 0) }
}

/// The program file of `pid`, when it can be read.
#[cfg(test)]
pub fn image(pid: u32) -> Option<std::path::PathBuf> { sys::image(pid) }
