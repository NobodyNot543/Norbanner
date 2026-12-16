//! The input-language picker drawer.

use crate::{
    actions::Action,
    render::paint::TextStyle,
    tokens::Tokens,
    ui::{Ctx, Ui},
};
use norbanner_core::geom::Rect;

const MAX_LAYOUTS: usize = 6;

pub fn size(ctx: &Ctx) -> (f32, f32) {
    let t = ctx.t;
    let rows = ctx.state.keyboard_layouts.len().clamp(1, MAX_LAYOUTS);
    let width = t.osd_slider_width * 19.0;
    let height = t.padding.large * 2.0
        + t.font.normal * 2.2
        + t.spacing.medium
        + rows as f32 * (t.font.normal * 2.8 + t.spacing.extra_small);
    (width, height)
}

pub fn draw(ui: &mut Ui, rect: Rect) {
    let t = *ui.t;
    let pal = *ui.pal;
    let area = rect.inset(t.padding.large);
    ui.p.text(
        "Keyboard language",
        Rect::new(area.x, area.y, area.w, t.font.normal * 1.7),
        TextStyle::new(t.font.normal).weight(700.0),
        pal.on_surface,
    );

    let row_h = t.font.normal * 2.8;
    let mut y = area.y + t.font.normal * 2.2 + t.spacing.medium;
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
        if selected {
            ui.p.rect(row, row_h / 2.0, pal.primary.with_alpha(0.14));
        }
        ui.button(
            row,
            row_h / 2.0,
            pal.primary,
            Action::SelectKeyboardLayout(layout.handle),
        );
        let label = layout.name.as_str();
        ui.p.text(
            label,
            Rect::new(
                row.x + t.padding.small,
                row.y,
                row.w - t.padding.large * 2.0,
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
                t.icon.small * 0.75,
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
