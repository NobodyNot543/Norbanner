//! Draws the card an external widget's program printed: rows from top to
//! bottom, in the theme's letters and colours.

use norbanner_config::Widget;
use norbanner_core::geom::Rect;
use norbanner_theme::Color;

use super::widgets::accent;
use crate::{
    actions::{Action, Desk},
    external::{Ink, Row, Size},
    render::paint::TextStyle,
    ui::Ui,
};

/// Letters never get smaller than this.
const LEAST: f32 = 11.0;
const BUTTON: f32 = 32.0;

/// `style` made as small as `text` needs to fit, and the height it takes.
fn fit(ui: &mut Ui, text: &str, mut style: TextStyle, w: f32, h: f32) -> (TextStyle, f32) {
    loop {
        let height = ui.p.wrapped_height(text, style, w);
        if height <= h || style.size <= LEAST {
            return (style, height.min(h));
        }
        style.size = (style.size * 0.92).max(LEAST);
    }
}

/// `style` made as small as `text` needs to fit on one line.
fn one_line(ui: &mut Ui, text: &str, mut style: TextStyle, w: f32) -> TextStyle {
    let wide = ui.p.measure(text, style).0;
    if wide > w {
        style.size = (style.size * w / wide * 0.98).max(LEAST);
    }
    style
}

/// The height of a row that takes no more than it needs; `None` for text
/// that shares what is left.
fn fixed(ui: &Ui, row: &Row) -> Option<f32> {
    let line = ui.t.font.small * 1.7;
    if !row.buttons.is_empty() {
        Some(BUTTON)
    } else if row.is_item() {
        Some(line * 1.5)
    } else {
        (row.size == Size::Small).then_some(line)
    }
}

/// The rows that fit in `room`: of a long list, its last items are left out,
/// and what comes after it (its buttons) stays.
// shortcut: no scrolling, add it if a widget needs long lists.
fn fitting<'a>(ui: &Ui, all: &'a [Row], room: f32, gap: f32) -> Vec<&'a Row> {
    let mut rows: Vec<&Row> = all.iter().collect();
    let height = |rows: &[&Row]| -> f32 {
        let each = rows.iter().map(|row| fixed(ui, row).unwrap_or(LEAST) + gap);
        each.sum::<f32>() - gap
    };
    while height(&rows) > room + 1.0
        && let Some(last) = rows.iter().rposition(|row| row.is_item())
    {
        rows.remove(last);
    }
    rows
}

pub fn draw(ui: &mut Ui, widget: &Widget, index: usize, r: Rect, editing: bool) {
    let state = ui.state;
    let Some(slot) = state.external.slot(widget) else {
        return;
    };
    if let Some(problem) = &slot.problem {
        let style = TextStyle::new(ui.t.font.small).wrap();
        ui.p.text(problem, r, style, ui.pal.error);
        return;
    }
    let gap = ui.t.spacing.small * 0.5;
    let rows = fitting(ui, &slot.card.rows, r.h, gap);
    let heights: Vec<Option<f32>> = rows.iter().map(|row| fixed(ui, row)).collect();
    let mut left =
        r.h - heights.iter().flatten().sum::<f32>() - gap * rows.len().saturating_sub(1) as f32;
    let mut sharing = heights.iter().filter(|h| h.is_none()).count();
    // The text that shares the room, as large as it fits.
    let mut laid = Vec::with_capacity(rows.len());
    for (row, height) in rows.iter().zip(&heights) {
        laid.push(if let Some(height) = height {
            (TextStyle::new(ui.t.font.small), *height)
        } else {
            let room = (left / sharing as f32).max(LEAST);
            let (style, height) = share(ui, row, r, room);
            left -= height;
            sharing -= 1;
            (style, height)
        });
    }
    // What nobody took goes around that text: rows before it stay at the
    // top and those after it, at the bottom.
    let first = heights.iter().position(Option::is_none);
    let last = heights.iter().rposition(Option::is_none);
    let spare = left.max(0.0) / 2.0;
    let mut y = r.y;
    for (i, (row, (style, height))) in rows.iter().zip(laid).enumerate() {
        if first == Some(i) {
            y += spare;
        }
        if y + height > r.bottom() + 1.0 {
            break;
        }
        draw_row(
            ui,
            widget,
            index,
            row,
            Rect::new(r.x, y, r.w, height),
            style,
            editing,
        );
        y += height + gap;
        if last == Some(i) {
            y += spare;
        }
    }
}

