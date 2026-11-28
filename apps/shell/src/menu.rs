//! A right-click menu: Windows' own popup menu, in the shell's light or
//! dark mode.

use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        System::LibraryLoader::{GetProcAddress, LoadLibraryW},
        UI::WindowsAndMessaging::{
            AppendMenuW, CreatePopupMenu, DestroyMenu, MF_SEPARATOR, MF_STRING, PostMessageW,
            SetForegroundWindow, TPM_LEFTALIGN, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON,
            TrackPopupMenuEx, WM_NULL,
        },
    },
    core::{HSTRING, PCSTR, PCWSTR, w},
};

/// One line of the menu; `None` draws a separator.
pub type Item<'a> = Option<(u32, &'a str)>;

/// Shows the menu at the screen point (`x`, `y`) and waits for a choice:
/// the chosen item's id, or `None` if the menu was dismissed.
pub fn show(owner: HWND, x: i32, y: i32, items: &[Item], dark: bool) -> Option<u32> {
    set_dark(dark);
    // SAFETY: The menu is created, shown and destroyed here; the strings
    // outlive the AppendMenuW calls that copy them.
    unsafe {
        let menu = CreatePopupMenu().ok()?;
        for item in items {
            match item {
                Some((id, label)) => {
                    let label = HSTRING::from(*label);
                    let _ = AppendMenuW(menu, MF_STRING, *id as usize, PCWSTR(label.as_ptr()));
                }
                None => {
                    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
                }
            }
        }
        // The owner must be in front, or the menu would not close when the
        // pointer clicks elsewhere.
        let _ = SetForegroundWindow(owner);
        let chosen = TrackPopupMenuEx(
            menu,
            (TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON | TPM_LEFTALIGN).0,
            x,
            y,
            owner,
            None,
        );
        let _ = PostMessageW(Some(owner), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        (chosen.0 > 0).then_some(chosen.0 as u32)
    }
}

/// Popup menus follow the app's preferred mode, which only uxtheme's
/// unnamed exports set (ordinals 135 and 136, used by Windows' own apps).
fn set_dark(dark: bool) {
    type SetPreferredAppMode = unsafe extern "system" fn(i32) -> i32;
    type FlushMenuThemes = unsafe extern "system" fn();
    // SAFETY: Both exports exist since Windows 10 1903 with these
    // signatures; a missing one is skipped.
    unsafe {
        let Ok(uxtheme) = LoadLibraryW(w!("uxtheme.dll")) else {
            return;
        };
        if let Some(set) = GetProcAddress(uxtheme, PCSTR(135 as *const u8)) {
            let set: SetPreferredAppMode = std::mem::transmute(set);
            // 2: always dark, 3: always light.
            set(if dark { 2 } else { 3 });
        }
        if let Some(flush) = GetProcAddress(uxtheme, PCSTR(136 as *const u8)) {
            let flush: FlushMenuThemes = std::mem::transmute(flush);
            flush();
        }
    }
}
