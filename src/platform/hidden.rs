//! Test runs nobody sees: `--screenshot` runs always, `--sample` runs with `WEBOX_TEST_HIDDEN=1` (scripts/parity.ps1 and the other
//! test scripts set it). Such a run keeps every window it opens off every monitor, without a taskbar button, never active
//! or focused, and opens no tray icon, no taskbar flash or badge, and no sound device (`media::audio` pretends the speaker
//! and microphone opened; nothing is played or recorded).
//!
//! Windows: a thread-local CBT hook on the UI thread sees every top-level window winit creates (main window, call window,
//! calling dock, toasts, tray menu, pickers, overlays). It moves the window off the virtual screen before it exists,
//! subclasses it so that every later move or resize is placed there again (`WM_WINDOWPOSCHANGING`), gives it
//! WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE (no taskbar button, not in Alt+Tab, a click never activates it), and refuses every
//! activation (`HCBT_ACTIVATE`), so ViewportCommand::Focus / SetForegroundWindow do nothing. The windows stay "visible"
//! (shown, not minimized, not cloaked), so they paint every frame as before. A window's DPI is that of the monitor nearest to
//! it, so the spot is chosen beside the virtual screen where the nearest monitor is the primary one (where these windows
//! opened before), or one with the same DPI: the pictures keep their scale and size.
//!
//! Linux / macOS: only the device and tray parts apply (Linux CI renders under Xvfb, which nobody sees anyway).
use std::sync::atomic::{AtomicBool, Ordering};

static ON: AtomicBool = AtomicBool::new(false);

/// True in a hidden test run (see the module comment).
pub fn on() -> bool { ON.load(Ordering::Relaxed) }

/// `WEBOX_TEST_HIDDEN` set to anything but empty / "0".
pub fn env_set() -> bool { std::env::var("WEBOX_TEST_HIDDEN").is_ok_and(|v| !v.is_empty() && v != "0") }

/// Turns the hidden mode on for this process. Call on the UI thread before the first window is created.
pub fn enable() {
    ON.store(true, Ordering::Relaxed);
    #[cfg(windows)]
    win::install();
}

#[cfg(windows)]
mod win {
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MonitorFromRect, HMONITOR, MONITORINFO, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY};
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
    use windows::Win32::UI::WindowsAndMessaging::*;

    /// Space between the virtual screen and a hidden window, in pixels.
    const GAP: i32 = 400;
    /// The classes winit registers: its windows (winit's default `class_name`), and its message window, which winit shows
    /// as a 16 x 16 fully transparent popup at 0,0 (never seen, but it would count as a visible window on screen).
    const WINIT_CLASSES: [&str; 2] = ["Window Class", "Winit Thread Event Target"];

    pub(super) fn install() {
        unsafe {
            if let Err(e) = SetWindowsHookExW(WH_CBT, Some(cbt), None, GetCurrentThreadId()) { eprintln!("hidden test run: no CBT hook ({e})"); }
        }
    }

    unsafe extern "system" fn cbt(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        match code as u32 {
            HCBT_CREATEWND => {
                let h = HWND(wp.0 as *mut _);
                let cw = &mut *(lp.0 as *mut CBT_CREATEWNDW);
                let cs = &mut *cw.lpcs;
                if cs.style & WS_CHILD.0 as i32 == 0 && is_winit(h) {
                    // Born off-screen: the position winit asked for (or CW_USEDEFAULT) is never used.
                    let (w, hgt) = (if cs.cx == CW_USEDEFAULT { 0 } else { cs.cx }, if cs.cy == CW_USEDEFAULT { 0 } else { cs.cy });
                    let (x, y) = spot(w, hgt);
                    cs.x = x; cs.y = y;
                    let _ = SetWindowSubclass(h, Some(subclass), 0x5e1d, 0);
                }
            }
            HCBT_ACTIVATE => return LRESULT(1), // never active, never in the foreground
            _ => {}
        }
        CallNextHookEx(None, code, wp, lp)
    }

    unsafe fn is_winit(h: HWND) -> bool {
        let mut buf = [0u16; 64];
        let n = GetClassNameW(h, &mut buf);
        n > 0 && WINIT_CLASSES.contains(&String::from_utf16_lossy(&buf[..n as usize]).as_str())
    }

    const HIDE_EX: u32 = WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0;

    unsafe extern "system" fn subclass(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, _data: usize) -> LRESULT {
        match msg {
            WM_NCCREATE => {
                let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
                SetWindowLongPtrW(h, GWL_EXSTYLE, ((ex | HIDE_EX) & !WS_EX_APPWINDOW.0) as isize);
            }
            // winit rewrites the extended style (window level, decorations, taskbar): the hiding bits stay.
            WM_STYLECHANGING if wp.0 as i32 == GWL_EXSTYLE.0 => {
                let s = &mut *(lp.0 as *mut STYLESTRUCT);
                s.styleNew = (s.styleNew | HIDE_EX) & !WS_EX_APPWINDOW.0;
            }
            WM_WINDOWPOSCHANGING => {
                let p = &mut *(lp.0 as *mut WINDOWPOS);
                let (mut w, mut hgt) = (p.cx, p.cy);
                if p.flags.contains(SWP_NOSIZE) {
                    let mut r = RECT::default();
                    let _ = GetWindowRect(h, &mut r);
                    w = r.right - r.left; hgt = r.bottom - r.top;
                }
                let (x, y) = spot(w, hgt);
                p.x = x; p.y = y;
                p.flags = (p.flags & !SWP_NOMOVE) | SWP_NOACTIVATE;
            }
            WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
            _ => {}
        }
        DefSubclassProc(h, msg, wp, lp)
    }

    fn dpi(m: HMONITOR) -> u32 {
        let (mut x, mut y) = (0u32, 0u32);
        unsafe { let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y); }
        x
    }

    /// Top-left corner for a hidden window of `w` x `h` pixels: outside the virtual screen, on a side whose nearest monitor
    /// is the primary one, else one with the primary monitor's DPI, else above the screen.
    pub(super) fn spot(w: i32, h: i32) -> (i32, i32) {
        unsafe {
            let (vx, vy) = (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN));
            let (vr, vb) = (vx + GetSystemMetrics(SM_CXVIRTUALSCREEN), vy + GetSystemMetrics(SM_CYVIRTUALSCREEN));
            let primary = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
            let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
            let _ = GetMonitorInfoW(primary, &mut mi);
            let pm = mi.rcMonitor;
            let (w, h) = (w.max(1), h.max(1));
            // Beside the virtual screen, lined up with the primary monitor on the other axis.
            let cands = [(pm.left, vy - GAP - h), (vr + GAP, pm.top), (pm.left, vb + GAP), (vx - GAP - w, pm.top)];
            let near = |&(x, y): &(i32, i32)| MonitorFromRect(&RECT { left: x, top: y, right: x + w, bottom: y + h }, MONITOR_DEFAULTTONEAREST);
            let want = dpi(primary);
            cands.iter().find(|c| near(c) == primary).or_else(|| cands.iter().find(|c| dpi(near(c)) == want)).copied().unwrap_or(cands[0])
        }
    }
}
