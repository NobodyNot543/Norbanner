//! A right-click menu: Windows' own popup menu, in the shell's light or
//! dark mode.

use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        System::LibraryLoader::{GetProcAddress, LoadLibraryW},
        UI::WindowsAndMessaging::{
            AppendMenuW, CreatePopupMenu, DestroyMenu, HMENU, MF_CHECKED, MF_POPUP, MF_SEPARATOR,
            MF_STRING, PostMessageW, SetForegroundWindow, TPM_LEFTALIGN, TPM_NONOTIFY,
            TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenuEx, WM_NULL,
        },
    },
    core::{HSTRING, PCSTR, PCWSTR, w},
};

/// One line of the menu; `None` draws a separator.
pub type Item<'a> = Option<(u32, &'a str)>;

/// A line of a menu with submenus and check marks.
pub enum Entry {
    Item(u32, String),
    /// An item with a check mark when `true`.
    Check(u32, String, bool),
    Separator,
    Sub(String, Vec<Entry>),
}

/// Shows the menu at the screen point (`x`, `y`) and waits for a choice:
/// the chosen item's id, or `None` if the menu was dismissed.
pub fn show(owner: HWND, x: i32, y: i32, items: &[Item], dark: bool) -> Option<u32> {
    let entries: Vec<Entry> = items
        .iter()
        .map(|item| match item {
            Some((id, label)) => Entry::Item(*id, (*label).to_string()),
            None => Entry::Separator,
        })
        .collect();
    show_entries(owner, x, y, &entries, dark)
}

/// As `show`, with submenus and check marks.
pub fn show_entries(owner: HWND, x: i32, y: i32, entries: &[Entry], dark: bool) -> Option<u32> {
    set_dark(dark);
    // SAFETY: The menu is created, shown and destroyed here (submenus with
    // it); the strings outlive the AppendMenuW calls that copy them.
    unsafe {
        let menu = build(entries)?;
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

unsafe fn build(entries: &[Entry]) -> Option<HMENU> {
    // SAFETY: Guaranteed by the caller: the menu is destroyed by it, which
    // destroys the submenus attached here.
    unsafe {
        let menu = CreatePopupMenu().ok()?;
        for entry in entries {
            match entry {
                Entry::Item(id, label) | Entry::Check(id, label, _) => {
                    let checked = matches!(entry, Entry::Check(_, _, true));
                    let label = HSTRING::from(label.as_str());
                    let flags = if checked {
                        MF_STRING | MF_CHECKED
                    } else {
                        MF_STRING
                    };
                    let _ = AppendMenuW(menu, flags, *id as usize, PCWSTR(label.as_ptr()));
                }
                Entry::Separator => {
                    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
                }
                Entry::Sub(label, children) => {
                    if let Some(sub) = build(children) {
                        let label = HSTRING::from(label.as_str());
                        let _ = AppendMenuW(menu, MF_POPUP, sub.0 as usize, PCWSTR(label.as_ptr()));
                    }
                }
            }
        }
        Some(menu)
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
