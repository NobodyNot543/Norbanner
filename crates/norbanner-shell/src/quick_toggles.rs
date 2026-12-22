//! Quick toggles for the Quick Actions panel: Wi-Fi, Bluetooth, microphone,
//! Windows Settings, Focus / Do Not Disturb and one extra shortcut.
//!
//! Nothing here fakes a state. Every binary toggle reads Windows' state, and
//! after a change is requested it re-reads that state and only reports
//! success when the system confirmed it. Where Windows has no safe public
//! control for an unpackaged process (Do Not Disturb on Windows 11), the
//! toggle is a shortcut to Windows' own settings page, not a fake switch.

use windows::Win32::{
    Foundation::{LPARAM, WPARAM},
    Media::Audio::{
        Endpoints::IAudioEndpointVolume, IMMDeviceEnumerator, MMDeviceEnumerator, eCapture, eConsole,
    },
    System::{
        Com::{CLSCTX_ALL, CoCreateInstance},
        Registry::{
            HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_SET_VALUE,
            REG_DWORD, REG_OPTION_NON_VOLATILE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegCloseKey,
            RegCreateKeyExW, RegGetValueW, RegSetValueExW,
        },
    },
    UI::WindowsAndMessaging::{
        HWND_BROADCAST, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_SETTINGCHANGE,
    },
};
use windows::core::{HSTRING, PCWSTR, w};


/// Identifies one quick toggle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ToggleKind {
    Wifi,
    Bluetooth,
    Microphone,
    WindowsSettings,
    Focus,
    Extra,
}

impl ToggleKind {
    pub const ALL: [Self; 6] = [
        Self::Wifi,
        Self::Bluetooth,
        Self::Microphone,
        Self::WindowsSettings,
        Self::Focus,
        Self::Extra,
    ];

    #[must_use]
    pub fn index(self) -> usize {
        match self {
            Self::Wifi => 0,
            Self::Bluetooth => 1,
            Self::Microphone => 2,
            Self::WindowsSettings => 3,
            Self::Focus => 4,
            Self::Extra => 5,
        }
    }
}

/// What a toggle represents on screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToggleValue {
    /// A real binary state (`on` = enabled; for the microphone, unmuted).
    State { on: bool },
    /// A momentary action that opens Windows Settings; has no on/off state.
    SettingsShortcut,
    /// Hardware or API missing: shown disabled, never simulated.
    Unavailable,
}

/// One toggle's presentation state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ToggleView {
    pub value: ToggleValue,
    pub busy: bool,
    /// Set briefly after a failed operation so the UI can show an error hint.
    pub failed: bool,
}

impl Default for ToggleView {
    fn default() -> Self {
        Self {
            value: ToggleValue::Unavailable,
            busy: false,
            failed: false,
        }
    }
}

impl ToggleView {
    #[must_use]
    pub fn active(self) -> bool {
        match self.value {
            ToggleValue::State { on } => on,
            ToggleValue::SettingsShortcut | ToggleValue::Unavailable => false,
        }
    }

    /// The switch position to draw, if this is a binary toggle.
    #[must_use]
    pub fn switch_checked(self) -> Option<bool> {
        match self.value {
            ToggleValue::State { on } => Some(on),
            ToggleValue::SettingsShortcut | ToggleValue::Unavailable => None,
        }
    }
}

/// Pure state holder for the six toggles. Refreshes never overwrite a toggle
/// while an operation is still in flight on it, and failures keep the last
/// confirmed state rather than inventing one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct QuickToggleStates {
    views: [ToggleView; 6],
}

impl QuickToggleStates {
    #[must_use]
    pub fn view(&self, kind: ToggleKind) -> ToggleView {
        self.views[kind.index()]
    }

    /// Marks a toggle operation as starting.
    pub fn begin(&mut self, kind: ToggleKind) {
        let view = &mut self.views[kind.index()];
        if view.value != ToggleValue::Unavailable {
            view.busy = true;
            view.failed = false;
        }
    }

    /// Applies a confirmed operation result (or records its failure).
    pub fn complete(&mut self, kind: ToggleKind, result: Result<ToggleValue, String>) -> bool {
        let view = &mut self.views[kind.index()];
        view.busy = false;
        match result {
            Ok(value) => {
                view.value = value;
                view.failed = false;
                true
            }
            Err(_) => {
                view.failed = true;
                false
            }
        }
    }

