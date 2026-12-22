//! Independent floating Quick Actions, Notification Center and Screen Recorder panels.
use std::time::{SystemTime, UNIX_EPOCH};

use norbanner_core::geom::Rect;
use norbanner_shell::quick_toggles::{ToggleKind, ToggleValue};

use crate::{
    actions::Action,
    icons,
    notifications::{NotificationAccess, NotificationItem, NotificationState},
    render::paint::TextStyle,
    screen_recorder::{RecorderSource, RecorderStatus},
    state::SystemState,
    ui::Ui,
};

/// Trigger and panel bounds in logical monitor coordinates.
pub fn regions(size: (f32, f32)) -> ((Rect, Rect), (Rect, Rect), (Rect, Rect)) {
    let (w, h) = (size.0.max(1.0), size.1.max(1.0));
    let margin = 14.0_f32.min(w * 0.04).min(h * 0.04).max(2.0);
    let panel_w = 380.0_f32.min((w - margin * 2.0).max(1.0));
    let gap = 10.0;
    let desired = [252.0_f32, 190.0_f32, 338.0_f32];
    let available = (h - margin * 2.0 - gap * 2.0).max(3.0);
    let scale = (available / desired.iter().sum::<f32>()).min(1.0);
    let heights = desired.map(|height| (height * scale).max(1.0));
    let group_h = heights.iter().sum::<f32>() + gap * 2.0;
    let top = ((h - group_h) * 0.5).max(margin);
    let x = (w - margin - panel_w).max(0.0);

    let notices = Rect::new(x, top, panel_w, heights[0]);
    let recorder = Rect::new(x, notices.bottom() + gap, panel_w, heights[1]);
    let quick = Rect::new(x, recorder.bottom() + gap, panel_w, heights[2]);

    // Invisible edge dwell zones: a pointer crossing the desktop does not
    // activate a panel unless it deliberately rests on this narrow strip.
    let edge_width = 4.0_f32.min(w);
    let zone_height = 76.0_f32.min(h);
    let zone_x = (w - edge_width - 12.0).max(0.0);
    let zone = |panel: Rect| {
        let y = (panel.center().1 - zone_height * 0.5).clamp(0.0, (h - zone_height).max(0.0));
        Rect::new(zone_x, y, edge_width, zone_height)
    };

    ((zone(quick), quick), (zone(notices), notices), (zone(recorder), recorder))
}

/// Number of notification rows fully available in a panel of this height.
#[must_use]
pub fn notification_visible_rows(panel_height: f32) -> usize {
    let content_height = (panel_height - 43.0 - 19.0 - 8.0).max(16.0);
    (((content_height + 6.0) / 68.0).floor() as usize).max(1)
}

/// Clips a floating panel during its reveal/hide animation and clips hit
/// regions too, so invisible controls cannot receive clicks.
fn draw_clipped_panel(
    ui: &mut Ui<'_, '_>,
    clip: Rect,
    draw: impl FnOnce(&mut Ui<'_, '_>),
) {
    if clip.w < 1.0 || clip.h < 1.0 {
        return;
    }
    ui.p.clip(clip);
    let first_hit = ui.hits.len();
    draw(ui);
    for hit in &mut ui.hits[first_hit..] {
        let rect = hit.rect;
        let left = rect.x.max(clip.x);
        let top = rect.y.max(clip.y);
        let right = rect.right().min(clip.right());
        let bottom = rect.bottom().min(clip.bottom());
        hit.rect = Rect::new(left, top, (right - left).max(0.0), (bottom - top).max(0.0));
    }
    ui.p.unclip();
}

