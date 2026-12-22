//! Independent floating Quick Actions, Notification Center and Screen Recorder panels.
use std::time::{SystemTime, UNIX_EPOCH};

use norbanner_core::geom::Rect;
use norbanner_shell::quick_toggles::{ToggleKind, ToggleValue};

use crate::{
    actions::Action,
    notifications::{NotificationAccess, NotificationItem, NotificationState},
    render::paint::TextStyle,
    screen_recorder::{RecorderSource, RecorderStatus},
    state::SystemState,
    ui::Ui,
};

/// Trigger and panel bounds in logical monitor coordinates.
pub fn regions(size: (f32, f32)) -> ((Rect, Rect), (Rect, Rect), (Rect, Rect)) {
    let (w, h) = (size.0.max(1.0), size.1.max(1.0));
    let margin = 18.0_f32.min((w * 0.05).max(1.0)).min((h * 0.05).max(1.0));
    let content_w = (w - margin * 2.0).max(1.0);
    let panel_w = 360.0_f32.min(content_w);
    let panel_x = (w - margin - panel_w).max(0.0);
    let trigger_w = 42.0_f32.min(content_w);
    let trigger_h = 34.0_f32.min((h - margin * 2.0).max(1.0));
    let trigger_x = (w - margin - trigger_w).max(0.0);

    // One coherent right-side stack: alerts, recorder, then quick actions.
    // The recorder trigger sits between the notification and recorder surfaces;
    // Quick Actions keeps its trigger at the bottom edge.
    let gap = 8.0_f32;
    let usable_h = (h - margin * 2.0 - trigger_h * 3.0 - gap * 5.0).max(1.0);
    let desired = [300.0_f32, 230.0_f32, 360.0_f32];
    let scale = (usable_h / desired.iter().sum::<f32>()).min(1.0);
    let notice_h = (desired[0] * scale).max(1.0);
    let recorder_h = (desired[1] * scale).max(1.0);
    let quick_h = (desired[2] * scale).max(1.0);

    let notice_trigger = Rect::new(trigger_x, margin, trigger_w, trigger_h);
    let notice_panel = Rect::new(panel_x, notice_trigger.bottom() + gap, panel_w, notice_h);
    let recorder_trigger = Rect::new(
        trigger_x,
        notice_panel.bottom() + gap,
        trigger_w,
        trigger_h,
    );
    let recorder_panel = Rect::new(
        panel_x,
        recorder_trigger.bottom() + gap,
        panel_w,
        recorder_h,
    );
    let quick_panel = Rect::new(
        panel_x,
        recorder_panel.bottom() + gap,
        panel_w,
        quick_h,
    );
    let quick_trigger = Rect::new(
        trigger_x,
        (quick_panel.bottom() + gap).min((h - margin - trigger_h).max(margin)),
        trigger_w,
        trigger_h,
    );

    (
        (quick_trigger, quick_panel),
        (notice_trigger, notice_panel),
        (recorder_trigger, recorder_panel),
    )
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
    ui.p.icon(glyph, left, rect.y + rect.h * 0.5, 15.0, 1.0, if active { pal.primary } else { pal.on_surface_variant });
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
    let (status, active, _enabled) = if view.busy {
        ("WORKING", view.active(), false)
    } else if view.failed {
        ("FAILED · RETRY", view.active(), true)
    } else {
        match view.value {
            ToggleValue::State { on } => (if on { "ON" } else { "OFF" }, on, true),
            ToggleValue::SettingsShortcut => ("OPEN SETTINGS", false, true),
            ToggleValue::Unavailable => ("UNAVAILABLE", false, false),
        }
    };
    draw_tile(ui, rect, glyph, label, status, active, false, Action::QuickToggle(kind));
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
    draw_tile(ui, Rect::new(rect.x + pad, keep_y, half_w, tile_h), 'Z', "Prevent sleep", if state.keep_awake_failed { "FAILED · RETRY" } else if state.keep_awake.prevent_sleep { "ON" } else { "OFF" }, state.keep_awake.prevent_sleep, false, Action::KeepAwakeSleep(!state.keep_awake.prevent_sleep));
    draw_tile(ui, Rect::new(rect.x + pad + half_w + gap, keep_y, half_w, tile_h), 'D', "Display on", if state.keep_awake_failed { "FAILED · RETRY" } else if state.keep_awake.keep_display_on { "ON" } else { "OFF" }, state.keep_awake.keep_display_on, false, Action::KeepAwakeDisplay(!state.keep_awake.keep_display_on));

    let quick_label_y = keep_y + tile_h + section_gap;
    ui.p.text("QUICK TOGGLES", Rect::new(rect.x + pad, quick_label_y, inner_w, 12.0), TextStyle::new(t.font.small * 0.86).weight(700.0), pal.on_surface_variant);
    let controls_y = quick_label_y + 14.0;
    let controls_h = if compact { 22.0 } else { 38.0 };
    let row_gap = if compact { 3.0 } else { 8.0 };
    let row_step = controls_h + row_gap;
    draw_toggle(ui, Rect::new(rect.x + pad, controls_y, half_w, controls_h), ToggleKind::Wifi, 'W', "Wi-Fi", state);
    draw_toggle(ui, Rect::new(rect.x + pad + half_w + gap, controls_y, half_w, controls_h), ToggleKind::Bluetooth, 'B', "Bluetooth", state);
    draw_toggle(ui, Rect::new(rect.x + pad, controls_y + row_step, half_w, controls_h), ToggleKind::Microphone, 'M', "Microphone", state);
    draw_toggle(ui, Rect::new(rect.x + pad + half_w + gap, controls_y + row_step, half_w, controls_h), ToggleKind::Focus, 'F', "Focus", state);
    draw_toggle(ui, Rect::new(rect.x + pad, controls_y + row_step * 2.0, inner_w, controls_h), ToggleKind::WindowsSettings, 'S', "Windows Settings", state);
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
        let _ = ui.icon_button(close, '×', 10.0, 1.0, None, pal.on_surface_variant, Action::DismissNotification(item.id));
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

    ui.p.glow(rect, radius, pal.shadow.with_alpha(0.28), 18.0);
    ui.p.rect(rect, radius, pal.surface_container_high.fade(0.97));
    ui.p.outline(rect, radius, 1.0, pal.outline_variant.fade(0.72));
    ui.p.text(
        "Notification Center",
        Rect::new(rect.x + pad, rect.y + 8.0, inner_w * 0.52, 23.0),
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

    ui.p.rect(Rect::new(rect.x + pad, rect.y + 36.0, inner_w, 1.0), 0.5, pal.outline_variant.fade(0.5));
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
                let y = content.y + 22.0 + index as f32 * 72.0;
                draw_notification_item(ui, Rect::new(content.x, y, content.w, 66.0), item, false);
            }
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
                ui.scroll(content, Action::NotificationScroll(1));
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

    ui.p.glow(rect, radius, pal.shadow.with_alpha(0.28), 18.0);
    ui.p.rect(rect, radius, pal.surface_container_high.fade(0.97));
    ui.p.outline(rect, radius, 1.0, pal.outline_variant.fade(0.72));
    ui.p.text("Screen Recorder", Rect::new(rect.x + pad, rect.y + 9.0, inner_w, 22.0), TextStyle::new(t.font.normal).weight(700.0), pal.on_surface);
    ui.p.rect(Rect::new(rect.x + pad, rect.y + 36.0, inner_w, 1.0), 0.5, pal.outline_variant.fade(0.5));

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
            ui.p.outline(button, 8.0, 1.0, pal.outline_variant.fade(0.5));
            ui.p.text(label, Rect::new(button.x + 4.0, button.y + 9.0, button.w - 8.0, 16.0), TextStyle::new(t.font.small * 0.88).weight(650.0), pal.on_surface);
        }
    } else if state.status == RecorderStatus::Starting {
        let button = Rect::new(rect.x + pad, button_y, inner_w, button_h);
        ui.p.rect(button, 8.0, pal.surface_container);
        ui.p.outline(button, 8.0, 1.0, pal.outline_variant.fade(0.5));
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
    let ((quick_trigger, quick_panel), (notice_trigger, notice_panel), (recorder_trigger, recorder_panel)) = regions(size);
    let pal = *ui.pal;
    let t = *ui.t;
    let radius = t.rounding.large_increased;
    let subtitle = TextStyle::new(t.font.small);
    let trigger = |ui: &mut Ui<'_, '_>, rect: Rect, glyph: char, label: &str, label_left: bool| {
        ui.p.rect(rect, radius, pal.surface_container_high.fade(0.86));
        ui.p.outline(rect, radius, 1.0, pal.outline_variant.fade(0.42));
        if ui.hovered(rect) {
            ui.p.rect(rect, radius, pal.primary.with_alpha(0.12));
        }
        let (x, y) = rect.center();
        ui.p.icon(glyph, x, y, t.icon.medium, 1.0, pal.on_surface);
        let preferred_x = if label_left { rect.x - 66.0 } else { rect.x + rect.w + 6.0 };
        let label_x = preferred_x.clamp(0.0, (size.0 - 60.0).max(0.0));
        ui.p.text(label, Rect::new(label_x, rect.y + 8.0, 60.0, 18.0), subtitle, pal.on_surface_variant);
    };
    trigger(ui, quick_trigger, 'Q', "Quick", true);
    trigger(ui, notice_trigger, 'A', "Alerts", true);
    trigger(ui, recorder_trigger, 'R', "Record", true);

    if quick_progress > 0.001 {
        draw_clipped_panel(ui, clips.0, |ui| draw_quick_panel(ui, quick_panel, quick_progress, state));
    }
    if notice_progress > 0.001 {
        draw_clipped_panel(ui, clips.1, |ui| {
            draw_notifications_panel(ui, notice_panel, notice_progress, &state.notifications)
        });
    }
    if recorder_progress > 0.001 {
        draw_clipped_panel(ui, clips.2, |ui| {
            draw_recorder_panel(ui, recorder_panel, recorder_progress, &state.recorder)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_floating_regions_fit_the_monitor_and_triggers_stay_exposed() {
        for size in [(1920.0, 1080.0), (1280.0, 540.0), (360.0, 240.0)] {
            let ((quick_trigger, quick), (notice_trigger, notices), (record_trigger, recorder)) =
                regions(size);
            for rect in [quick_trigger, quick, notice_trigger, notices, record_trigger, recorder] {
                assert!(rect.x >= 0.0 && rect.y >= 0.0, "out of bounds: {rect:?} on {size:?}");
                assert!(rect.right() <= size.0 + 0.01 && rect.bottom() <= size.1 + 0.01,
                    "out of bounds: {rect:?} on {size:?}");
            }
            assert!(notices.y >= notice_trigger.bottom(), "Notification Center covers its trigger");
            assert!(recorder.y >= record_trigger.bottom(), "Recorder covers its trigger");
            assert!(quick.bottom() <= quick_trigger.y, "Quick Actions covers its trigger");
            assert!(notices.bottom() <= record_trigger.y, "Notification Center overlaps recorder trigger");
            assert!(recorder.bottom() <= quick.y, "Recorder must sit above Quick Actions");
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
