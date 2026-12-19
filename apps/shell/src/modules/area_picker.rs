//! A fullscreen area picker overlay: drag a rectangle across one or more
//! monitors, then confirm to copy the selected pixels to the clipboard.
//!
//! The overlay is a single topmost layered window covering the entire virtual
//! screen. It captures all input while open: drag to select, move/resize the
//! selection, Enter to confirm, Escape or right-click to cancel.

use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
        Graphics::Gdi::{
            BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject,
            GetDeviceCaps, GetDpiForMonitor, GetSystemMetrics, HBITMAP, HDC, HMONITOR,
            MONITORINFO, MONITORINFOEXW, SelectObject, SRCCOPY,
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            HiDpi::MDT_EFFECTIVE_DPI,
            Input::KeyboardAndMouse::{VK_ESCAPE, VK_RETURN},
            WindowsAndMessaging::{
                GetCursorPos, GetForegroundWindow, GetMonitorInfoW, GetWindowLongPtrW,
                GetWindowRect, MonitorFromPoint, PostQuitMessage, RegisterClassW,
                SetCapture, SetForegroundWindow, SetLayeredWindowAttributes, SetWindowLongPtrW,
                ShowWindow, TrackMouseEvent, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP,
                WM_MOUSELEAVE, WM_MOUSEMOVE, WM_PAINT, WM_RBUTTONDOWN, WM_SETCURSOR,
                WM_SIZE, TME_LEAVE, TRACKMOUSEEVENT,
                COLORREF, CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW,
                DestroyWindow, IDC_ARROW, IDC_CROSS, IDC_SIZEALL, IDC_SIZEWE,
                IDC_SIZENS, LoadCursorW, SW_SHOWNOACTIVATE, SWP_NOACTIVATE,
                SWP_NOOWNERZORDER, SWP_SHOWWINDOW, SetWindowPos, SM_CXCURSOR, SM_CYCURSOR,
                SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
                WS_EX_LAYERED, WS_EX_TOPMOST, WS_EX_TOOLWINDOW, WS_POPUP, WNDCLASSW,
            },
        },
    },
    core::w,
};

use norbanner_core::geom::Rect;

/// How thick the selection border is, in overlay (virtual-screen) pixels.
const BORDER_WIDTH: f32 = 2.0;
/// How wide the resize handles are at each edge/corner.
const HANDLE_SIZE: f32 = 10.0;
/// Minimum selection size, in overlay pixels, before it is considered valid.
const MIN_SELECTION: f32 = 4.0;

/// An edge or corner the user can drag to resize the selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Handle {
    None,
    TopLeft,
    Top,
    TopRight,
    Right,
    BottomRight,
    Bottom,
    BottomLeft,
    Left,
}

/// Where in the selection the grab started, for moving vs resizing.
#[derive(Clone, Copy, Debug)]
enum Grab {
    /// Moving the whole selection; offset from the selection's top-left.
    Move(f32, f32),
    /// Resizing from a handle.
    Resize(Handle),
}

/// The picker's state across frames.
struct PickerState {
    /// The overlay window's handle.
    hwnd: HWND,
    /// The overlay window's DC, for painting.
    hdc: HDC,
    /// The virtual screen rectangle, in physical pixels (may have negative
    /// origin on multi-monitor setups).
    virtual_screen: RECT,
    /// The current selection, in virtual-screen pixels.
    selection: Rect,
    /// Where the drag started, in virtual-screen pixels.
    drag_start: Option<(f32, f32)>,
    /// What is being grabbed, and where the grab started.
    grab: Grab,
    /// The window in front before the overlay opened, to restore focus to.
    previous_front: HWND,
    /// Whether the picker is still running.
    running: bool,
    /// The selection's confirmation result, if any.
    confirmed: Option<Rect>,
}

