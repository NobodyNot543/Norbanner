//! The Control Center: one sheet with Keep Awake, the Screen Recorder, the
//! saved recordings and the quick toggles.

use std::time::{SystemTime, UNIX_EPOCH};

use norbanner_core::geom::Rect;
use norbanner_shell::quick_toggles::{ToggleKind, ToggleValue};

use super::style::{BUTTON, GAP, Look, RADIUS};
use crate::{
    actions::Action,
    icons,
    render::paint::TextStyle,
    screen_recorder::{RecorderSource, RecorderStatus, Recording},
    state::SystemState,
    ui::Ui,
};

const HEADER: f32 = 30.0;
const CAPTION: f32 = 16.0;
const CAPTION_GAP: f32 = 6.0;
const SECTION_GAP: f32 = 12.0;
const TILE: f32 = 48.0;
const STATUS: f32 = 20.0;
const ROW: f32 = 38.0;
const ROW_GAP: f32 = 4.0;
const TOGGLE: f32 = 58.0;
/// Recordings shown without scrolling.
pub const RECORDINGS: usize = 3;

const KEEP: f32 = CAPTION + CAPTION_GAP + TILE;
const RECORDER: f32 = CAPTION + CAPTION_GAP + STATUS + GAP + BUTTON;
const TOGGLES: f32 = CAPTION + CAPTION_GAP + TOGGLE;
/// Everything but the recordings.
const FIXED: f32 = HEADER + KEEP + RECORDER + TOGGLES + 3.0 * SECTION_GAP;
const HISTORY: f32 =
    CAPTION + CAPTION_GAP + RECORDINGS as f32 * ROW + (RECORDINGS - 1) as f32 * ROW_GAP;
const FRAME: f32 = 2.0 * (super::style::INSET + super::style::PAD);

/// The panel's height with nothing left out.
pub const HEIGHT: f32 = FRAME + FIXED + SECTION_GAP + HISTORY;

/// How many recording rows fit in `content` high; `None` leaves the whole
/// section out.
fn history_rows(content: f32) -> Option<usize> {
    let room = content - FIXED - SECTION_GAP - CAPTION - CAPTION_GAP;
    let rows = ((room + ROW_GAP) / (ROW + ROW_GAP)).floor();
    (rows >= 1.0).then(|| (rows as usize).min(RECORDINGS))
}

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

pub fn age(then: i64, now: i64) -> String {
    let age = now.saturating_sub(then).max(0);
    match age {
        0..=59 => "now".into(),
        60..=3599 => format!("{}m ago", age / 60),
        3600..=86399 => format!("{}h ago", age / 3600),
        _ => format!("{}d ago", age / 86400),
    }
}

fn file_size(bytes: u64) -> String {
    const MB: f64 = 1024.0 * 1024.0;
    let mb = bytes as f64 / MB;
    if mb >= 1024.0 {
        format!("{:.1} GB", mb / 1024.0)
    } else if mb >= 1.0 {
        format!("{mb:.0} MB")
    } else {
        format!("{} KB", (bytes / 1024).max(1))
    }
}

fn clock(seconds: u64) -> String {
    if seconds >= 3600 {
        format!(
            "{}:{:02}:{:02}",
            seconds / 3600,
            seconds / 60 % 60,
            seconds % 60
        )
    } else {
        format!("{:02}:{:02}", seconds / 60, seconds % 60)
    }
}

fn row_of(area: Rect, y: f32, h: f32, count: usize) -> impl Iterator<Item = Rect> {
    let w = ((area.w - GAP * (count as f32 - 1.0)) / count as f32).max(1.0);
    (0..count).map(move |i| Rect::new(area.x + i as f32 * (w + GAP), y, w, h))
}

