//! Independent floating Quick Actions, Notification Center and Screen Recorder panels.
use std::time::{SystemTime, UNIX_EPOCH};

use norbanner_core::geom::Rect;
use norbanner_shell::quick_toggles::{ToggleKind, ToggleValue};
use norbanner_theme::{Color, Palette};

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
pub fn regions(
    size: (f32, f32),
    inner: Rect,
    config: &norbanner_config::ControlCenter,
) -> ((Rect, Rect), (Rect, Rect), (Rect, Rect)) {
    let (w, h) = (size.0.max(1.0), size.1.max(1.0));
    let inner_x = inner.x.clamp(0.0, w);
    let inner_y = inner.y.clamp(0.0, h);
    let inner = Rect::new(
        inner_x,
        inner_y,
        inner.w.max(0.0).min((w - inner_x).max(0.0)),
        inner.h.max(0.0).min((h - inner_y).max(0.0)),
    );
    let corner = config.corner.as_str();
    let left = corner.ends_with("Left");
    let top = corner.starts_with("top");
    let panel_w = 420.0_f32.min(inner.w.max(1.0));
    let panel_h = 390.0_f32.min(inner.h.max(1.0));
    let offset_x = config.offset_x.max(0.0);
    let offset_y = config.offset_y.max(0.0);
    let x = if left {
        (inner.x + offset_x).min((inner.right() - panel_w).max(inner.x))
    } else {
        (inner.right() - panel_w - offset_x).max(inner.x)
    };
    let y = if top {
        (inner.y + offset_y).min((inner.bottom() - panel_h).max(inner.y))
    } else {
        (inner.bottom() - panel_h - offset_y).max(inner.y)
    };
    let control = Rect::new(x, y, panel_w, panel_h);

    // The pointer trigger is on the physical monitor edge, while the surface
    // itself snaps to the existing Norbanner frame's inner boundary.
    let edge_w = 5.0_f32.min(w);
    let edge_h = 64.0_f32.min(h);
    let control_trigger = Rect::new(
        if left { 0.0 } else { (w - edge_w).max(0.0) },
        if top { 0.0 } else { (h - edge_h).max(0.0) },
        edge_w,
        edge_h,
    );

    // Notifications use the opposite vertical corner and the same frame edge.
    let notice_w = 380.0_f32.min(inner.w.max(1.0));
    let notice_h = 260.0_f32.min(inner.h.max(1.0));
    let notice_x = if left {
        inner.x
    } else {
        inner.right() - notice_w
    };
    let notice_top = !top;
    let notice_y = if notice_top {
        inner.y
    } else {
        inner.bottom() - notice_h
    };
    let notices = Rect::new(notice_x, notice_y, notice_w, notice_h);
    let notice_trigger = Rect::new(
        if left { 0.0 } else { (w - edge_w).max(0.0) },
        if notice_top {
            0.0
        } else {
            (h - edge_h).max(0.0)
        },
        edge_w,
        edge_h,
    );

    // Recorder is rendered inside Control Center; keep this legacy tuple stable.
    (
        (control_trigger, control),
        (notice_trigger, notices),
        (control_trigger, control),
    )
}

/// Number of notification rows fully available in a panel of this height.
#[must_use]
pub fn notification_visible_rows(panel_height: f32) -> usize {
    let content_height = (panel_height - 43.0 - 19.0 - 8.0).max(16.0);
    (((content_height + 8.0) / 74.0).floor() as usize).max(1)
}

