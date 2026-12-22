//! Independent floating Quick Actions and Notification Center panels.
use norbanner_core::geom::Rect;
use crate::{render::paint::TextStyle, ui::Ui};

/// Trigger and panel bounds in logical monitor coordinates.
pub fn regions(size: (f32, f32)) -> ((Rect, Rect), (Rect, Rect)) {
    let (w, h) = size;
    let margin = 18.0;
    let trigger_w = 42.0;
    let trigger_h = 34.0;
    let panel_w = (w - margin * 2.0).min(320.0).max(120.0);
    let available = (h - margin * 2.0 - trigger_h - 32.0).max(180.0);
    let quick_h = 250.0_f32.min(available * 0.48);
    let notice_h = 300.0_f32.min(available * 0.48);
    let quick_panel = Rect::new(
        (w - panel_w - margin).max(margin),
        (h - quick_h - margin).max(margin),
        panel_w,
        quick_h,
    );
    let notice_panel = Rect::new(
        (w - panel_w - margin).max(margin),
        margin + trigger_h + 8.0,
        panel_w,
        notice_h,
    );
    let quick_trigger = Rect::new(w - trigger_w - margin, h - trigger_h - margin, trigger_w, trigger_h);
    let notice_trigger = Rect::new(w - trigger_w - margin, margin, trigger_w, trigger_h);
    ((quick_trigger, quick_panel), (notice_trigger, notice_panel))
}

/// Draws both trigger affordances and animates each panel independently.
pub fn draw(ui: &mut Ui<'_, '_>, quick_progress: f32, notice_progress: f32, size: (f32, f32)) {
    let ((quick_trigger, quick_panel), (notice_trigger, notice_panel)) = regions(size);
    let pal = *ui.pal;
    let t = *ui.t;
    let radius = t.rounding.large_increased;
    let title = TextStyle::new(t.font.normal).weight(700.0);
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

    let draw_panel = |ui: &mut Ui<'_, '_>, rect: Rect, progress: f32, heading: &str, description: &str| {
        if progress <= 0.001 { return; }
        ui.p.faded(progress.clamp(0.0, 1.0), |p| {
            p.glow(rect, radius, pal.shadow.with_alpha(0.28), 18.0);
            p.rect(rect, radius, pal.surface_container_high.fade(0.97));
            p.outline(rect, radius, 1.0, pal.outline_variant.fade(0.72));
            let pad = t.padding.large;
            p.text(heading, Rect::new(rect.x + pad, rect.y + pad, rect.w - pad * 2.0, 24.0), title, pal.on_surface);
            p.text(description, Rect::new(rect.x + pad, rect.y + pad + 30.0, rect.w - pad * 2.0, 38.0), subtitle.wrap(), pal.on_surface_variant);
            p.rect(Rect::new(rect.x + pad, rect.y + pad + 68.0, rect.w - pad * 2.0, 1.0), 0.5, pal.outline_variant.fade(0.45));
        });
    };
    draw_panel(ui, quick_panel, quick_progress, "Quick Actions", "Floating controls are ready for service bindings.");
    draw_panel(ui, notice_panel, notice_progress, "Notification Center", "Windows notification access will be connected through a supported API.");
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