fn draw_tile(
    ui: &mut Ui<'_, '_>,
    rect: Rect,
    glyph: char,
    title: &str,
    status: &str,
    active: bool,
    enabled: bool,
    action: Action,
) {
    let pal = *ui.pal;
    let t = *ui.t;
    let radius = 12.0;
    let background = if active { pal.primary.with_alpha(0.14) } else { pal.surface_container };
    ui.p.rect(rect, radius, background);
    ui.p.outline(rect, radius, 1.0, pal.outline_variant.fade(0.42));
    if enabled {
        let _ = ui.button(rect, radius, pal.primary, action);
    }
    let left = rect.x + 11.0;
    ui.p.icon(glyph, left, rect.y + rect.h * 0.5, 15.0, 0.0, if active { pal.primary } else { pal.on_surface_variant });
    let text_x = rect.x + 24.0;
    let text_width = (rect.w - 30.0).max(1.0);
    let font = if rect.h < 32.0 { t.font.small * 0.78 } else { t.font.small * 0.88 };
    ui.p.text(title, Rect::new(text_x, rect.y + 4.0, text_width, (rect.h * 0.48).max(11.0)), TextStyle::new(font).weight(650.0), pal.on_surface);
    ui.p.text(status, Rect::new(text_x, rect.y + rect.h * 0.52, text_width, (rect.h * 0.38).max(9.0)), TextStyle::new(font * 0.82), if status.starts_with("FAILED") { pal.error } else { pal.on_surface_variant });
}

fn draw_toggle(
    ui: &mut Ui<'_, '_>,
    rect: Rect,
    kind: ToggleKind,
    glyph: char,
    label: &str,
    state: &SystemState,
) {
    let view = state.quick_toggles.view(kind);
    let (status, active, enabled) = if view.busy {
        ("WORKING...", view.active(), false)
    } else if view.failed {
        ("FAILED - RETRY", view.active(), true)
    } else {
        match view.value {
            ToggleValue::State { on: true } => ("ON", true, true),
            ToggleValue::State { on: false } => ("OFF", false, true),
            ToggleValue::SettingsShortcut => ("OPEN SETTINGS", false, true),
            ToggleValue::Unavailable => ("UNAVAILABLE", false, false),
        }
    };
    draw_tile(ui, rect, glyph, label, status, active, enabled, Action::QuickToggle(kind));
}

fn draw_quick_panel(ui: &mut Ui<'_, '_>, rect: Rect, progress: f32, state: &SystemState) {
    let pal = *ui.pal;
    let t = *ui.t;
    let previous_opacity = ui.p.opacity;
    ui.p.opacity = previous_opacity * progress.clamp(0.0, 1.0);
    let radius = t.rounding.large_increased;
    let compact = rect.h < 250.0;
    ui.p.glow(rect, radius, pal.shadow.with_alpha(0.34), 24.0);
    ui.p.rect(rect, radius, pal.surface_container_high.fade(0.88));
    ui.p.outline(rect, radius, 1.0, pal.outline_variant.fade(0.48));

    let pad = 14.0;
    let inner_w = (rect.w - pad * 2.0).max(1.0);
    ui.p.text("Quick Actions", Rect::new(rect.x + pad, rect.y + 7.0, inner_w, 20.0), TextStyle::new(t.font.normal).weight(700.0), pal.on_surface);
    ui.p.rect(Rect::new(rect.x + pad, rect.y + 32.0, inner_w, 1.0), 0.5, pal.outline_variant.fade(0.38));

    let gap = 6.0;
    let half_w = (inner_w - gap) * 0.5;
    let section_gap = if compact { 3.0 } else { 6.0 };
    let keep_label_y = rect.y + 37.0;
    ui.p.text("KEEP AWAKE", Rect::new(rect.x + pad, keep_label_y, inner_w, 12.0), TextStyle::new(t.font.small * 0.86).weight(700.0), pal.on_surface_variant);
    let tile_h = if compact { 24.0 } else { 40.0 };
    let keep_y = keep_label_y + 14.0;
    draw_tile(ui, Rect::new(rect.x + pad, keep_y, half_w, tile_h), icons::BEDTIME, "Prevent sleep", if state.keep_awake_failed { "FAILED - RETRY" } else if state.keep_awake.prevent_sleep { "ON" } else { "OFF" }, state.keep_awake.prevent_sleep, true, Action::KeepAwakeSleep(!state.keep_awake.prevent_sleep));
    draw_tile(ui, Rect::new(rect.x + pad + half_w + gap, keep_y, half_w, tile_h), icons::BRIGHTNESS_HIGH, "Display on", if state.keep_awake_failed { "FAILED - RETRY" } else if state.keep_awake.keep_display_on { "ON" } else { "OFF" }, state.keep_awake.keep_display_on, true, Action::KeepAwakeDisplay(!state.keep_awake.keep_display_on));

    let quick_label_y = keep_y + tile_h + section_gap;
    ui.p.text("QUICK TOGGLES", Rect::new(rect.x + pad, quick_label_y, inner_w, 12.0), TextStyle::new(t.font.small * 0.86).weight(700.0), pal.on_surface_variant);
    let controls_y = quick_label_y + 14.0;
    let controls_h = if compact { 22.0 } else { 38.0 };
    let row_gap = if compact { 3.0 } else { 8.0 };
    let row_step = controls_h + row_gap;
    draw_toggle(ui, Rect::new(rect.x + pad, controls_y, half_w, controls_h), ToggleKind::Wifi, icons::NETWORK_WIFI_3_BAR, "Wi-Fi", state);
    draw_toggle(ui, Rect::new(rect.x + pad + half_w + gap, controls_y, half_w, controls_h), ToggleKind::Bluetooth, icons::BLUETOOTH, "Bluetooth", state);
    draw_toggle(ui, Rect::new(rect.x + pad, controls_y + row_step, half_w, controls_h), ToggleKind::Microphone, icons::MIC, "Microphone", state);
    draw_toggle(ui, Rect::new(rect.x + pad + half_w + gap, controls_y + row_step, half_w, controls_h), ToggleKind::Focus, icons::BEDTIME, "Focus", state);
    draw_toggle(ui, Rect::new(rect.x + pad, controls_y + row_step * 2.0, inner_w, controls_h), ToggleKind::WindowsSettings, icons::SETTINGS, "Windows Settings", state);
    ui.p.opacity = previous_opacity;
}

