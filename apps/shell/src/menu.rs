//! A right-click menu: Windows' own popup menu, in the shell's light or
//! dark mode.

use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
        System::LibraryLoader::{GetProcAddress, LoadLibraryW},
        UI::{
            Shell::{
                BHID_SFUIObject, CMF_CANRENAME, CMF_NORMAL, CMIC_MASK_PTINVOKE,
                CMINVOKECOMMANDINFOEX, GCS_VERBW, IContextMenu, IContextMenu2, IContextMenu3,
                IShellItem, SHCreateItemFromParsingName, SHGetDesktopFolder,
            },
            WindowsAndMessaging::{
                AppendMenuW, CreatePopupMenu, DestroyMenu, GetMenuItemCount, HMENU, MF_CHECKED,
                MF_POPUP, MF_SEPARATOR, MF_STRING, PostMessageW, SW_SHOWNORMAL,
                SetForegroundWindow, TPM_LEFTALIGN, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON,
                TrackPopupMenuEx, WM_NULL,
            },
        },
    },
    core::{HSTRING, Interface, PCSTR, PCWSTR, PSTR, w},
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

/// What Windows' own menu is for.
pub enum ShellTarget<'a> {
    /// A file, folder or shell item, by parsing name.
    Item(&'a str),
    /// The Desktop folder's background (New, Paste, Display settings…).
    Background,
}

/// What came of a menu with Windows' own commands.
#[derive(Debug, PartialEq, Eq)]
pub enum ShellChoice {
    /// Dismissed, or a Windows command that ran by itself.
    Done,
    /// One of our own entries.
    Ours(u32),
    /// "Rename": the caller handles it.
    Rename,
}

thread_local! {
    /// The Windows menu being shown: its submenus ("Open with", "Send to")
    /// fill in as they open, from the owner window's messages.
    static ACTIVE: std::cell::RefCell<Option<IContextMenu2>> = const { std::cell::RefCell::new(None) };
}

/// Hands the menu messages a Windows context menu needs to it, while one
/// is shown. Called first by the shell's window procedure.
pub fn forward(msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
    const WM_DRAWITEM: u32 = 0x002B;
    const WM_MEASUREITEM: u32 = 0x002C;
    const WM_INITMENUPOPUP: u32 = 0x0117;
    const WM_MENUCHAR: u32 = 0x0120;
    if !matches!(
        msg,
        WM_DRAWITEM | WM_MEASUREITEM | WM_INITMENUPOPUP | WM_MENUCHAR
    ) {
        return None;
    }
    ACTIVE.with(|active| {
        let active = active.borrow();
        let menu = active.as_ref()?;
        let mut result = LRESULT(0);
        // SAFETY: Forwards a menu message to the menu that owns it.
        unsafe {
            if let Ok(menu3) = menu.cast::<IContextMenu3>() {
                menu3
                    .HandleMenuMsg2(msg, wparam, lparam, Some(&mut result))
                    .ok()?;
            } else {
                menu.HandleMenuMsg(msg, wparam, lparam).ok()?;
            }
        }
        Some(result)
    })
}

/// Shows Windows' own menu for `target` (as Explorer does), with `ours` on
/// top, and runs the Windows command chosen.
pub fn show_shell(
    owner: HWND,
    x: i32,
    y: i32,
    target: &ShellTarget,
    ours: &[Entry],
    dark: bool,
) -> ShellChoice {
    const OURS: u32 = 0x8000;
    set_dark(dark);
    // SAFETY: Documented shell calls; the menu and the shell's menu object
    // live until the end of this function.
    unsafe {
        let shell: Option<IContextMenu> = match target {
            ShellTarget::Item(id) => {
                SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(*id), None)
                    .and_then(|item| item.BindToHandler(None, &BHID_SFUIObject))
                    .ok()
            }
            ShellTarget::Background => SHGetDesktopFolder()
                .and_then(|folder| folder.CreateViewObject(owner))
                .ok(),
        };
        let shifted: Vec<Entry> = ours.iter().map(|entry| offset(entry, OURS)).collect();
        let Some(menu) = build(&shifted) else {
            return ShellChoice::Done;
        };
        if let Some(shell) = &shell {
            if !shifted.is_empty() {
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            }
            let count = GetMenuItemCount(Some(menu)).max(0) as u32;
            let _ = shell.QueryContextMenu(menu, count, 1, OURS - 1, CMF_NORMAL | CMF_CANRENAME);
            ACTIVE.with(|active| *active.borrow_mut() = shell.cast::<IContextMenu2>().ok());
        }
        let _ = SetForegroundWindow(owner);
        let chosen = TrackPopupMenuEx(
            menu,
            (TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON | TPM_LEFTALIGN).0,
            x,
            y,
            owner,
            None,
        )
        .0 as u32;
        ACTIVE.with(|active| *active.borrow_mut() = None);
        let _ = PostMessageW(Some(owner), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        if chosen == 0 {
            return ShellChoice::Done;
        }
        if chosen >= OURS {
            return ShellChoice::Ours(chosen - OURS);
        }
        let Some(shell) = shell else {
            return ShellChoice::Done;
        };
        let command = (chosen - 1) as usize;
        let mut verb = [0u16; 64];
        let named = shell
            .GetCommandString(
                command,
                GCS_VERBW,
                None,
                PSTR(verb.as_mut_ptr().cast()),
                verb.len() as u32,
            )
            .is_ok();
        let verb =
            String::from_utf16_lossy(&verb[..verb.iter().position(|&c| c == 0).unwrap_or(0)]);
        if named && verb.eq_ignore_ascii_case("rename") {
            return ShellChoice::Rename;
        }
        let info = CMINVOKECOMMANDINFOEX {
            cbSize: size_of::<CMINVOKECOMMANDINFOEX>() as u32,
            // CMIC_MASK_UNICODE | CMIC_MASK_PTINVOKE
            fMask: 0x4000 | CMIC_MASK_PTINVOKE,
            hwnd: owner,
            lpVerb: PCSTR(command as *const u8),
            lpVerbW: PCWSTR(command as *const u16),
            nShow: SW_SHOWNORMAL.0,
            ptInvoke: POINT { x, y },
            ..Default::default()
        };
        let _ = shell.InvokeCommand((&raw const info).cast());
        ShellChoice::Done
    }
}

/// `entry` with its ids moved up by `by`.
fn offset(entry: &Entry, by: u32) -> Entry {
    match entry {
        Entry::Item(id, label) => Entry::Item(id + by, label.clone()),
        Entry::Check(id, label, on) => Entry::Check(id + by, label.clone(), *on),
        Entry::Separator => Entry::Separator,
        Entry::Sub(label, children) => Entry::Sub(
            label.clone(),
            children.iter().map(|c| offset(c, by)).collect(),
        ),
    }
}