/// The letters of a row that shares `room`, and the height it takes.
fn share(ui: &mut Ui, row: &Row, r: Rect, room: f32) -> (TextStyle, f32) {
    let large = (r.h * 0.17).clamp(LEAST, 40.0);
    let style = |size: f32| TextStyle::new(size.max(LEAST)).lang(&row.lang);
    match row.size {
        Size::Huge => (
            one_line(ui, &row.text, style(room * 0.7).weight(500.0), r.w),
            room,
        ),
        Size::Big => fit(ui, &row.text, style(large).weight(600.0).wrap(), r.w, room),
        _ => fit(ui, &row.text, style(large * 0.75).wrap(), r.w, room),
    }
}

fn draw_row(
    ui: &mut Ui,
    widget: &Widget,
    index: usize,
    row: &Row,
    r: Rect,
    mut style: TextStyle,
    editing: bool,
) {
    let p = *ui.pal;
    let (main, on_main, _) = accent(ui, widget);
    let press = |action: &str| Action::Desk(Desk::External(index, action.to_string()));
    if !row.buttons.is_empty() {
        let gap = ui.t.spacing.small;
        let count = row.buttons.len() as f32;
        let w = (r.w - gap * (count - 1.0)) / count;
        for (i, button) in row.buttons.iter().enumerate() {
            let chip = Rect::new(r.x + (w + gap) * i as f32, r.y, w, r.h);
            let (fill, ink) = if button.main {
                (main, on_main)
            } else {
                (p.on_surface.with_alpha(0.1), p.on_surface)
            };
            ui.p.rect(chip, chip.h / 2.0, fill);
            if !editing {
                ui.button(chip, chip.h / 2.0, ink, press(&button.action));
            }
            ui.p.text(&button.text, chip, style.weight(600.0).center(), ink);
        }
        return;
    }
    let color = match row.color {
        Ink::Normal => p.on_surface,
        Ink::Soft => p.on_surface_variant,
        Ink::Accent => main,
        Ink::Error => p.error,
    };
    if row.is_item() {
        item(
            ui,
            row,
            r,
            style,
            (color, main),
            (!editing).then(|| press(&row.action)),
        );
        return;
    }
    if row.size == Size::Small {
        style = one_line(ui, &row.text, style.lang(&row.lang), r.w);
    }
    if row.bold {
        style = style.weight(700.0);
    }
    if row.center {
        style = style.center();
    }
    ui.p.text(&row.text, Rect::new(r.x, r.y, r.w, r.h + 1.0), style, color);
}

/// A row of a list: its dot, its text and its detail on the right.
fn item(
    ui: &mut Ui,
    row: &Row,
    r: Rect,
    style: TextStyle,
    (color, main): (Color, Color),
    press: Option<Action>,
) {
    let p = *ui.pal;
    if let Some(press) = press.filter(|_| !row.action.is_empty()) {
        ui.button(r, r.h / 3.0, p.on_surface, press);
    }
    let mut x = r.x + 8.0;
    if let Some(on) = row.on {
        let dot = if on {
            main
        } else {
            p.on_surface.with_alpha(0.25)
        };
        ui.p.circle(x + 4.0, r.y + r.h / 2.0, 4.0, dot);
        x += 18.0;
    }
    let room = r.right() - 8.0 - x;
    let detail = ui.p.measure(&row.detail, style).0.min(room * 0.5);
    ui.p.text(
        &row.text,
        Rect::new(x, r.y, room - detail - 8.0, r.h),
        style
            .weight(if row.bold { 700.0 } else { 600.0 })
            .lang(&row.lang),
        color,
    );
    ui.p.text(
        &row.detail,
        Rect::new(r.right() - 8.0 - detail, r.y, detail + 1.0, r.h),
        style,
        p.on_surface_variant,
    );
}