pub fn draw(ui: &mut Ui<'_, '_>, look: &Look, drawer: Rect, state: &SystemState) {
    let area = look.sheet(ui, drawer);
    let font = ui.t.font.small;

    ui.p.icon(
        icons::SETTINGS,
        area.x + 10.0,
        area.y + HEADER / 2.0 - 2.0,
        20.0,
        0.0,
        look.accent,
    );
    ui.p.text(
        "Control Center",
        Rect::new(area.x + 28.0, area.y - 2.0, area.w - 28.0, HEADER),
        TextStyle::new(ui.t.font.normal * 1.05).weight(700.0),
        look.text,
    );
    let mut y = area.y + HEADER;

    keep_awake(ui, look, area, y, state);
    y += KEEP + SECTION_GAP;
    recorder(ui, look, area, y, state);
    y += RECORDER + SECTION_GAP;
    if let Some(rows) = history_rows(area.h) {
        history(ui, look, area, y, rows, state);
    }

    let y = area.bottom() - TOGGLES;
    look.caption(ui, Rect::new(area.x, y, area.w, CAPTION), "QUICK TOGGLES");
    let kinds = [
        ToggleKind::Wifi,
        ToggleKind::Bluetooth,
        ToggleKind::Microphone,
        ToggleKind::Focus,
        ToggleKind::WindowsSettings,
    ];
    let cells = row_of(area, y + CAPTION + CAPTION_GAP, TOGGLE, kinds.len());
    for (kind, rect) in kinds.into_iter().zip(cells) {
        toggle(ui, look, rect, kind, state, font);
    }
}

fn keep_awake(ui: &mut Ui<'_, '_>, look: &Look, area: Rect, y: f32, state: &SystemState) {
    let font = ui.t.font.small;
    look.caption(ui, Rect::new(area.x, y, area.w, CAPTION), "KEEP AWAKE");
    let sleep = state.keep_awake.prevent_sleep;
    let display = state.keep_awake.keep_display_on;
    let tiles = [
        (
            icons::BEDTIME,
            "Prevent sleep",
            sleep,
            Action::KeepAwakeSleep(!sleep),
        ),
        (
            icons::BRIGHTNESS_HIGH,
            "Display on",
            display,
            Action::KeepAwakeDisplay(!display),
        ),
    ];
    let cells = row_of(area, y + CAPTION + CAPTION_GAP, TILE, 2);
    for ((glyph, title, on, action), rect) in tiles.into_iter().zip(cells) {
        look.control(ui, rect, on, look.accent, Some(action));
        let middle = rect.y + rect.h / 2.0;
        ui.p.icon(
            glyph,
            rect.x + 21.0,
            middle,
            20.0,
            if on { 1.0 } else { 0.0 },
            if on { look.accent } else { look.dim },
        );
        let words = Rect::new(rect.x + 40.0, rect.y + 6.0, rect.w - 46.0, 19.0);
        ui.p.text(
            title,
            words,
            TextStyle::new(font * 0.9).weight(600.0),
            look.text,
        );
        let (status, colour) = if state.keep_awake_failed {
            ("Failed · retry", look.error)
        } else if on {
            ("On", look.accent)
        } else {
            ("Off", look.dim)
        };
        ui.p.text(
            status,
            Rect::new(words.x, rect.y + 25.0, words.w, 17.0),
            TextStyle::new(font * 0.8),
            colour,
        );
    }
}

