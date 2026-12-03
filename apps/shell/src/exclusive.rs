//! Exclusive zones, as Hyprland gives layer surfaces: four invisible windows
//! per monitor registered as AppBars, one on each edge, as deep as the bar
//! (left) or the frame (top, right, bottom). Explorer then shrinks the work
//! area itself, so maximized windows, desktop icons and Windows' own panels
//! stay inside the frame. Explorer drops the reservation by itself when the
//! windows go away, including when the shell crashes.

use std::sync::atomic::{AtomicU32, Ordering};

use norbanner_shell::{
    appbar::{AppBar, Edge},
    workarea::Reserve,
};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
        Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONULL, MONITORINFO, MonitorFromRect},
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassW, WNDCLASSW,
            WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
        },
    },
    core::w,
};

use crate::events::{self, Event};

const CLASS: windows::core::PCWSTR = w!("NorbannerShellEdge");
/// The message Explorer sends AppBars (position changes, full screen).
pub const WM_APPBAR: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 30;

static REGISTERED: AtomicU32 = AtomicU32::new(0);

unsafe extern "system" fn edge_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_APPBAR {
        events::push(Event::Service(WM_APPBAR));
        return LRESULT(0);
    }
    // SAFETY: Default handling for everything else.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn register_class() {
    if REGISTERED.swap(1, Ordering::Relaxed) == 1 {
        return;
    }
    // SAFETY: Registers a class with a static name and procedure.
    unsafe {
        if let Ok(instance) = GetModuleHandleW(None) {
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(edge_proc),
                hInstance: instance.into(),
                lpszClassName: CLASS,
                ..Default::default()
            });
        }
    }
}

struct Bar {
    edge: Edge,
    hwnd: HWND,
    appbar: Option<AppBar>,
}

impl Drop for Bar {
    fn drop(&mut self) {
        // Unregister before the window goes.
        self.appbar = None;
        // SAFETY: Destroys our own hidden window.
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

/// One monitor's four edge reservations.
#[derive(Default)]
pub struct Exclusive {
    bars: Vec<Bar>,
    current: Option<(RECT, Reserve)>,
}

impl Exclusive {
    /// Reserves `reserve` (physical pixels) on the edges of `monitor`, or
    /// releases everything with `None`. `force` registers the edges with
    /// Explorer again and re-asserts an unchanged reservation (after
    /// Explorer restarted, moved bars around or dropped them).
    pub fn set(&mut self, monitor: RECT, reserve: Option<Reserve>, force: bool) {
        let Some(reserve) = reserve else {
            self.bars.clear();
            self.current = None;
            return;
        };
        if !force && self.current == Some((monitor, reserve)) {
            return;
        }
        if self.bars.is_empty() {
            register_class();
            for edge in [Edge::Left, Edge::Top, Edge::Right, Edge::Bottom] {
                // SAFETY: A hidden, never-shown popup owned by this thread.
                let hwnd = unsafe {
                    CreateWindowExW(
                        WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                        CLASS,
                        w!("Norbanner edge"),
                        WS_POPUP,
                        0,
                        0,
                        0,
                        0,
                        None,
                        None,
                        GetModuleHandleW(None).ok().map(Into::into),
                        None,
                    )
                };
                let Ok(hwnd) = hwnd else { continue };
                let appbar = AppBar::register(hwnd, WM_APPBAR);
                self.bars.push(Bar { edge, hwnd, appbar });
            }
        }
        for bar in &mut self.bars {
            let depth = match bar.edge {
                Edge::Left => reserve.left,
                Edge::Top => reserve.top,
                Edge::Right => reserve.right,
                Edge::Bottom => reserve.bottom,
            };
            if force {
                // Explorer may have forgotten the AppBar altogether (it
                // restarted, or reset its list): asking for a position
                // again is then ignored, so it is registered anew.
                bar.appbar = None;
                bar.appbar = AppBar::register(bar.hwnd, WM_APPBAR);
            }
            if let Some(appbar) = &mut bar.appbar {
                appbar.reserve(bar.edge, monitor, depth.max(1));
            }
        }
        self.current = Some((monitor, reserve));
    }

    /// Whether Windows still keeps the reservation: the monitor's work area
    /// leaves at least the reserved strips free. Windows can drop it on its
    /// own (waking, a display or DPI change, another program resetting the
    /// work area), and then desktop icons and maximized windows go under
    /// the bar.
    pub fn holds(&self) -> bool {
        let Some((monitor, reserve)) = self.current else {
            return true;
        };
        // SAFETY: Read-only queries.
        let work = unsafe {
            let handle = MonitorFromRect(&raw const monitor, MONITOR_DEFAULTTONULL);
            if handle.is_invalid() {
                return true;
            }
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if !GetMonitorInfoW(handle, &raw mut info).as_bool() || info.rcMonitor != monitor {
                return true;
            }
            info.rcWork
        };
        holds(monitor, reserve, work)
    }
}

/// Whether `work` leaves `reserve` free along the edges of `monitor`.
fn holds(monitor: RECT, reserve: Reserve, work: RECT) -> bool {
    work.left >= monitor.left + reserve.left
        && work.top >= monitor.top + reserve.top
        && work.right <= monitor.right - reserve.right
        && work.bottom <= monitor.bottom - reserve.bottom
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reset_work_area_no_longer_holds_the_bar() {
        let monitor = RECT {
            left: 0,
            top: 0,
            right: 1366,
            bottom: 768,
        };
        let reserve = Reserve {
            left: 66,
            top: 11,
            right: 11,
            bottom: 11,
        };
        let kept = RECT {
            left: 66,
            top: 11,
            right: 1355,
            bottom: 757,
        };
        assert!(holds(monitor, reserve, kept));
        // Windows' own taskbar strip on top of it is fine.
        assert!(holds(
            monitor,
            reserve,
            RECT {
                bottom: 709,
                ..kept
            }
        ));
        // The whole screen again: icons and windows go under the bar.
        assert!(!holds(monitor, reserve, monitor));
        assert!(!holds(monitor, reserve, RECT { left: 11, ..kept }));
    }
}