impl PickerState {
    /// Creates the fullscreen overlay window across all monitors.
    fn new() -> Result<Self, windows::core::Error> {
        let instance = unsafe { GetModuleHandleW(None)? };

        let left = unsafe { GetSystemMetrics(SM_XVIRTUALSCREEN) };
        let top = unsafe { GetSystemMetrics(SM_YVIRTUALSCREEN) };
        let right = left + unsafe { GetSystemMetrics(SM_CXVIRTUALSCREEN) };
        let bottom = top + unsafe { GetSystemMetrics(SM_CYVIRTUALSCREEN) };
        let virtual_screen = RECT {
            left,
            top,
            right,
            bottom,
        };

        let class = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(Self::wndproc),
            hInstance: instance.into(),
            lpszClassName: w!("NorbannerAreaPicker"),
            hCursor: LoadCursorW(None, IDC_CROSS)?,
            ..Default::default()
        };
        unsafe {
            RegisterClassW(&class);
        }

        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED,
                w!("NorbannerAreaPicker"),
                w!("Norbanner Area Picker"),
                WS_POPUP,
                left,
                top,
                right - left,
                bottom - top,
                None,
                None,
                Some(instance.into()),
                None,
            )?
        };

        unsafe {
            SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, 0)?;
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            SetCapture(hwnd);
        }

        let hdc = unsafe { GetDC(hwnd) };

        let previous_front = unsafe { GetForegroundWindow() };

        Ok(Self {
            hwnd,
            hdc,
            virtual_screen,
            selection: Rect::default(),
            drag_start: None,
            grab: Grab::None,
            previous_front,
            running: true,
            confirmed: None,
        })
    }

    /// The selection's handle under a point, or None.
    fn handle_at(&self, x: f32, y: f32) -> Handle {
        let s = &self.selection;
        if s.w < HANDLE_SIZE * 2.0 || s.h < HANDLE_SIZE * 2.0 {
            return Handle::None;
        }
        let half = HANDLE_SIZE / 2.0;
        let on_left = x >= s.x - half && x < s.x + half;
        let on_right = x >= s.right() - half && x < s.right() + half;
        let on_top = y >= s.y - half && y < s.y + half;
        let on_bottom = y >= s.bottom() - half && y < s.bottom() + half;
        match (on_left, on_right, on_top, on_bottom) {
            (true, false, true, false) => Handle::TopLeft,
            (false, true, true, false) => Handle::TopRight,
            (false, true, false, true) => Handle::BottomRight,
            (true, false, false, true) => Handle::BottomLeft,
            (false, true, false, false) => Handle::Right,
            (true, false, false, false) => Handle::Left,
            (false, false, true, false) => Handle::Top,
            (false, false, false, true) => Handle::Bottom,
            _ => Handle::None,
        }
    }

    /// The cursor to show for a handle.
    fn cursor_for(handle: Handle) -> windows::core::PCWSTR {
        match handle {
            Handle::TopLeft | Handle::BottomRight => w!("IDC_SIZENWSE"),
            Handle::TopRight | Handle::BottomLeft => w!("IDC_SIZENESW"),
            Handle::Top | Handle::Bottom => IDC_SIZENS,
            Handle::Left | Handle::Right => IDC_SIZEWE,
            Handle::None => IDC_CROSS,
        }
    }

    /// Clamps the selection to the virtual screen.
    fn clamp_to_screen(&mut self) {
        let vs = &self.virtual_screen;
        let left = vs.left as f32;
        let top = vs.top as f32;
        let right = vs.right as f32;
        let bottom = vs.bottom as f32;
        if self.selection.x < left {
            self.selection.x = left;
        }
        if self.selection.y < top {
            self.selection.y = top;
        }
        if self.selection.right() > right {
            self.selection.x = (right - self.selection.w).max(left);
        }
        if self.selection.bottom() > bottom {
            self.selection.y = (bottom - self.selection.h).max(top);
        }
    }

    /// Starts a drag from the current pointer position.
    fn start_drag(&mut self, x: f32, y: f32) {
        let handle = self.handle_at(x, y);
        self.grab = match handle {
            Handle::None => Grab::Move(x - self.selection.x, y - self.selection.y),
            h => Grab::Resize(h),
        };
        self.drag_start = Some((x, y));
    }

    /// Updates the selection during a drag.
    fn drag_to(&mut self, x: f32, y: f32) {
        let Some((start_x, start_y)) = self.drag_start else {
            return;
        };
        let dx = x - start_x;
        let dy = y - start_y;
        match self.grab {
            Grab::Move(ox, oy) => {
                self.selection.x = (start_x - ox) + dx;
                self.selection.y = (start_y - oy) + dy;
                self.clamp_to_screen();
            }
            Grab::Resize(handle) => {
                let mut new = self.selection;
                match handle {
                    Handle::TopLeft => {
                        new.x = (start_x + dx).min(new.right() - MIN_SELECTION);
                        new.y = (start_y + dy).min(new.bottom() - MIN_SELECTION);
                        new.w = new.right() - new.x;
                        new.h = new.bottom() - new.y;
                    }
                    Handle::Top => {
                        new.y = (start_y + dy).min(new.bottom() - MIN_SELECTION);
                        new.h = new.bottom() - new.y;
                    }
                    Handle::TopRight => {
                        new.w = (start_x + dx - new.x).max(MIN_SELECTION);
                        new.y = (start_y + dy).min(new.bottom() - MIN_SELECTION);
                        new.h = new.bottom() - new.y;
                    }
                    Handle::Right => {
                        new.w = (start_x + dx - new.x).max(MIN_SELECTION);
                    }
                    Handle::BottomRight => {
                        new.w = (start_x + dx - new.x).max(MIN_SELECTION);
                        new.h = (start_y + dy - new.y).max(MIN_SELECTION);
                    }
                    Handle::Bottom => {
                        new.h = (start_y + dy - new.y).max(MIN_SELECTION);
                    }
                    Handle::BottomLeft => {
                        new.x = (start_x + dx).min(new.right() - MIN_SELECTION);
                        new.w = new.right() - new.x;
                        new.h = (start_y + dy - new.y).max(MIN_SELECTION);
                    }
                    Handle::Left => {
                        new.x = (start_x + dx).min(new.right() - MIN_SELECTION);
                        new.w = new.right() - new.x;
                    }
                    Handle::None => {}
                }
                self.selection = new;
                self.clamp_to_screen();
            }
        }
    }

    /// Ends a drag.
    fn end_drag(&mut self) {
        self.drag_start = None;
        self.grab = Grab::None;
    }

    /// Confirms the selection if it is large enough.
    fn confirm(&mut self) {
        if self.selection.w >= MIN_SELECTION && self.selection.h >= MIN_SELECTION {
            self.confirmed = Some(self.selection);
        }
        self.running = false;
    }

    /// Cancels the picker.
    fn cancel(&mut self) {
        self.running = false;
    }

    /// Closes the overlay window and restores focus.
    fn close(&mut self) {
        unsafe {
            let _ = ReleaseCapture();
            let _ = DestroyWindow(self.hwnd);
            if !self.previous_front.is_invalid() {
                let _ = SetForegroundWindow(self.previous_front);
            }
        }
    }
}