fn recorder(ui: &mut Ui<'_, '_>, look: &Look, area: Rect, y: f32, state: &SystemState) {
    use RecorderStatus::*;
    let font = ui.t.font.small;
    let recorder = &state.recorder;
    look.caption(ui, Rect::new(area.x, y, area.w, CAPTION), "SCREEN RECORDER");

    let source = match recorder.source {
        RecorderSource::Display => "screen",
        RecorderSource::Window => "window",
        RecorderSource::Region => "region",
    };
    let (status, colour) = match recorder.status {
        Idle | Cancelled => ("Ready to record".to_string(), look.dim),
        Starting => (format!("Choosing {source}…"), look.accent),
        Recording => (format!("Recording {source}"), look.error),
        Paused => ("Paused".to_string(), look.accent),
        Finalizing => ("Saving recording…".to_string(), look.accent),
        Completed => ("Recording saved".to_string(), look.accent),
        Failed => (
            recorder.error.as_ref().map_or_else(
                || "Recording failed".to_string(),
                |error| format!("Failed: {error}"),
            ),
            look.error,
        ),
    };
    let line = Rect::new(area.x, y + CAPTION + CAPTION_GAP, area.w, STATUS);
    let live = matches!(recorder.status, Recording | Paused);
    let mut x = line.x;
    if live {
        ui.p.rect(
            Rect::new(x, line.y + STATUS / 2.0 - 4.0, 8.0, 8.0),
            4.0,
            colour,
        );
        x += 15.0;
        let time = clock(recorder.elapsed.as_secs());
        let style = TextStyle::new(font).weight(700.0);
        let (width, _) = ui.p.measure(&time, style);
        ui.p.text(
            &time,
            Rect::new(line.right() - width - 1.0, line.y, width + 1.0, STATUS),
            style,
            look.text,
        );
    }
    ui.p.text(
        &status,
        Rect::new(
            x,
            line.y,
            line.right() - x - if live { 70.0 } else { 0.0 },
            STATUS,
        ),
        TextStyle::new(font * 0.9).weight(600.0),
        colour,
    );

    let y = line.bottom() + GAP;
    let buttons: Vec<(Option<char>, &str, _, Action)> = match recorder.status {
        Idle | Completed | Cancelled | Failed => [
            ("Screen", RecorderSource::Display),
            ("Window", RecorderSource::Window),
            ("Region", RecorderSource::Region),
        ]
        .into_iter()
        .map(|(label, source)| (None, label, look.text, Action::ScreenRecorderStart(source)))
        .collect(),
        Recording | Paused => {
            let pause = if recorder.status == Recording {
                (
                    Some(icons::PAUSE),
                    "Pause",
                    look.text,
                    Action::ScreenRecorderPause,
                )
            } else {
                (
                    Some(icons::PLAY_ARROW),
                    "Resume",
                    look.text,
                    Action::ScreenRecorderResume,
                )
            };
            vec![
                pause,
                (
                    Some(icons::CHECK),
                    "Stop",
                    look.accent,
                    Action::ScreenRecorderStop,
                ),
                (
                    Some(icons::DELETE),
                    "Discard",
                    look.error,
                    Action::ScreenRecorderCancel,
                ),
            ]
        }
        Starting => vec![(
            Some(icons::CLOSE),
            "Cancel",
            look.text,
            Action::ScreenRecorderCancel,
        )],
        Finalizing => Vec::new(),
    };
    if buttons.is_empty() {
        let rect = Rect::new(area.x, y, area.w, BUTTON);
        look.control(ui, rect, false, look.accent, None);
        ui.p.text(
            "Writing the video file…",
            rect,
            TextStyle::new(font * 0.9).center(),
            look.dim,
        );
    }
    let count = buttons.len().max(1);
    for ((glyph, label, colour, action), rect) in
        buttons.into_iter().zip(row_of(area, y, BUTTON, count))
    {
        look.button(ui, rect, glyph, label, colour, action);
    }
}

fn history(ui: &mut Ui<'_, '_>, look: &Look, area: Rect, y: f32, rows: usize, state: &SystemState) {
    let font = ui.t.font.small;
    look.caption(
        ui,
        Rect::new(area.x, y, area.w - 30.0, CAPTION),
        "RECORDINGS",
    );
    let folder = Rect::new(area.right() - 24.0, y - 4.0, 24.0, 22.0);
    look.icon_button(
        ui,
        folder,
        icons::OPEN_IN_NEW,
        look.dim,
        Action::OpenRecordingsFolder,
    );
    let y = y + CAPTION + CAPTION_GAP;
    let message = |ui: &mut Ui<'_, '_>, text: &str, colour| {
        ui.p.text(
            text,
            Rect::new(area.x, y, area.w, ROW),
            TextStyle::new(font * 0.88),
            colour,
        );
    };
    match &state.recordings {
        None => message(ui, "Loading…", look.dim),
        Some(Err(error)) => message(ui, error, look.error),
        Some(Ok(found)) if found.is_empty() => message(ui, "No recordings yet", look.dim),
        Some(Ok(found)) => {
            let now = now_unix();
            for (i, recording) in found.iter().take(rows).enumerate() {
                let rect = Rect::new(area.x, y + i as f32 * (ROW + ROW_GAP), area.w, ROW);
                recording_row(ui, look, rect, recording, now);
            }
        }
    }
}

