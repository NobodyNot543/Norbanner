//! Independent floating Quick Actions and Notification Center panels.
use norbanner_core::geom::Rect;
use norbanner_shell::quick_toggles::{ToggleKind, ToggleValue};
use crate::{actions::Action, render::paint::TextStyle, state::SystemState, ui::Ui};

/// Trigger and panel bounds in logical monitor coordinates.
pub fn regions(size: (f32, f32)) -> ((Rect, Rect), (Rect, Rect)) {
    let (w, h) = size;
    let margin = 18.0;
    let trigger_w = 42.0;
    let trigger_h = 34.0;
    let panel_w = (w - margin * 2.0).min(320.0).max(120.0);
    let available = (h - margin * 2.0 - trigger_h - 32.0).max(180.0);
    let panel_h = (available * 0.48).min(330.0);
    let quick_panel = Rect::new(
        (w - panel_w - margin).max(margin),
        (h - panel_h - margin).max(margin),
        panel_w,
        panel_h,
    );
    let notice_panel = Rect::new(
        (w - panel_w - margin).max(margin),
        margin + trigger_h + 8.0,
        panel_w,
        panel_h.min(300.0),
    );
    let quick_trigger = Rect::new(w - trigger_w - margin, h - trigger_h - margin, trigger_w, trigger_h);
    let notice_trigger = Rect::new(w - trigger_w - margin, margin, trigger_w, trigger_h);
    ((quick_trigger, quick_panel), (notice_trigger, notice_panel))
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
    let radius = 9.0;
    let background = if active {
        pal.primary.with_alpha(0.14)
    } else {
        pal.surface_container
    };
    ui.p.rect(rect, radius, background);
    ui.p.outline(rect, radius, 1.0, pal.outline_variant.fade(0.52));
    if enabled {
        let _ = ui.button(rect, radius, pal.primary, action);
    }
    let left = rect.x + 11.0;
    ui.p.icon(glyph, left, rect.y + rect.h * 0.5, 15.0, 1.0, if active { pal.primary } else { pal.on_surface_variant });
    let text_x = rect.x + 24.0;
    let text_width = (rect.w - 30.0).max(1.0);
    let font = if rect.h < 32.0 { t.font.small * 0.78 } else { t.font.small * 0.88 };
    ui.p.text(
        title,
        Rect::new(text_x, rect.y + 4.0, text_width, (rect.h * 0.48).max(11.0)),
        TextStyle::new(font).weight(650.0),
        pal.on_surface,
    );
    ui.p.text(
        status,
        Rect::new(text_x, rect.y + rect.h * 0.52, text_width, (rect.h * 0.38).max(9.0)),
        TextStyle::new(font * 0.82),
        if status.starts_with("FAILED") { pal.error } else { pal.on_surface_variant },
    );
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
    draw_tile(ui, rect, glyph, label, status, active, enabled, Action::QuickToggle(kind));
}