fn notification_age(created_unix_seconds: i64) -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs() as i64);
    let age = now.saturating_sub(created_unix_seconds).max(0) as u64;
    match age {
        0..=59 => "now".to_string(),
        60..=3599 => format!("{}m ago", age / 60),
        3600..=86399 => format!("{}h ago", age / 3600),
        _ => format!("{}d ago", age / 86400),
    }
}

fn draw_notification_item(
    ui: &mut Ui<'_, '_>,
    rect: Rect,
    item: &NotificationItem,
    interactive: bool,
) {
    let pal = *ui.pal;
    let t = *ui.t;
    ui.p.rect(rect, 8.0, pal.surface_container);
    ui.p.outline(rect, 8.0, 1.0, pal.outline_variant.fade(0.42));

    let pad = 8.0;
    let app_width = (rect.w - 48.0).max(1.0);
    ui.p.text(
        &item.application,
        Rect::new(rect.x + pad, rect.y + 5.0, app_width, 13.0),
        TextStyle::new(t.font.small * 0.8).weight(650.0),
        pal.on_surface_variant,
    );
    ui.p.text(
        &notification_age(item.created_unix_seconds),
        Rect::new(rect.right() - 42.0, rect.y + 5.0, 34.0, 13.0),
        TextStyle::new(t.font.small * 0.72),
        pal.outline,
    );
    ui.p.text(
        &item.title,
        Rect::new(rect.x + pad, rect.y + 20.0, (rect.w - 40.0).max(1.0), 16.0),
        TextStyle::new(t.font.small * 0.9).weight(700.0),
        pal.on_surface,
    );

    let close = Rect::new(rect.right() - 24.0, rect.y + 19.0, 17.0, 17.0);
    if interactive {
        let _ = ui.icon_button(close, icons::CLOSE, 10.0, 0.0, None, pal.on_surface_variant, Action::DismissNotification(item.id));
    }

    if !item.body.is_empty() {
        ui.p.text(
            &item.body,
            Rect::new(rect.x + pad, rect.y + 38.0, rect.w - pad * 2.0, (rect.h - 42.0).max(12.0)),
            TextStyle::new(t.font.small * 0.78).wrap(),
            pal.on_surface_variant,
        );
    }
}