/// Clips a floating panel during its reveal/hide animation and clips hit
/// regions too, so invisible controls cannot receive clicks.
fn draw_clipped_panel(ui: &mut Ui<'_, '_>, clip: Rect, draw: impl FnOnce(&mut Ui<'_, '_>)) {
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

#[allow(clippy::too_many_arguments)]
fn draw_tile(
    ui: &mut Ui<'_, '_>,
    palette: &Palette,
    rect: Rect,
    glyph: char,
    title: &str,
    status: &str,
    active: bool,
    enabled: bool,
    action: Action,
) {
    let t = *ui.t;
    let radius = 11.0;
    let background = if active {
        palette.primary.with_alpha(0.16)
    } else {
        palette.surface_container
    };
    ui.p.rect(rect, radius, background);
    ui.p.outline(
        rect,
        radius,
        1.0,
        if active {
            palette.primary.with_alpha(0.42)
        } else {
            palette.outline_variant.fade(0.30)
        },
    );
    if enabled {
        let _ = ui.button(rect, radius, palette.primary, action);
    }

    let icon_x = rect.x + 15.0;
    let center_y = rect.y + rect.h * 0.5;
    ui.p.icon(
        glyph,
        icon_x,
        center_y,
        16.0,
        0.0,
        if active { palette.primary } else { palette.on_surface_variant },
    );

    let text_x = rect.x + 31.0;
    let text_width = (rect.w - 40.0).max(1.0);
    ui.p.text(
        title,
        Rect::new(text_x, rect.y + 7.0, text_width, 17.0),
        TextStyle::new(t.font.small * 0.88).weight(650.0),
        palette.on_surface,
    );
    ui.p.text(
        status,
        Rect::new(text_x, rect.y + 27.0, text_width, 12.0),
        TextStyle::new(t.font.small * 0.72).weight(500.0),
        if status == "RETRY" || status.starts_with("FAILED") {
            palette.error
        } else {
            palette.on_surface_variant
        },
    );
}

fn draw_action_button(
    ui: &mut Ui<'_, '_>,
    palette: &Palette,
    rect: Rect,
    label: &str,
    action: Action,
    accent: Color,
) {
    let t = *ui.t;
    let radius = 10.0;
    let base = palette.surface_container;
    ui.p.rect(rect, radius, base);
    ui.p.outline(rect, radius, 1.0, palette.outline_variant.fade(0.30));
    let _ = ui.button(rect, radius, accent, action);
    ui.p.text(
        label,
        Rect::new(rect.x + 6.0, rect.y + 2.0, (rect.w - 12.0).max(1.0), rect.h - 4.0),
        TextStyle::new(t.font.small * 0.82).weight(650.0).center(),
        palette.on_surface,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_quick_toggle(
    ui: &mut Ui<'_, '_>,
    palette: &Palette,
    rect: Rect,
    glyph: char,
    label: &str,
    active: bool,
    enabled: bool,
    action: Action,
) {
    let t = *ui.t;
    let radius = 13.0;
    let fill = if active {
        palette.primary.with_alpha(0.16)
    } else {
        palette.surface_container
    };
    ui.p.rect(rect, radius, fill);
    ui.p.outline(
        rect,
        radius,
        1.0,
        if active {
            palette.primary.with_alpha(0.42)
        } else {
            palette.outline_variant.fade(0.30)
        },
    );
    if enabled {
        let _ = ui.button(rect, radius, palette.primary, action);
    }
    ui.p.icon(
        glyph,
        rect.x + rect.w * 0.5,
        rect.y + 17.0,
        18.0,
        0.0,
        if active { palette.primary } else { palette.on_surface_variant },
    );
    ui.p.text(
        label,
        Rect::new(rect.x + 3.0, rect.y + 32.0, rect.w - 6.0, 13.0),
        TextStyle::new(t.font.small * 0.68).weight(600.0).center(),
        palette.on_surface_variant,
    );
}

fn draw_corner_surface(
    ui: &mut Ui<'_, '_>,
    rect: Rect,
    radius: f32,
    surface: Color,
    outline: Color,
    corner: &str,
) {
    ui.p.rect(rect, radius, surface);
    if corner.ends_with("Right") {
        ui.p.rect(
            Rect::new(rect.right() - radius, rect.y, radius, rect.h),
            0.0,
            surface,
        );
    } else {
        ui.p.rect(Rect::new(rect.x, rect.y, radius, rect.h), 0.0, surface);
    }
    if corner.starts_with("top") {
        ui.p.rect(Rect::new(rect.x, rect.y, rect.w, radius), 0.0, surface);
    } else {
        ui.p.rect(
            Rect::new(rect.x, rect.bottom() - radius, rect.w, radius),
            0.0,
            surface,
        );
    }
    ui.p.outline(rect, radius, 1.0, outline);
    // Hide the seam exactly where the surface joins the frame's SDF shape.
    let seam = 1.5;
    if corner.ends_with("Right") {
        ui.p.rect(
            Rect::new(rect.right() - seam, rect.y, seam, rect.h),
            0.0,
            surface,
        );
    } else {
        ui.p.rect(Rect::new(rect.x, rect.y, seam, rect.h), 0.0, surface);
    }
    if corner.starts_with("top") {
        ui.p.rect(Rect::new(rect.x, rect.y, rect.w, seam), 0.0, surface);
    } else {
        ui.p.rect(
            Rect::new(rect.x, rect.bottom() - seam, rect.w, seam),
            0.0,
            surface,
        );
    }
}

fn palette_for_style(base: &Palette, style: &str) -> Palette {
    let mut palette = *base;
    match style {
        "glassLight" => {
            palette.surface_container_high = Color::rgba(0.91, 0.95, 0.98, 0.72);
            palette.surface_container = Color::rgba(0.97, 0.98, 1.0, 0.68);
            palette.on_surface = Color::rgba(0.10, 0.13, 0.17, 1.0);
            palette.on_surface_variant = Color::rgba(0.27, 0.32, 0.38, 1.0);
            palette.outline_variant = Color::rgba(0.35, 0.42, 0.50, 0.55);
        }
        "white" => {
            palette.surface_container_high = Color::rgba(0.98, 0.99, 1.0, 0.96);
            palette.surface_container = Color::rgba(0.91, 0.93, 0.96, 0.96);
            palette.on_surface = Color::rgba(0.08, 0.10, 0.13, 1.0);
            palette.on_surface_variant = Color::rgba(0.27, 0.30, 0.34, 1.0);
            palette.outline_variant = Color::rgba(0.45, 0.49, 0.54, 0.48);
        }
        "glassDark" => {
            palette.surface_container_high = Color::rgba(0.075, 0.085, 0.11, 0.82);
            palette.surface_container = Color::rgba(0.13, 0.15, 0.18, 0.82);
            palette.on_surface = Color::rgba(0.94, 0.96, 0.99, 1.0);
            palette.on_surface_variant = Color::rgba(0.70, 0.74, 0.80, 1.0);
            palette.outline_variant = Color::rgba(0.70, 0.76, 0.84, 0.34);
        }
        "neon" => {
            palette.surface_container_high = Color::rgba(0.025, 0.035, 0.075, 0.90);
            palette.surface_container = Color::rgba(0.07, 0.09, 0.16, 0.92);
            palette.on_surface = Color::rgba(0.92, 0.97, 1.0, 1.0);
            palette.on_surface_variant = Color::rgba(0.62, 0.78, 0.92, 1.0);
            palette.outline_variant = Color::rgba(0.22, 0.72, 1.0, 0.62);
        }
        _ => {
            palette.surface_container_high = Color::rgba(0.045, 0.055, 0.075, 0.76);
            palette.surface_container = Color::rgba(0.11, 0.13, 0.16, 0.78);
            palette.on_surface = Color::rgba(0.94, 0.96, 0.99, 1.0);
            palette.on_surface_variant = Color::rgba(0.69, 0.74, 0.82, 1.0);
            palette.outline_variant = Color::rgba(0.65, 0.72, 0.82, 0.40);
        }
    }
    palette
}

fn draw_control_center(
    ui: &mut Ui<'_, '_>,
    rect: Rect,
    progress: f32,
    state: &SystemState,
    style: &str,
    corner: &str,
) {
    let pal = palette_for_style(ui.pal, style);
    let t = *ui.t;
    let previous_opacity = ui.p.opacity;
    ui.p.opacity = previous_opacity * progress.clamp(0.0, 1.0);
    let radius = t.rounding.large_increased.max(18.0);
    let pad = 18.0;
    let inner_w = (rect.w - pad * 2.0).max(1.0);
    if style == "neon" {
        ui.p.glow(rect, radius, pal.primary.with_alpha(0.24), 18.0);
    }
    draw_corner_surface(
        ui,
        rect,
        radius,
        pal.surface_container_high,
        pal.outline_variant.fade(0.70),
        corner,
    );

    let header_y = rect.y + 12.0;
    ui.p.icon(
        icons::SETTINGS,
        rect.x + pad + 9.0,
        header_y + 11.0,
        18.0,
        0.0,
        pal.primary,
    );
    ui.p.text(
        "Control Center",
        Rect::new(rect.x + pad + 28.0, header_y, inner_w - 30.0, 24.0),
        TextStyle::new(t.font.normal * 1.02).weight(750.0),
        pal.on_surface,
    );
    ui.p.rect(
        Rect::new(rect.x + pad, rect.y + 43.0, inner_w, 1.0),
        0.5,
        pal.outline_variant.fade(0.34),
    );

    // Keep Awake: a single coherent row with two quiet, accessible toggles.
    let section_y = rect.y + 54.0;
    ui.p.text(
        "KEEP AWAKE",
        Rect::new(rect.x + pad, section_y, inner_w, 14.0),
        TextStyle::new(t.font.small * 0.78).weight(750.0),
        pal.on_surface_variant,
    );
    let keep_y = section_y + 18.0;
    let gap = 8.0;
    let half = (inner_w - gap) * 0.5;
    draw_tile(
        ui,
        &pal,
        Rect::new(rect.x + pad, keep_y, half, 48.0),
        icons::BEDTIME,
        "Prevent sleep",
        if state.keep_awake_failed {
            "RETRY"
        } else if state.keep_awake.prevent_sleep {
            "ON"
        } else {
            "OFF"
        },
        state.keep_awake.prevent_sleep,
        true,
        Action::KeepAwakeSleep(!state.keep_awake.prevent_sleep),
    );
    draw_tile(
        ui,
        &pal,
        Rect::new(rect.x + pad + half + gap, keep_y, half, 48.0),
        icons::BRIGHTNESS_HIGH,
        "Display on",
        if state.keep_awake_failed {
            "RETRY"
        } else if state.keep_awake.keep_display_on {
            "ON"
        } else {
            "OFF"
        },
        state.keep_awake.keep_display_on,
        true,
        Action::KeepAwakeDisplay(!state.keep_awake.keep_display_on),
    );

    // Recorder is a section of this same surface, not a separate floating window.
    let recorder_y = keep_y + 62.0;
    ui.p.text(
        "SCREEN RECORDER",
        Rect::new(rect.x + pad, recorder_y, inner_w, 14.0),
        TextStyle::new(t.font.small * 0.78).weight(750.0),
        pal.on_surface_variant,
    );
    let elapsed = state.recorder.elapsed.as_secs();
    let time = format!("{:02}:{:02}", elapsed / 60, elapsed % 60);
    let (status, status_color) = match state.recorder.status {
        RecorderStatus::Idle => ("Ready".to_string(), pal.on_surface_variant),
        RecorderStatus::Starting => ("Starting capture…".to_string(), pal.primary),
        RecorderStatus::Recording => (format!("Recording · {time}"), pal.error),
        RecorderStatus::Paused => (format!("Paused · {time}"), pal.primary),
        RecorderStatus::Finalizing => ("Saving recording…".to_string(), pal.primary),
        RecorderStatus::Completed => ("Recording saved".to_string(), pal.primary),
        RecorderStatus::Cancelled => ("Ready".to_string(), pal.on_surface_variant),
        RecorderStatus::Failed => ("Recording failed".to_string(), pal.error),
    };
    let status_y = recorder_y + 19.0;
    ui.p.text(
        &status,
        Rect::new(rect.x + pad, status_y, inner_w, 18.0),
        TextStyle::new(t.font.small * 0.88).weight(650.0),
        status_color,
    );
    let controls_y = status_y + 24.0;
    let button_gap = 7.0;
    if matches!(
        state.recorder.status,
        RecorderStatus::Idle
            | RecorderStatus::Completed
            | RecorderStatus::Cancelled
            | RecorderStatus::Failed
    ) {
        let button_w = ((inner_w - button_gap * 2.0) / 3.0).max(1.0);
        for (index, (label, source)) in [
            ("Screen", RecorderSource::Display),
            ("Window", RecorderSource::Window),
            ("Region", RecorderSource::Region),
        ]
        .into_iter()
        .enumerate()
        {
            let button = Rect::new(
                rect.x + pad + index as f32 * (button_w + button_gap),
                controls_y,
                button_w,
                34.0,
            );
            draw_action_button(
                ui,
                &pal,
                button,
                label,
                Action::ScreenRecorderStart(source),
                pal.primary,
            );
        }
    } else {
        let (left_label, left_action) = if state.recorder.status == RecorderStatus::Recording {
            ("Pause", Action::ScreenRecorderPause)
        } else if state.recorder.status == RecorderStatus::Paused {
            ("Resume", Action::ScreenRecorderResume)
        } else {
            ("Cancel", Action::ScreenRecorderStop)
        };
        let button_w = (inner_w - button_gap) * 0.5;
        for (index, (label, action)) in [
            (left_label, left_action),
            ("Stop", Action::ScreenRecorderStop),
        ]
        .into_iter()
        .enumerate()
        {
            let button = Rect::new(
                rect.x + pad + index as f32 * (button_w + button_gap),
                controls_y,
                button_w,
                34.0,
            );
            let accent = if index == 1 { pal.error } else { pal.primary };
            draw_action_button(ui, &pal, button, label, action, accent);
        }
    }
    let recordings_y = controls_y + 43.0;
    let recordings_label = "RECORDINGS";
    ui.p.text(
        recordings_label,
        Rect::new(rect.x + pad, recordings_y, inner_w, 13.0),
        TextStyle::new(t.font.small * 0.74).weight(750.0),
        pal.on_surface_variant,
    );
    if let Some(output) = state.recorder.output.as_ref() {
        let name = output.file_name().map_or_else(
            || output.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        );
        let row = Rect::new(rect.x + pad, recordings_y + 16.0, inner_w, 27.0);
        ui.p.rect(row, 9.0, pal.surface_container);
        ui.p.text(
            &name,
            Rect::new(row.x + 9.0, row.y + 6.0, row.w - 62.0, 15.0),
            TextStyle::new(t.font.small * 0.76),
            pal.on_surface_variant,
        );
        let open = Rect::new(row.right() - 48.0, row.y + 2.0, 44.0, 23.0);
        let _ = ui.button(open, 7.0, pal.primary, Action::OpenPath(output.clone()));
        ui.p.text(
            "Open",
            Rect::new(open.x + 4.0, open.y + 5.0, open.w - 8.0, 14.0),
            TextStyle::new(t.font.small * 0.72).weight(650.0),
            pal.on_surface,
        );
    } else {
        ui.p.text(
            "No recordings yet",
            Rect::new(rect.x + pad, recordings_y + 17.0, inner_w, 20.0),
            TextStyle::new(t.font.small * 0.78),
            pal.outline,
        );
    }

    // Six compact quick-toggle controls share one baseline, like the reference.
    let toggles_y = rect.bottom() - 78.0;
    ui.p.text(
        "QUICK TOGGLES",
        Rect::new(rect.x + pad, toggles_y - 19.0, inner_w, 14.0),
        TextStyle::new(t.font.small * 0.78).weight(750.0),
        pal.on_surface_variant,
    );
    let kinds = [
        (ToggleKind::Wifi, icons::NETWORK_WIFI_3_BAR, "Wi-Fi"),
        (ToggleKind::Bluetooth, icons::BLUETOOTH, "Bluetooth"),
        (ToggleKind::Microphone, icons::MIC, "Microphone"),
        (ToggleKind::Focus, icons::BEDTIME, "Focus"),
        (ToggleKind::WindowsSettings, icons::SETTINGS, "Settings"),
    ];
    let count = kinds.len() as f32;
    let toggle_gap = 8.0;
    let toggle_w = ((inner_w - toggle_gap * (count - 1.0)) / count).max(1.0);
    for (index, (kind, glyph, label)) in kinds.into_iter().enumerate() {
        let view = state.quick_toggles.view(kind);
        let active = matches!(view.value, ToggleValue::State { on: true });
        let rect = Rect::new(
            rect.x + pad + index as f32 * (toggle_w + toggle_gap),
            toggles_y,
            toggle_w,
            48.0,
        );
        draw_quick_toggle(
            ui,
            &pal,
            rect,
            glyph,
            label,
            active,
            !view.busy && !matches!(view.value, ToggleValue::Unavailable),
            Action::QuickToggle(kind),
        );
    }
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
    palette: &Palette,
    rect: Rect,
    item: &NotificationItem,
    interactive: bool,
) {
    let pal = *palette;
    let t = *ui.t;
    let radius = 10.0;
    ui.p.rect(rect, radius, pal.surface_container);
    ui.p.outline(rect, radius, 1.0, pal.outline_variant.fade(0.34));

    let pad = 8.0;
    let app_width = (rect.w - 72.0).max(1.0);
    ui.p.text(
        &item.application,
        Rect::new(rect.x + pad, rect.y + 5.0, app_width, 13.0),
        TextStyle::new(t.font.small * 0.8).weight(650.0),
        pal.on_surface_variant,
    );
    ui.p.text(
        &notification_age(item.created_unix_seconds),
        Rect::new(rect.right() - 62.0, rect.y + 5.0, 54.0, 13.0),
        TextStyle::new(t.font.small * 0.72),
        pal.on_surface_variant,
    );
    ui.p.text(
        &item.title,
        Rect::new(rect.x + pad, rect.y + 20.0, (rect.w - 46.0).max(1.0), 16.0),
        TextStyle::new(t.font.small * 0.9).weight(700.0),
        pal.on_surface,
    );

    let close = Rect::new(rect.right() - 25.0, rect.y + 19.0, 17.0, 17.0);
    if interactive {
        let _ = ui.icon_button(
            close,
            icons::CLOSE,
            10.0,
            0.0,
            None,
            pal.on_surface_variant,
            Action::DismissNotification(item.id),
        );
    }

    if !item.body.is_empty() {
        ui.p.text(
            &item.body,
            Rect::new(
                rect.x + pad,
                rect.y + 38.0,
                rect.w - pad * 2.0,
                (rect.h - 42.0).max(12.0),
            ),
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
    corner: &str,
    style: &str,
) {
    let pal = palette_for_style(ui.pal, style);
    let t = *ui.t;
    let previous_opacity = ui.p.opacity;
    ui.p.opacity = previous_opacity * progress.clamp(0.0, 1.0);
    let radius = t.rounding.large_increased;
    let pad = 14.0;
    let inner_w = (rect.w - pad * 2.0).max(1.0);

    draw_corner_surface(
        ui,
        rect,
        radius,
        pal.surface_container_high,
        pal.outline_variant.fade(0.70),
        corner,
    );
    ui.p.text(
        "Notification Center",
        Rect::new(rect.x + pad, rect.y + 8.0, inner_w * 0.64, 23.0),
        TextStyle::new(t.font.normal).weight(700.0),
        pal.on_surface,
    );

    if state.access == NotificationAccess::Allowed {
        let clear = Rect::new(rect.right() - pad - 54.0, rect.y + 8.0, 54.0, 22.0);
        let refresh = Rect::new(clear.x - 58.0, rect.y + 8.0, 52.0, 22.0);
        draw_action_button(
            ui,
            &pal,
            refresh,
            "Refresh",
            Action::RefreshNotifications,
            pal.primary,
        );
        if !state.items.is_empty() {
            draw_action_button(
                ui,
                &pal,
                clear,
                "Clear",
                Action::ClearNotifications,
                pal.error,
            );
        }
    }

    ui.p.rect(
        Rect::new(rect.x + pad, rect.y + 36.0, inner_w, 1.0),
        0.5,
        pal.outline_variant.fade(0.38),
    );
    let content_top = rect.y + 43.0;
    let footer_h = 19.0;
    let content = Rect::new(
        rect.x + pad,
        content_top,
        inner_w,
        (rect.bottom() - content_top - footer_h - 8.0).max(16.0),
    );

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
                let y = content.y + 22.0 + index as f32 * 70.0;
                draw_notification_item(
                    ui,
                    &pal,
                    Rect::new(content.x, y, content.w, 62.0),
                    item,
                    false,
                );
            }
            let request = Rect::new(
                content.x + 2.0,
                content.bottom() - 34.0,
                content.w - 4.0,
                30.0,
            );
            let _ = ui.button(request, 8.0, pal.primary, Action::RequestNotificationAccess);
            ui.p.text(
                "Enable notification access",
                Rect::new(request.x + 8.0, request.y + 7.0, request.w - 16.0, 16.0),
                TextStyle::new(t.font.small * 0.82).weight(650.0),
                pal.on_surface,
            );
        }
        NotificationAccess::Requesting => {
            ui.p.text(
                "Waiting for Windows permission…",
                Rect::new(content.x + 2.0, content.y + 12.0, content.w - 4.0, 34.0),
                TextStyle::new(t.font.small).wrap(),
                pal.primary,
            );
        }
        NotificationAccess::Denied => {
            ui.p.text(
                "Notification access is disabled in Windows privacy settings.",
                Rect::new(content.x + 2.0, content.y + 8.0, content.w - 4.0, 54.0),
                TextStyle::new(t.font.small).wrap(),
                pal.on_surface_variant,
            );
            let button = Rect::new(content.x + 2.0, content.y + 68.0, content.w - 4.0, 34.0);
            let _ = ui.button(button, 8.0, pal.primary, Action::OpenNotificationSettings);
            ui.p.text(
                "Open Windows settings",
                Rect::new(button.x + 6.0, button.y + 9.0, button.w - 12.0, 16.0),
                TextStyle::new(t.font.small * 0.9).weight(650.0),
                pal.on_surface,
            );
        }
        NotificationAccess::Unavailable => {
            ui.p.text(
                state
                    .error
                    .as_deref()
                    .unwrap_or("Windows notification access is unavailable."),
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
                let empty = if state.refreshing {
                    "Loading notifications…"
                } else {
                    "You're all caught up."
                };
                ui.p.text(
                    empty,
                    Rect::new(content.x + 2.0, content.y + 12.0, content.w - 4.0, 28.0),
                    TextStyle::new(t.font.small),
                    pal.on_surface_variant,
                );
            } else {
                let row_h = 66.0;
                let row_gap = 8.0;
                let visible = notification_visible_rows(rect.h);
                let start = state.scroll.min(state.items.len().saturating_sub(visible));
                for (row, item) in state.items.iter().skip(start).take(visible).enumerate() {
                    let y = content.y + row as f32 * (row_h + row_gap);
                    draw_notification_item(
                        ui,
                        &pal,
                        Rect::new(content.x, y, content.w, row_h),
                        item,
                        true,
                    );
                }
                ui.scroll(content, Action::NotificationScroll(1));
            }
            if let Some(error) = state.error.as_deref() {
                ui.p.text(
                    error,
                    Rect::new(
                        content.x + 2.0,
                        content.bottom() - 16.0,
                        content.w - 4.0,
                        14.0,
                    ),
                    TextStyle::new(t.font.small * 0.72),
                    pal.error,
                );
            }
        }
    }

    ui.p.opacity = previous_opacity;
}

/// Draws the unified Control Center and the independent Notification Center.
#[allow(clippy::too_many_arguments)]
pub fn draw(
    ui: &mut Ui<'_, '_>,
    control_progress: f32,
    notice_progress: f32,
    size: (f32, f32),
    inner: Rect,
    state: &SystemState,
    clips: (Rect, Rect),
    config: &norbanner_config::ControlCenter,
) {
    let ((_, control_panel), (_, notice_panel), _) = regions(size, inner, config);
    if control_progress > 0.001 && config.enabled {
        let progress = control_progress.clamp(0.0, 1.0);
        let left = if config.corner.ends_with("Left") {
            control_panel.x - control_panel.w * (1.0 - progress)
        } else {
            control_panel.x + control_panel.w * (1.0 - progress)
        };
        let top = if config.corner.starts_with("top") {
            control_panel.y - control_panel.h * (1.0 - progress)
        } else {
            control_panel.y + control_panel.h * (1.0 - progress)
        };
        let shifted = Rect::new(left, top, control_panel.w, control_panel.h);
        draw_clipped_panel(ui, clips.0, |ui| {
            draw_control_center(ui, shifted, progress, state, &config.style, &config.corner)
        });
    }
    if notice_progress > 0.001 {
        let progress = notice_progress.clamp(0.0, 1.0);
        let notice_corner = match (
            config.corner.starts_with("top"),
            config.corner.ends_with("Left"),
        ) {
            (true, true) => "bottomLeft",
            (true, false) => "bottomRight",
            (false, true) => "topLeft",
            (false, false) => "topRight",
        };
        let x = if notice_corner.ends_with("Left") {
            notice_panel.x - notice_panel.w * (1.0 - progress)
        } else {
            notice_panel.x + notice_panel.w * (1.0 - progress)
        };
        let y = if notice_corner.starts_with("top") {
            notice_panel.y - notice_panel.h * (1.0 - progress)
        } else {
            notice_panel.y + notice_panel.h * (1.0 - progress)
        };
        let shifted = Rect::new(x, y, notice_panel.w, notice_panel.h);
        draw_clipped_panel(ui, clips.1, |ui| {
            draw_notifications_panel(ui, shifted, progress, &state.notifications, notice_corner, &config.style)
        });
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_center_is_corner_anchored_and_fits_the_monitor() {
        let config = norbanner_config::ControlCenter::default();
        for size in [(1920.0, 1080.0), (1280.0, 540.0), (360.0, 240.0)] {
            let ((trigger, panel), (notice_trigger, notices), _) = regions(
                size,
                Rect::new(8.0, 8.0, (size.0 - 16.0).max(0.0), (size.1 - 16.0).max(0.0)),
                &config,
            );
            for rect in [trigger, panel, notice_trigger, notices] {
                assert!(
                    rect.x >= 0.0 && rect.y >= 0.0,
                    "out of bounds: {rect:?} on {size:?}"
                );
                assert!(
                    rect.right() <= size.0 + 0.01 && rect.bottom() <= size.1 + 0.01,
                    "out of bounds: {rect:?} on {size:?}"
                );
            }
            assert!(
                trigger.w <= 5.0 && trigger.h <= 64.0,
                "activation must be unobtrusive"
            );
            assert!(panel.right() <= size.0 - 8.0 + 0.01);
            assert!(panel.bottom() <= size.1 - 8.0 + 0.01);
        }
    }

    #[test]
    fn control_center_supports_each_corner() {
        let size = (1600.0, 900.0);
        for corner in ["topLeft", "topRight", "bottomLeft", "bottomRight"] {
            let config = norbanner_config::ControlCenter {
                corner: corner.into(),
                ..norbanner_config::ControlCenter::default()
            };
            let ((_, panel), _, _) = regions(
                size,
                Rect::new(8.0, 8.0, (size.0 - 16.0).max(0.0), (size.1 - 16.0).max(0.0)),
                &config,
            );
            if corner.starts_with("top") {
                assert!(panel.y < 30.0);
            } else {
                assert!(panel.bottom() > 850.0);
            }
            if corner.ends_with("Left") {
                assert!(panel.x < 30.0);
            } else {
                assert!(panel.right() > 1550.0);
            }
        }
    }
    #[test]
    fn notification_visible_rows_never_returns_zero() {
        assert_eq!(notification_visible_rows(0.0), 1);
        assert!(notification_visible_rows(300.0) >= 2);
    }
}