fn recording_row(ui: &mut Ui<'_, '_>, look: &Look, rect: Rect, item: &Recording, now: i64) {
    let font = ui.t.font.small;
    ui.p.rect(rect, RADIUS, look.tile);
    ui.p.icon(
        icons::MOVIE,
        rect.x + 18.0,
        rect.y + rect.h / 2.0,
        18.0,
        0.0,
        look.dim,
    );
    let words = rect.w - 34.0 - 72.0;
    ui.p.text(
        &item.name,
        Rect::new(rect.x + 34.0, rect.y + 3.0, words, 17.0),
        TextStyle::new(font * 0.85).weight(600.0),
        look.text,
    );
    ui.p.text(
        &format!("{} · {}", file_size(item.bytes), age(item.modified, now)),
        Rect::new(rect.x + 34.0, rect.y + 20.0, words, 15.0),
        TextStyle::new(font * 0.74),
        look.dim,
    );
    let show = Rect::new(rect.right() - 34.0, rect.y + 5.0, 28.0, 28.0);
    let play = Rect::new(show.x - 32.0, show.y, 28.0, 28.0);
    look.icon_button(
        ui,
        play,
        icons::PLAY_ARROW,
        look.text,
        Action::OpenPath(item.path.clone()),
    );
    look.icon_button(
        ui,
        show,
        icons::FOLDER,
        look.text,
        Action::ShowRecording(item.path.clone()),
    );
}

fn toggle(
    ui: &mut Ui<'_, '_>,
    look: &Look,
    rect: Rect,
    kind: ToggleKind,
    state: &SystemState,
    font: f32,
) {
    let view = state.quick_toggles.view(kind);
    let on = matches!(view.value, ToggleValue::State { on: true });
    let off = matches!(view.value, ToggleValue::State { on: false });
    let gone = matches!(view.value, ToggleValue::Unavailable);
    let (glyph, label) = match kind {
        ToggleKind::Wifi if off || gone => (icons::WIFI_OFF, "Wi-Fi"),
        ToggleKind::Wifi => (icons::SIGNAL_WIFI_4_BAR, "Wi-Fi"),
        ToggleKind::Bluetooth if off || gone => (icons::BLUETOOTH_DISABLED, "Bluetooth"),
        ToggleKind::Bluetooth => (icons::BLUETOOTH, "Bluetooth"),
        ToggleKind::Microphone => (icons::MIC, "Mic"),
        ToggleKind::Focus => (icons::BEDTIME, "Focus"),
        ToggleKind::WindowsSettings => (icons::SETTINGS, "Settings"),
    };
    let action = (!view.busy && !gone).then_some(Action::QuickToggle(kind));
    look.control(ui, rect, on, look.accent, action);
    let fade = if gone { 0.45 } else { 1.0 };
    let (cx, _) = rect.center();
    ui.p.icon(
        if view.busy { icons::CACHED } else { glyph },
        cx,
        rect.y + 20.0,
        21.0,
        if on { 1.0 } else { 0.0 },
        if on || view.busy {
            look.accent
        } else {
            look.dim.fade(fade)
        },
    );
    // A shortcut opens Windows' own page: it has no state to show.
    if matches!(view.value, ToggleValue::SettingsShortcut) {
        ui.p.icon(
            icons::OPEN_IN_NEW,
            rect.right() - 10.0,
            rect.y + 10.0,
            10.0,
            0.0,
            look.dim.fade(0.7),
        );
    }
    let (words, colour) = if view.failed {
        ("Failed", look.error)
    } else if gone {
        (label, look.dim.fade(fade))
    } else {
        (label, look.text)
    };
    ui.p.text(
        words,
        Rect::new(rect.x + 2.0, rect.y + 35.0, rect.w - 4.0, 17.0),
        TextStyle::new(font * 0.76).weight(600.0).center(),
        colour,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recordings_give_way_on_short_screens() {
        let full = HEIGHT - FRAME;
        assert_eq!(history_rows(full), Some(RECORDINGS));
        assert_eq!(history_rows(full - ROW), Some(RECORDINGS - 1));
        assert_eq!(history_rows(FIXED), None);
    }

    #[test]
    fn times_and_sizes_are_short() {
        assert_eq!(clock(65), "01:05");
        assert_eq!(clock(3_661), "1:01:01");
        assert_eq!(age(100, 130), "now");
        assert_eq!(age(0, 7_200), "2h ago");
        assert_eq!(file_size(5 * 1024 * 1024), "5 MB");
        assert_eq!(file_size(10), "1 KB");
    }
}