fn draw_notifications_panel(
    ui: &mut Ui<'_, '_>,
    rect: Rect,
    progress: f32,
    state: &NotificationState,
) {
    let pal = *ui.pal;
    let t = *ui.t;
    let previous_opacity = ui.p.opacity;
    ui.p.opacity = previous_opacity * progress.clamp(0.0, 1.0);
    let radius = t.rounding.large_increased;
    let pad = 14.0;
    let inner_w = (rect.w - pad * 2.0).max(1.0);

    ui.p.glow(rect, radius, pal.shadow.with_alpha(0.34), 24.0);
    ui.p.rect(rect, radius, pal.surface_container_high.fade(0.88));
    ui.p.outline(rect, radius, 1.0, pal.outline_variant.fade(0.48));
    ui.p.text(
        "Notification Center",
        Rect::new(rect.x + pad, rect.y + 8.0, inner_w * 0.64, 23.0),
        TextStyle::new(t.font.normal).weight(700.0),
        pal.on_surface,
    );

    if state.access == NotificationAccess::Allowed {
        let clear = Rect::new(rect.right() - pad - 54.0, rect.y + 8.0, 54.0, 22.0);
        let refresh = Rect::new(clear.x - 58.0, rect.y + 8.0, 52.0, 22.0);
        let _ = ui.button(refresh, 6.0, pal.primary, Action::RefreshNotifications);
        ui.p.text("Refresh", Rect::new(refresh.x + 2.0, refresh.y + 4.0, refresh.w - 4.0, 14.0), TextStyle::new(t.font.small * 0.72), pal.on_surface);
        if !state.items.is_empty() {
            let _ = ui.button(clear, 6.0, pal.error, Action::ClearNotifications);
            ui.p.text("Clear", Rect::new(clear.x + 2.0, clear.y + 4.0, clear.w - 4.0, 14.0), TextStyle::new(t.font.small * 0.72), pal.on_surface);
        }
    }

    ui.p.rect(Rect::new(rect.x + pad, rect.y + 36.0, inner_w, 1.0), 0.5, pal.outline_variant.fade(0.38));
    let content_top = rect.y + 43.0;
    let footer_h = 19.0;
    let content = Rect::new(rect.x + pad, content_top, inner_w, (rect.bottom() - content_top - footer_h - 8.0).max(16.0));

    match state.access {
        NotificationAccess::Unspecified => {
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |duration| duration.as_secs() as i64);
            let samples = [
                NotificationItem {
                    id: 0,
                    application: "Norbanner".into(),
                    title: "Visual preview".into(),
                    body: "Your floating panels are using sample notification data.".into(),
                    created_unix_seconds: now,
                },
                NotificationItem {
                    id: 0,
                    application: "System".into(),
                    title: "Everything is up to date".into(),
                    body: "This is placeholder content for the visual review.".into(),
                    created_unix_seconds: now.saturating_sub(12 * 60),
                },
            ];
            ui.p.text(
                "PREVIEW · SAMPLE NOTIFICATIONS",
                Rect::new(content.x + 2.0, content.y, content.w - 4.0, 16.0),
                TextStyle::new(t.font.small * 0.72).weight(700.0),
                pal.on_surface_variant,
            );
            for (index, item) in samples.iter().enumerate() {
                let y = content.y + 22.0 + index as f32 * 62.0;
                draw_notification_item(ui, Rect::new(content.x, y, content.w, 54.0), item, false);
            }
            let request = Rect::new(content.x + 2.0, content.bottom() - 34.0, content.w - 4.0, 30.0);
            let _ = ui.button(request, 8.0, pal.primary, Action::RequestNotificationAccess);
            ui.p.text("Enable notification access", Rect::new(request.x + 8.0, request.y + 7.0, request.w - 16.0, 16.0), TextStyle::new(t.font.small * 0.82).weight(650.0), pal.on_surface);
        }
        NotificationAccess::Requesting => {
            ui.p.text("Waiting for Windows permission…", Rect::new(content.x + 2.0, content.y + 12.0, content.w - 4.0, 34.0), TextStyle::new(t.font.small).wrap(), pal.primary);
        }
        NotificationAccess::Denied => {
            ui.p.text("Notification access is disabled in Windows privacy settings.", Rect::new(content.x + 2.0, content.y + 8.0, content.w - 4.0, 54.0), TextStyle::new(t.font.small).wrap(), pal.on_surface_variant);
            let button = Rect::new(content.x + 2.0, content.y + 68.0, content.w - 4.0, 34.0);
            let _ = ui.button(button, 8.0, pal.primary, Action::OpenNotificationSettings);
            ui.p.text("Open Windows settings", Rect::new(button.x + 6.0, button.y + 9.0, button.w - 12.0, 16.0), TextStyle::new(t.font.small * 0.9).weight(650.0), pal.on_surface);
        }
        NotificationAccess::Unavailable => {
            ui.p.text(
                state.error.as_deref().unwrap_or("Windows notification access is unavailable."),
                Rect::new(content.x + 2.0, content.y + 8.0, content.w - 4.0, 70.0),
                TextStyle::new(t.font.small).wrap(),
                pal.error,
            );
            let button = Rect::new(content.x + 2.0, content.y + 82.0, content.w - 4.0, 32.0);
            let _ = ui.button(button, 8.0, pal.primary, Action::RequestNotificationAccess);
            ui.p.text(
                "Retry access",
                Rect::new(button.x + 6.0, button.y + 8.0, button.w - 12.0, 16.0),
                TextStyle::new(t.font.small * 0.9).weight(650.0),
                pal.on_surface,
            );
        }
        NotificationAccess::Allowed => {
            if state.items.is_empty() {
                let empty = if state.refreshing { "Loading notifications…" } else { "You're all caught up." };
                ui.p.text(empty, Rect::new(content.x + 2.0, content.y + 12.0, content.w - 4.0, 28.0), TextStyle::new(t.font.small), pal.on_surface_variant);
            } else {
                let row_h = 62.0;
                let row_gap = 6.0;
                let visible = notification_visible_rows(rect.h);
                let start = state.scroll.min(state.items.len().saturating_sub(visible));
                for (row, item) in state.items.iter().skip(start).take(visible).enumerate() {
                    let y = content.y + row as f32 * (row_h + row_gap);
                    draw_notification_item(
                        ui,
                        Rect::new(content.x, y, content.w, row_h),
                        item,
                        true,
                    );
                }
                ui.scroll(content, Action::NotificationScroll(1));
            }
            if let Some(error) = state.error.as_deref() {
                ui.p.text(error, Rect::new(content.x + 2.0, content.bottom() - 16.0, content.w - 4.0, 14.0), TextStyle::new(t.font.small * 0.72), pal.error);
            }
        }
    }

    ui.p.opacity = previous_opacity;
}