fn draw_quick_panel(ui: &mut Ui<'_, '_>, rect: Rect, progress: f32, state: &SystemState) {
    let pal = *ui.pal;
    let t = *ui.t;
    let previous_opacity = ui.p.opacity;
    ui.p.opacity = previous_opacity * progress.clamp(0.0, 1.0);
    let radius = t.rounding.large_increased;
    let compact = rect.h < 270.0;
    ui.p.glow(rect, radius, pal.shadow.with_alpha(0.28), 18.0);
    ui.p.rect(rect, radius, pal.surface_container_high.fade(0.97));
    ui.p.outline(rect, radius, 1.0, pal.outline_variant.fade(0.72));

    let pad = 10.0;
    let inner_w = (rect.w - pad * 2.0).max(1.0);
    ui.p.text(
        "Quick Actions",
        Rect::new(rect.x + pad, rect.y + 7.0, inner_w, 20.0),
        TextStyle::new(t.font.normal).weight(700.0),
        pal.on_surface,
    );
    ui.p.rect(
        Rect::new(rect.x + pad, rect.y + 32.0, inner_w, 1.0),
        0.5,
        pal.outline_variant.fade(0.5),
    );

    let gap = 6.0;
    let half_w = (inner_w - gap) * 0.5;
    let section_gap = if compact { 3.0 } else { 6.0 };
    let keep_label_y = rect.y + 37.0;
    ui.p.text(
        "KEEP AWAKE",
        Rect::new(rect.x + pad, keep_label_y, inner_w, 12.0),
        TextStyle::new(t.font.small * 0.86).weight(700.0),
        pal.on_surface_variant,
    );
    let tile_h = if compact { 29.0 } else { 36.0 };
    let keep_y = keep_label_y + 14.0;
    draw_tile(
        ui,
        Rect::new(rect.x + pad, keep_y, half_w, tile_h),
        '☾',
        "Prevent sleep",
        if state.keep_awake_failed {
            "FAILED · RETRY"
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
        Rect::new(rect.x + pad + half_w + gap, keep_y, half_w, tile_h),
        '▣',
        "Display on",
        if state.keep_awake_failed {
            "FAILED · RETRY"
        } else if state.keep_awake.keep_display_on {
            "ON"
        } else {
            "OFF"
        },
        state.keep_awake.keep_display_on,
        true,
        Action::KeepAwakeDisplay(!state.keep_awake.keep_display_on),
    );

    let quick_label_y = keep_y + tile_h + section_gap;
    ui.p.text(
        "QUICK TOGGLES",
        Rect::new(rect.x + pad, quick_label_y, inner_w, 12.0),
        TextStyle::new(t.font.small * 0.86).weight(700.0),
        pal.on_surface_variant,
    );
    let controls_y = quick_label_y + 14.0;
    let controls_h = if compact { 27.0 } else { 35.0 };
    let row_gap = if compact { 4.0 } else { 6.0 };
    let row_step = controls_h + row_gap;
    draw_toggle(ui, Rect::new(rect.x + pad, controls_y, half_w, controls_h), ToggleKind::Wifi, '◉', "Wi-Fi", state);
    draw_toggle(ui, Rect::new(rect.x + pad + half_w + gap, controls_y, half_w, controls_h), ToggleKind::Bluetooth, 'ᛒ', "Bluetooth", state);
    draw_toggle(ui, Rect::new(rect.x + pad, controls_y + row_step, half_w, controls_h), ToggleKind::Microphone, '●', "Microphone", state);
    draw_toggle(ui, Rect::new(rect.x + pad + half_w + gap, controls_y + row_step, half_w, controls_h), ToggleKind::Focus, '◐', "Focus", state);
    draw_toggle(ui, Rect::new(rect.x + pad, controls_y + row_step * 2.0, inner_w, controls_h), ToggleKind::WindowsSettings, '⚙', "Windows Settings", state);

    ui.p.opacity = previous_opacity;
}

fn draw_notifications_panel(ui: &mut Ui<'_, '_>, rect: Rect, progress: f32) {
    let pal = *ui.pal;
    let t = *ui.t;
    let previous_opacity = ui.p.opacity;
    ui.p.opacity = previous_opacity * progress.clamp(0.0, 1.0);
    let radius = t.rounding.large_increased;
    ui.p.glow(rect, radius, pal.shadow.with_alpha(0.28), 18.0);
    ui.p.rect(rect, radius, pal.surface_container_high.fade(0.97));
    ui.p.outline(rect, radius, 1.0, pal.outline_variant.fade(0.72));
    let pad = t.padding.large;
    ui.p.text(
        "Notification Center",
        Rect::new(rect.x + pad, rect.y + pad, rect.w - pad * 2.0, 24.0),
        TextStyle::new(t.font.normal).weight(700.0),
        pal.on_surface,
    );
    ui.p.text(
        "Notification access is not configured.",
        Rect::new(rect.x + pad, rect.y + pad + 42.0, rect.w - pad * 2.0, 22.0),
        TextStyle::new(t.font.small).wrap(),
        pal.on_surface_variant,
    );
    ui.p.text(
        "Windows requires package identity, listener capability and user permission to expose notifications from other apps.",
        Rect::new(rect.x + pad, rect.y + pad + 70.0, rect.w - pad * 2.0, 62.0),
        TextStyle::new(t.font.small).wrap(),
        pal.on_surface_variant,
    );
    ui.p.opacity = previous_opacity;
}

/// Draws both triggers and their independent floating panels.
pub fn draw(
    ui: &mut Ui<'_, '_>,
    quick_progress: f32,
    notice_progress: f32,
    size: (f32, f32),
    state: &SystemState,
) {
    let ((quick_trigger, quick_panel), (notice_trigger, notice_panel)) = regions(size);
    let pal = *ui.pal;
    let t = *ui.t;
    let radius = t.rounding.large_increased;
    let subtitle = TextStyle::new(t.font.small);
    let trigger = |ui: &mut Ui<'_, '_>, rect: Rect, glyph: char, label: &str| {
        ui.p.rect(rect, radius, pal.surface_container_high.fade(0.94));
        ui.p.outline(rect, radius, 1.0, pal.outline_variant.fade(0.55));
        if ui.hovered(rect) {
            ui.p.rect(rect, radius, pal.primary.with_alpha(0.12));
        }
        let (x, y) = rect.center();
        ui.p.icon(glyph, x, y, t.icon.medium, 1.0, pal.on_surface);
        ui.p.text(label, Rect::new(rect.x - 66.0, rect.y + 8.0, 60.0, 18.0), subtitle, pal.on_surface_variant);
    };
    trigger(ui, quick_trigger, '⚙', "Quick");
    trigger(ui, notice_trigger, '◉', "Alerts");

    if quick_progress > 0.001 {
        draw_quick_panel(ui, quick_panel, quick_progress, state);
    }
    if notice_progress > 0.001 {
        draw_notifications_panel(ui, notice_panel, notice_progress);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floating_panels_remain_inside_a_regular_monitor() {
        let ((quick_trigger, quick), (notice_trigger, notices)) = regions((1920.0, 1080.0));
        for rect in [quick_trigger, quick, notice_trigger, notices] {
            assert!(rect.x >= 0.0 && rect.y >= 0.0);
            assert!(rect.right() <= 1920.0 && rect.bottom() <= 1080.0);
        }
    }

    #[test]
    fn panels_do_not_overlap_on_short_monitors() {
        let ((_, quick), (_, notices)) = regions((1280.0, 540.0));
        assert!(notices.bottom() <= quick.y);
    }
}
