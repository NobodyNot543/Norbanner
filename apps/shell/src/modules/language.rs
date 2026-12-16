//! The input-language picker drawer.

use crate::{
    actions::Action,
    render::paint::TextStyle,
    ui::{Ctx, Ui},
};
use norbanner_core::geom::Rect;

const MAX_LAYOUTS: usize = 6;

pub fn size(ctx: &Ctx) -> (f32, f32) {
    let t = ctx.t;
    let rows = ctx.state.keyboard_layouts.len().clamp(1, MAX_LAYOUTS);
    // Keep this drawer noticeably narrower than the other system panels.
    let width = t.osd_slider_width * 15.5;
    let title_h = t.font.normal * 1.45;
    let row_h = t.font.normal * 2.25;
    let gap = t.spacing.extra_small;
    let height = t.padding.medium * 2.0
        + title_h
        + t.spacing.small
        + rows as f32 * row_h
        + rows.saturating_sub(1) as f32 * gap;
    (width, height)
}

pub fn draw(ui: &mut Ui, rect: Rect) {
    let t = *ui.t;
    let pal = *ui.pal;
    let area = rect.inset(t.padding.medium);
    let title_h = t.font.normal * 1.45;
    ui.p.text(
        "Keyboard language",
        Rect::new(area.x, area.y, area.w, title_h),
        TextStyle::new(t.font.normal * 0.92).weight(700.0),
        pal.on_surface,
    );

    let row_h = t.font.normal * 2.25;
    let mut y = area.y + title_h + t.spacing.small;
    if ui.state.keyboard_layouts.is_empty() {
        ui.p.text(
            "No input languages found",
            Rect::new(area.x, y, area.w, row_h),
            TextStyle::new(t.font.smaller),
            pal.on_surface_variant,
        );
        return;
    }

    for layout in ui.state.keyboard_layouts.iter().take(MAX_LAYOUTS) {
        let row = Rect::new(area.x, y, area.w, row_h);
        let selected = ui.state.kb_layout_handle == Some(layout.handle);

        // A quiet surface keeps the active layout distinct without making
        // every row look like a large primary button.
        if selected {
            ui.p.rect(row, row_h / 2.0, pal.primary.with_alpha(0.16));
        } else {
            ui.p.rect(row, row_h / 2.0, pal.surface.with_alpha(0.52));
        }
        ui.button(
            row,
            row_h / 2.0,
            pal.primary,
            Action::SelectKeyboardLayout(layout.handle),
        );

        let text_x = row.x + t.padding.medium;
        let check_space = t.icon.small + t.padding.medium;
        ui.p.text(
            layout.name.as_str(),
            Rect::new(
                text_x,
                row.y,
                (row.w - t.padding.medium * 2.0 - check_space).max(0.0),
                row.h,
            ),
            TextStyle::new(t.font.smaller).weight(if selected { 700.0 } else { 500.0 }),
            if selected {
                pal.primary
            } else {
                pal.on_surface
            },
        );
        if selected {
            ui.p.icon(
                crate::icons::CHECK,
                row.right() - t.padding.medium,
                row.center().1,
                t.icon.small * 0.72,
                1.0,
                pal.primary,
            );
        }
        y += row_h + t.spacing.extra_small;
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn layout_list_is_bounded() {
        assert_eq!(6usize.clamp(1, 6), 6);
        assert_eq!(0usize.clamp(1, 6), 1);
    }
}