fn draw_recorder_panel(
    ui: &mut Ui<'_, '_>,
    rect: Rect,
    progress: f32,
    state: &crate::screen_recorder::RecorderSnapshot,
) {
    let pal = *ui.pal;
    let t = *ui.t;
    let previous_opacity = ui.p.opacity;
    ui.p.opacity = previous_opacity * progress.clamp(0.0, 1.0);
    let radius = t.rounding.large_increased;
    let pad = 14.0;
    let inner_w = (rect.w - pad * 2.0).max(1.0);

    ui.p.glow(rect, radius, pal.shadow.with_alpha(0.34), 24.0);
    ui.p.rect(rect, radius, pal.surface_container_high.fade(0.88));
    ui.p.outline(rect, radius, 1.0, pal.outline_variant.fade(0.48));
    ui.p.text("Screen Recorder", Rect::new(rect.x + pad, rect.y + 9.0, inner_w, 22.0), TextStyle::new(t.font.normal).weight(700.0), pal.on_surface);
    ui.p.rect(Rect::new(rect.x + pad, rect.y + 36.0, inner_w, 1.0), 0.5, pal.outline_variant.fade(0.38));

    let status_y = rect.y + 44.0;
    let elapsed = state.elapsed.as_secs();
    let time = format!("{:02}:{:02}", elapsed / 60, elapsed % 60);
    let (status_text, status_color) = match state.status {
        RecorderStatus::Idle => ("READY".to_string(), pal.on_surface_variant),
        RecorderStatus::Starting => ("STARTING CAPTURE…".to_string(), pal.primary),
        RecorderStatus::Recording => (format!("● REC  {time}"), pal.error),
        RecorderStatus::Paused => (format!("PAUSED  {time}"), pal.primary),
        RecorderStatus::Finalizing => ("FINALIZING MP4…".to_string(), pal.primary),
        RecorderStatus::Completed => (format!("SAVED  {time}"), pal.primary),
        RecorderStatus::Cancelled => ("CANCELLED".to_string(), pal.on_surface_variant),
        RecorderStatus::Failed => ("RECORDING FAILED".to_string(), pal.error),
    };
    ui.p.text(&status_text, Rect::new(rect.x + pad, status_y, inner_w, 18.0), TextStyle::new(t.font.small).weight(700.0), status_color);
    let button_y = rect.y + 75.0;
    let gap = 7.0;
    let button_w = ((inner_w - gap * 2.0) / 3.0).max(1.0);
    let button_h = 34.0;

    if matches!(
        state.status,
        RecorderStatus::Idle
            | RecorderStatus::Completed
            | RecorderStatus::Cancelled
            | RecorderStatus::Failed
    ) {
        for (index, (label, _source)) in [
            ("Screen", RecorderSource::Display),
            ("Window", RecorderSource::Window),
            ("Region", RecorderSource::Region),
        ].into_iter().enumerate() {
            let button = Rect::new(rect.x + pad + index as f32 * (button_w + gap), button_y, button_w, button_h);
            ui.p.rect(button, 8.0, pal.surface_container);
            ui.p.outline(button, 8.0, 1.0, pal.outline_variant.fade(0.38));
            let _ = ui.button(button, 8.0, pal.primary, Action::ScreenRecorderStart(_source));
            ui.p.text(label, Rect::new(button.x + 4.0, button.y + 9.0, button.w - 8.0, 16.0), TextStyle::new(t.font.small * 0.88).weight(650.0), pal.on_surface);
        }
    } else if state.status == RecorderStatus::Starting {
        let button = Rect::new(rect.x + pad, button_y, inner_w, button_h);
        ui.p.rect(button, 8.0, pal.surface_container);
        ui.p.outline(button, 8.0, 1.0, pal.outline_variant.fade(0.5));
        let _ = ui.button(button, 8.0, pal.error, Action::ScreenRecorderStop);
        ui.p.text("Cancel", Rect::new(button.x + 4.0, button.y + 9.0, button.w - 8.0, 16.0), TextStyle::new(t.font.small * 0.9).weight(650.0), pal.on_surface);
    } else if matches!(state.status, RecorderStatus::Recording | RecorderStatus::Paused) {
        let controls = if state.status == RecorderStatus::Recording {
            [("Pause", Action::ScreenRecorderPause), ("Stop", Action::ScreenRecorderStop)]
        } else {
            [("Resume", Action::ScreenRecorderResume), ("Stop", Action::ScreenRecorderStop)]
        };
        let control_w = ((inner_w - gap) / 2.0).max(1.0);
        for (index, (label, _action)) in controls.into_iter().enumerate() {
            let button = Rect::new(rect.x + pad + index as f32 * (control_w + gap), button_y, control_w, button_h);
            ui.p.rect(button, 8.0, pal.surface_container);
            ui.p.outline(button, 8.0, 1.0, pal.outline_variant.fade(0.5));
            let _ = ui.button(button, 8.0, pal.primary, _action);
            ui.p.text(label, Rect::new(button.x + 4.0, button.y + 9.0, button.w - 8.0, 16.0), TextStyle::new(t.font.small * 0.9).weight(650.0), pal.on_surface);
        }
    }

    let detail_y = rect.y + 119.0;
    if let Some(error) = state.error.as_deref() {
        ui.p.text(error, Rect::new(rect.x + pad, detail_y, inner_w, (rect.bottom() - detail_y - 8.0).max(16.0)), TextStyle::new(t.font.small * 0.82).wrap(), pal.error);
    } else if let Some(output) = state.output.as_ref() {
        let name = output.file_name().map_or_else(
            || output.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        );
        if state.status == RecorderStatus::Completed {
            let open = Rect::new(rect.right() - pad - 48.0, detail_y, 48.0, 23.0);
            let file_name = Rect::new(rect.x + pad, detail_y, (inner_w - 56.0).max(1.0), 28.0);
            ui.p.text(&name, file_name, TextStyle::new(t.font.small * 0.78).wrap(), pal.on_surface_variant);
            let _ = ui.button(open, 7.0, pal.primary, Action::OpenPath(output.clone()));
            ui.p.text(
                "Open",
                Rect::new(open.x + 3.0, open.y + 4.0, open.w - 6.0, 15.0),
                TextStyle::new(t.font.small * 0.76).weight(650.0),
                pal.on_surface,
            );
        } else {
            ui.p.text(
                &name,
                Rect::new(rect.x + pad, detail_y, inner_w, 30.0),
                TextStyle::new(t.font.small * 0.82).wrap(),
                pal.on_surface_variant,
            );
        }
    } else {
        ui.p.text("MP4 · H.264 · 30 FPS", Rect::new(rect.x + pad, detail_y, inner_w, 20.0), TextStyle::new(t.font.small * 0.82), pal.on_surface_variant);
    }
    ui.p.opacity = previous_opacity;
}