    /// Updates a toggle from a background read; ignored while busy.
    pub fn refresh(&mut self, kind: ToggleKind, value: ToggleValue) {
        let view = &mut self.views[kind.index()];
        if view.busy {
            return;
        }
        view.value = value;
        view.failed = false;
    }
}

fn mic_endpoint() -> Option<IAudioEndpointVolume> {
    // SAFETY: Standard COM creation and activation; objects release on drop.
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let device = enumerator.GetDefaultAudioEndpoint(eCapture, eConsole).ok()?;
        device.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).ok()
    }
}

/// Whether the default capture endpoint is unmuted (`true` = mic ready).
#[must_use]
pub fn microphone_on() -> Option<bool> {
    let endpoint = mic_endpoint()?;
    // SAFETY: Live endpoint volume object.
    unsafe { endpoint.GetMute().ok() }.map(|muted| !muted.as_bool())
}

/// Sets the default capture endpoint's mute state and confirms it.
pub fn set_microphone_on(on: bool) -> Result<ToggleValue, String> {
    let endpoint = mic_endpoint().ok_or_else(|| "no microphone".to_string())?;
    // SAFETY: Live endpoint volume object.
    unsafe { endpoint.SetMute(!on, std::ptr::null()) }.map_err(|e| e.to_string())?;
    let muted = unsafe { endpoint.GetMute() }
        .map_err(|e| e.to_string())?
        .as_bool();
    if muted == on {
        return Err("microphone mute state did not change".to_string());
    }
    Ok(ToggleValue::State { on: !muted })
}

pub fn wifi_value() -> ToggleValue {
    crate::wifi::radio_state_checked().map_or(ToggleValue::Unavailable, |on| ToggleValue::State {
        on,
    })
}

pub fn bluetooth_value() -> ToggleValue {
    crate::bluetooth::radio_state_checked().map_or(
        ToggleValue::Unavailable,
        |on| ToggleValue::State { on },
    )
}

pub fn set_wifi(on: bool) -> Result<ToggleValue, String> {
    crate::wifi::set_radio_checked(on).map(|on| ToggleValue::State { on })
}

pub fn set_bluetooth(on: bool) -> Result<ToggleValue, String> {
    crate::bluetooth::set_radio_checked(on).map(|on| ToggleValue::State { on })
}

/// Reads the Windows build number (e.g. 19045, 22631), or `None`.
#[must_use]
pub fn windows_build() -> Option<u32> {
    let mut buffer = [0u16; 32];
    let mut size = (buffer.len() * 2) as u32;
    // SAFETY: Valid local buffer and size for the duration of the call.
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion"),
            w!("CurrentBuildNumber"),
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    if !status.is_ok() || size < 2 {
        return None;
    }
    let units = (size as usize / 2).saturating_sub(1).min(buffer.len());
    String::from_utf16_lossy(&buffer[..units])
        .trim()
        .parse::<u32>()
        .ok()
}

const TOASTS_KEY: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\PushNotifications");
const TOASTS_VALUE: PCWSTR = w!("ToastEnabled");

/// Whether Focus Assist / Do Not Disturb can be toggled directly here.
/// On Windows 11 Focus is managed by Focus sessions and the notification
/// centre, where `ToastEnabled` is only one input: toggling that value alone
/// would misreport the real Focus state, so Windows 11 uses a Settings
/// shortcut instead.
#[must_use]
pub fn focus_direct_supported(build: Option<u32>) -> bool {
    matches!(build, Some(b) if b < 22_000 && b >= 10_000)
}

fn toast_enabled() -> Option<u32> {
    let mut value = 1u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: Valid local DWORD output buffer.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            TOASTS_KEY,
            TOASTS_VALUE,
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut value).cast()),
            Some(&mut size),
        )
    };
    // A missing value means toasts are enabled by default.
    (status.is_ok() || size == size_of::<u32>() as u32).then_some(value)
}

pub fn focus_value(build: Option<u32>) -> ToggleValue {
    if !focus_direct_supported(build) {
        return ToggleValue::SettingsShortcut;
    }
    ToggleValue::State {
        on: toast_enabled().unwrap_or(1) == 0,
    }
}