/// Draws all three triggers and their independent floating panels.
pub fn draw(
    ui: &mut Ui<'_, '_>,
    quick_progress: f32,
    notice_progress: f32,
    recorder_progress: f32,
    size: (f32, f32),
    state: &SystemState,
    clips: (Rect, Rect, Rect),
) {
    let ((_, quick_panel), (_, notice_panel), (_, recorder_panel)) = regions(size);
    if quick_progress > 0.001 {
        let shifted = Rect::new(
            quick_panel.x + quick_panel.w * (1.0 - quick_progress.clamp(0.0, 1.0)),
            quick_panel.y,
            quick_panel.w,
            quick_panel.h,
        );
        draw_clipped_panel(ui, clips.0, |ui| draw_quick_panel(ui, shifted, quick_progress, state));
    }
    if notice_progress > 0.001 {
        let shifted = Rect::new(
            notice_panel.x + notice_panel.w * (1.0 - notice_progress.clamp(0.0, 1.0)),
            notice_panel.y,
            notice_panel.w,
            notice_panel.h,
        );
        draw_clipped_panel(ui, clips.1, |ui| {
            draw_notifications_panel(ui, shifted, notice_progress, &state.notifications)
        });
    }
    if recorder_progress > 0.001 {
        let shifted = Rect::new(
            recorder_panel.x + recorder_panel.w * (1.0 - recorder_progress.clamp(0.0, 1.0)),
            recorder_panel.y,
            recorder_panel.w,
            recorder_panel.h,
        );
        draw_clipped_panel(ui, clips.2, |ui| {
            draw_recorder_panel(ui, shifted, recorder_progress, &state.recorder)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panels_fit_the_monitor_and_use_invisible_edge_zones() {
        for size in [(1920.0, 1080.0), (1280.0, 540.0), (360.0, 240.0)] {
            let ((quick_trigger, quick), (notice_trigger, notices), (record_trigger, recorder)) =
                regions(size);
            for rect in [quick_trigger, quick, notice_trigger, notices, record_trigger, recorder] {
                assert!(rect.x >= 0.0 && rect.y >= 0.0, "out of bounds: {rect:?} on {size:?}");
                assert!(rect.right() <= size.0 + 0.01 && rect.bottom() <= size.1 + 0.01,
                    "out of bounds: {rect:?} on {size:?}");
            }
            assert!((notice_trigger.x - (size.0 - 16.0)).abs() < 0.01, "notification trigger must be a narrow edge zone");
            assert!((record_trigger.x - (size.0 - 16.0)).abs() < 0.01, "recorder trigger must be a narrow edge zone");
            assert!((quick_trigger.x - (size.0 - 16.0)).abs() < 0.01, "quick trigger must be a narrow edge zone");
            assert!(notice_trigger.w <= 4.0 && record_trigger.w <= 4.0 && quick_trigger.w <= 4.0,
                "edge zones must remain unobtrusive");
            assert!(notices.bottom() < recorder.y && recorder.bottom() < quick.y,
                "panels must be stacked Notification, Recorder, Quick Actions");
            assert!((quick.x - recorder.x).abs() < 0.01 && (recorder.x - notices.x).abs() < 0.01,
                "all panels must share one right-aligned column");
        }
    }

    #[test]
    fn notification_visible_rows_never_returns_zero() {
        assert_eq!(notification_visible_rows(0.0), 1);
        assert!(notification_visible_rows(300.0) >= 2);
    }
}