pub fn set_focus(on: bool, build: Option<u32>) -> Result<ToggleValue, String> {
    if !focus_direct_supported(build) {
        return Err("direct Focus toggle is not supported on this Windows build".into());
    }
    let enabled: u32 = u32::from(!on);
    let bytes = enabled.to_le_bytes();
    // SAFETY: Key handle is closed on every path.
    let status = unsafe {
        let mut key: HKEY = HKEY::default();
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            TOASTS_KEY,
            None,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut key,
            None,
        )
        .ok()
        .map_err(|e| e.to_string())?;
        let result = RegSetValueExW(key, TOASTS_VALUE, None, REG_DWORD, Some(&bytes));
        let _ = RegCloseKey(key);
        result
    };
    status.ok().map_err(|e| e.to_string())?;
    // Ask Explorer / the shell components to pick up the toast setting.
    let area = HSTRING::from("TraySettings");
    // SAFETY: Read-only notification to top-level windows; bounded timeout.
    unsafe {
        let _ = SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            WPARAM(0),
            LPARAM(area.as_ptr() as isize),
            SMTO_ABORTIFHUNG,
            200,
            None,
        );
    }
    let after = focus_value(build);
    if after == (ToggleValue::State { on }) {
        Ok(after)
    } else {
        Err("Focus setting did not take effect".into())
    }
}

/// Reads every hardware-backed toggle once. Call on a worker thread (radio
/// access and Core Audio may block briefly).
#[must_use]
pub fn read_states(build: Option<u32>) -> [(ToggleKind, ToggleValue); 5] {
    [
        (ToggleKind::Wifi, wifi_value()),
        (ToggleKind::Bluetooth, bluetooth_value()),
        (ToggleKind::Microphone, microphone_on().map_or(ToggleValue::Unavailable, |on| {
            ToggleValue::State { on }
        })),
        (ToggleKind::Focus, focus_value(build)),
        (
            ToggleKind::WindowsSettings,
            ToggleValue::SettingsShortcut,
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggle_indices_are_unique_and_complete() {
        let mut indices: Vec<usize> = ToggleKind::ALL.iter().map(|k| k.index()).collect();
        indices.sort_unstable();
        assert_eq!(indices, vec![0, 1, 2, 3, 4, 5]);
    }

    #[test]
    fn optimistic_changes_are_not_shown_before_confirmation() {
        let mut states = QuickToggleStates::default();
        states.refresh(ToggleKind::Wifi, ToggleValue::State { on: false });
        states.begin(ToggleKind::Wifi);
        assert_eq!(
            states.view(ToggleKind::Wifi).switch_checked(),
            Some(false),
            "value must stay at the confirmed state while busy"
        );
        assert!(states.view(ToggleKind::Wifi).busy);
        // A background refresh while busy must not race the pending change.
        states.refresh(ToggleKind::Wifi, ToggleValue::State { on: false });
        assert_eq!(states.view(ToggleKind::Wifi).switch_checked(), Some(false));
        assert!(states.complete(ToggleKind::Wifi, Ok(ToggleValue::State { on: true })));
        assert_eq!(states.view(ToggleKind::Wifi).switch_checked(), Some(true));
        assert!(!states.view(ToggleKind::Wifi).busy);
    }

    #[test]
    fn failures_keep_confirmed_state_and_flag_error() {
        let mut states = QuickToggleStates::default();
        states.refresh(ToggleKind::Bluetooth, ToggleValue::State { on: true });
        states.begin(ToggleKind::Bluetooth);
        assert!(!states.complete(ToggleKind::Bluetooth, Err("denied".into())));
        let view = states.view(ToggleKind::Bluetooth);
        assert_eq!(view.switch_checked(), Some(true));
        assert!(view.failed);
        assert!(!view.busy);
    }

    #[test]
    fn unsupported_hardware_cannot_enter_busy_state() {
        let mut states = QuickToggleStates::default();
        states.begin(ToggleKind::Microphone);
        assert!(!states.view(ToggleKind::Microphone).busy);
        assert_eq!(states.view(ToggleKind::Microphone).switch_checked(), None);
    }

    #[test]
    fn windows_settings_is_never_a_fake_binary_switch() {
        let view = ToggleView {
            value: ToggleValue::SettingsShortcut,
            busy: false,
            failed: false,
        };
        assert!(!view.active());
        assert_eq!(view.switch_checked(), None);
    }

    #[test]
    fn focus_direct_toggle_is_only_for_windows_10_builds() {
        assert!(focus_direct_supported(Some(19_045)));
        assert!(!focus_direct_supported(Some(22_621)));
        assert!(!focus_direct_supported(Some(10_000 - 1)));
        assert!(!focus_direct_supported(None));
    }

    #[test]
    fn settings_shortcut_value_mapping() {
        assert_eq!(focus_value(Some(22_000)), ToggleValue::SettingsShortcut);
        assert_eq!(focus_value(None), ToggleValue::SettingsShortcut);
    }

}
