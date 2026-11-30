//! The desktop's widgets: clocks, what is playing, the month, notes and
//! the system's load, drawn in the theme's colours over frosted glass.
//!
//! In edit mode each widget can be dragged, resized from its corner,
//! restyled, recoloured or removed, and a toolbar adds new ones.

use std::f32::consts::{PI, TAU};
use std::time::Instant;

use norbanner_config::{WIDGET_STYLES, Widget};
use norbanner_core::{calendar, geom::Rect};
use norbanner_shell::sysinfo::format_bytes;
use norbanner_theme::Color;

use crate::{
    actions::{Action, Desk},
    icons,
    media::Control,
    render::paint::TextStyle,
    state::{self, format_date},
    strings::text,
    ui::Ui,
};

/// Kinds the toolbar can add, in its order.
pub const KINDS: [&str; 5] = ["clock", "music", "calendar", "notes", "system"];

/// Grid widgets snap to while moved or resized, in logical pixels.
pub const GRID: f32 = 8.0;

/// What the desktop draws besides the widgets.
#[derive(Clone, Copy, Default)]
pub struct DeskView {
    /// The desktop is being edited.
    pub editing: bool,
    /// The note being written, if any.
    pub note: Option<usize>,
    /// This screen's number among the screens (0 = main).
    pub screen: u32,
    /// The caret blinks: shown this frame.
    pub caret: bool,
}

/// Where a widget sits on a screen of `bounds`.
pub fn rect_of(widget: &Widget, bounds: Rect) -> Rect {
    let w = widget.width.min(bounds.w);
    let h = widget.height.min(bounds.h);
    let x = (bounds.x + widget.x * bounds.w).clamp(bounds.x, bounds.right() - w);
    let y = (bounds.y + widget.y * bounds.h).clamp(bounds.y, bounds.bottom() - h);
    Rect::new(x, y, w, h)
}

/// The theme colour a widget is drawn in, and the one on top of it.
fn accent(ui: &Ui, widget: &Widget) -> (Color, Color, Color) {
    let p = ui.pal;
    match widget.color.as_str() {
        "secondary" => (p.secondary, p.on_secondary, p.secondary_container),
        "tertiary" => (p.tertiary, p.on_tertiary, p.tertiary_container),
        _ => (p.primary, p.on_primary, p.primary_container),
    }
}

/// Draws every widget of this screen and, while editing, the grid, the
/// handles and the toolbar. Returns where each widget went.
pub fn draw(ui: &mut Ui, bounds: Rect, widgets: &[Widget], view: DeskView) -> Vec<(usize, Rect)> {
    let mut placed = Vec::new();
    if view.editing {
        ui.p.rect(bounds, 0.0, ui.pal.scrim.with_alpha(0.5));
        grid(ui, bounds);
    }
    for (i, widget) in widgets.iter().enumerate() {
        if widget.screen != view.screen {
            continue;
        }
        let r = rect_of(widget, bounds);
        placed.push((i, r));
        card(ui, widget, r, bounds);
        let inner = r.inset(ui.t.padding.large);
        match widget.kind.as_str() {
            "clock" => clock(ui, widget, inner),
            "music" => music(ui, widget, inner),
            "calendar" => month(ui, widget, inner),
            "notes" => notes(ui, widget, inner, i, view),
            "system" => system(ui, widget, inner),
            _ => {}
        }
        if view.editing {
            handles(ui, i, r);
        }
    }
    if view.editing {
        toolbar(ui, bounds, view.screen);
    }
    placed
}

/// The card behind a widget: frosted wallpaper, a solid surface, or none.
fn card(ui: &mut Ui, widget: &Widget, r: Rect, bounds: Rect) {
    let radius = ui.t.rounding.extra_large;
    let p = *ui.pal;
    match widget.background.as_str() {
        "none" => {}
        "solid" => ui.p.rect(r, radius, p.surface_container.with_alpha(0.92)),
        _ => {
            match ui.state.backdrop.clone() {
                Some((generation, image)) => {
                    let key = state::image_key(&format!("desk-glass:{generation}"));
                    ui.p.image_window(key, &image, bounds, r, radius);
                    ui.p.rect(r, radius, p.surface.with_alpha(0.45));
                }
                None => ui.p.rect(r, radius, p.surface_container.with_alpha(0.75)),
            }
            ui.p.rect(r, radius, p.on_surface.with_alpha(0.03));
        }
    }
}

// ---- clock ---------------------------------------------------------------

fn clock(ui: &mut Ui, widget: &Widget, r: Rect) {
    let c = ui.state.clock;
    let twelve = ui.config.services.use_twelve_hour_clock;
    let (main, _, _) = accent(ui, widget);
    let p = *ui.pal;
    match widget.style.as_str() {
        "analog" => {
            let radius = r.w.min(r.h) / 2.0;
            let (cx, cy) = r.center();
            ui.p.circle(cx, cy, radius, p.surface_container_high.with_alpha(0.6));
            for i in 0..60 {
                let angle = i as f32 / 60.0 * TAU;
                let major = i % 5 == 0;
                let (outer, inner) = (radius * 0.92, radius * if major { 0.8 } else { 0.86 });
                let at = |len: f32| (cx + angle.sin() * len, cy - angle.cos() * len);
                let colour = if major { p.on_surface } else { p.outline };
                ui.p.line(at(inner), at(outer), if major { 2.5 } else { 1.0 }, colour);
            }
            let seconds = c.second as f32;
            let minutes = c.minute as f32 + seconds / 60.0;
            let hours = (c.hour % 12) as f32 + minutes / 60.0;
            let hand = |ui: &mut Ui, turn: f32, len: f32, width: f32, colour: Color| {
                let angle = turn * TAU;
                let tip = (cx + angle.sin() * len, cy - angle.cos() * len);
                let tail = (cx - angle.sin() * len * 0.12, cy + angle.cos() * len * 0.12);
                ui.p.line(tail, tip, width, colour);
            };
            hand(ui, hours / 12.0, radius * 0.5, radius * 0.07, p.on_surface);
            hand(
                ui,
                minutes / 60.0,
                radius * 0.75,
                radius * 0.05,
                p.on_surface,
            );
            hand(ui, seconds / 60.0, radius * 0.82, radius * 0.02, main);
            ui.p.circle(cx, cy, radius * 0.06, main);
        }
        "stacked" => {
            let line = (r.h / 2.3).min(r.w / 1.6);
            let style = TextStyle::new(line * 0.95).weight(700.0).center();
            let top = r.y + (r.h - line * 2.0 - line * 0.3) / 2.0;
            ui.p.text_gradient(
                &c.hour_text(twelve),
                Rect::new(r.x, top, r.w, line),
                style,
                main,
                p.secondary,
            );
            ui.p.text(
                &format!("{:02}", c.minute),
                Rect::new(r.x, top + line, r.w, line),
                style,
                p.on_surface,
            );
            ui.p.text(
                &format_date(c.year, c.month, c.day, "dddd d"),
                Rect::new(r.x, top + line * 2.0, r.w, line * 0.3),
                TextStyle::new(line * 0.2).weight(500.0).center(),
                p.on_surface_variant,
            );
        }
        _ => {
            let size = (r.h * 0.55).min(r.w / 3.2);
            let time = format!("{}:{:02}", c.hour_text(twelve), c.minute);
            let date = format_date(c.year, c.month, c.day, "dddd, d MMMM");
            let date_h = size * 0.32;
            let top = r.y + (r.h - size * 1.15 - date_h * 1.4) / 2.0;
            ui.p.text_gradient(
                &time,
                Rect::new(r.x, top, r.w, size * 1.15),
                TextStyle::new(size).weight(650.0).center(),
                main,
                p.secondary,
            );
            ui.p.text(
                &capitalize(&date),
                Rect::new(r.x, top + size * 1.15, r.w, date_h * 1.4),
                TextStyle::new(date_h).weight(500.0).center(),
                p.on_surface_variant,
            );
        }
    }
}

fn capitalize(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().collect::<String>() + chars.as_str()
    })
}

// ---- music ---------------------------------------------------------------

fn music(ui: &mut Ui, widget: &Widget, r: Rect) {
    let t = *ui.t;
    let p = *ui.pal;
    let (main, on_main, _) = accent(ui, widget);
    let track = ui.state.media.clone();
    let s = text();
    let minimal = widget.style == "minimal";
    let cover = if minimal { 0.0 } else { r.h.min(r.w * 0.4) };
    if !minimal {
        let cover_rect = Rect::new(r.x, r.y + (r.h - cover) / 2.0, cover, cover);
        match track.as_ref().and_then(|t| t.artwork.clone()) {
            Some(art) => {
                let key = state::image_key(&format!(
                    "cover:{}:{}",
                    track.as_ref().map_or("", |t| &t.title),
                    art.width
                ));
                ui.p.image(key, &art, cover_rect, t.rounding.large);
            }
            None => {
                ui.p.rect(cover_rect, t.rounding.large, p.surface_container_high);
                let (cx, cy) = cover_rect.center();
                ui.p.icon(
                    icons::MUSIC_NOTE,
                    cx,
                    cy,
                    cover * 0.4,
                    1.0,
                    p.on_surface_variant,
                );
            }
        }
    }
    let gap = if minimal { 0.0 } else { t.spacing.large };
    let x = r.x + cover + gap;
    let w = r.w - cover - gap;
    let (title, artist) = match &track {
        Some(track) => (
            track.title.clone(),
            if track.artist.is_empty() {
                s.unknown_artist.to_string()
            } else {
                track.artist.clone()
            },
        ),
        None => (s.nothing_playing.to_string(), String::new()),
    };
    let button = (r.h * 0.3).clamp(28.0, 48.0);
    let title_h = t.font.large * 1.4;
    let artist_h = t.font.normal * 1.4;
    let bar_h = 4.0;
    let total = title_h + artist_h + t.spacing.medium + bar_h + t.spacing.medium + button;
    let mut y = r.y + (r.h - total).max(0.0) / 2.0;
    let align = |style: TextStyle| if minimal { style.center() } else { style };
    ui.p.text(
        &title,
        Rect::new(x, y, w, title_h),
        align(TextStyle::new(t.font.large).weight(600.0)),
        p.on_surface,
    );
    y += title_h;
    ui.p.text(
        &artist,
        Rect::new(x, y, w, artist_h),
        align(TextStyle::new(t.font.normal)),
        main,
    );
    y += artist_h + t.spacing.medium;
    // Progress.
    let bar = Rect::new(x, y, w, bar_h);
    ui.p.rect(bar, bar_h / 2.0, p.surface_container_highest);
    if let Some(timeline) = track.as_ref().and_then(|t| t.timeline) {
        let duration = timeline.duration.as_secs_f32();
        if duration > 0.0 {
            let done =
                (timeline.position_at(Instant::now()).as_secs_f32() / duration).clamp(0.0, 1.0);
            ui.p.rect(
                Rect::new(bar.x, bar.y, (bar.w * done).max(bar_h), bar_h),
                bar_h / 2.0,
                main,
            );
        }
    }
    y += bar_h + t.spacing.medium;
    // Previous, play/pause, next.
    let playing = track.as_ref().is_some_and(|t| t.playing);
    let row = button * 3.0 + t.spacing.small * 2.0;
    let mut bx = if minimal { x + (w - row) / 2.0 } else { x };
    let controls = [
        (
            icons::SKIP_PREVIOUS,
            Control::Previous,
            track.as_ref().is_some_and(|t| t.previous),
        ),
        (
            if playing {
                icons::PAUSE
            } else {
                icons::PLAY_ARROW
            },
            Control::PlayPause,
            track.as_ref().is_some_and(|t| t.toggle),
        ),
        (
            icons::SKIP_NEXT,
            Control::Next,
            track.as_ref().is_some_and(|t| t.next),
        ),
    ];
    for (glyph, control, enabled) in controls {
        let b = Rect::new(bx, y, button, button);
        let play = control == Control::PlayPause;
        let (bg, fg) = if play {
            (Some(main), on_main)
        } else {
            (None, p.on_surface)
        };
        if enabled {
            ui.icon_button(b, glyph, button * 0.55, 1.0, bg, fg, Action::Media(control));
        } else {
            let (cx, cy) = b.center();
            ui.p.icon(glyph, cx, cy, button * 0.55, 1.0, p.outline);
        }
        bx += button + t.spacing.small;
    }
}

// ---- calendar ------------------------------------------------------------

fn month(ui: &mut Ui, widget: &Widget, r: Rect) {
    let t = *ui.t;
    let p = *ui.pal;
    let (main, on_main, _) = accent(ui, widget);
    let today = ui.state.clock;
    let header = (r.h * 0.13).max(t.font.normal * 1.8);
    ui.p.text(
        &capitalize(&format_date(today.year, today.month, 1, "MMMM yyyy")),
        Rect::new(r.x, r.y, r.w, header),
        TextStyle::new(header * 0.5).weight(600.0),
        main,
    );
    let first = state::first_weekday();
    let cell = r.w / 7.0;
    let mut y = r.y + header;
    let names_h = header * 0.75;
    for i in 0..7u32 {
        let wd = (first + i) % 7;
        let name = format_date(2023, 1, 1 + wd, "ddd");
        let short: String = name.chars().take(2).collect();
        ui.p.text(
            &short,
            Rect::new(r.x + cell * i as f32, y, cell, names_h),
            TextStyle::new(names_h * 0.5).weight(500.0).center(),
            if wd == 0 || wd == 6 {
                p.secondary
            } else {
                p.on_surface_variant
            },
        );
    }
    y += names_h;
    let rows = (r.bottom() - y) / 6.0;
    for (i, day) in calendar::grid(today.year, today.month, first)
        .iter()
        .enumerate()
    {
        let cell_rect = Rect::new(
            r.x + (i % 7) as f32 * cell,
            y + (i / 7) as f32 * rows,
            cell,
            rows,
        );
        let is_today = day.in_month && day.day == today.day;
        let mut colour = if day.in_month {
            p.on_surface
        } else {
            p.outline
        };
        if is_today {
            let (cx, cy) = cell_rect.center();
            ui.p.circle(cx, cy, cell.min(rows) * 0.46, main);
            colour = on_main;
        }
        ui.p.text(
            &day.day.to_string(),
            cell_rect,
            TextStyle::new((rows * 0.42).min(cell * 0.42))
                .center()
                .weight(if is_today { 650.0 } else { 400.0 }),
            colour,
        );
    }
}

// ---- notes ---------------------------------------------------------------

fn notes(ui: &mut Ui, widget: &Widget, r: Rect, index: usize, view: DeskView) {
    let t = *ui.t;
    let p = *ui.pal;
    let (main, _, _) = accent(ui, widget);
    let writing = view.note == Some(index);
    // A coloured band on top, like a sticky note's.
    ui.p.rect(Rect::new(r.x, r.y, r.w.min(48.0), 4.0), 2.0, main);
    let area = Rect::new(r.x, r.y + t.spacing.medium, r.w, r.h - t.spacing.medium);
    if !view.editing {
        ui.click(area, Action::Desk(Desk::WriteNote(index)));
    }
    let style = TextStyle::new(t.font.normal * 1.1).wrap();
    if widget.text.is_empty() && !writing {
        ui.p.text(
            text().notes_hint,
            area,
            style,
            p.on_surface_variant.with_alpha(0.7),
        );
        return;
    }
    let mut shown = widget.text.clone();
    if writing && view.caret {
        shown.push('▏');
    }
    ui.p.text(&shown, area, style, p.on_surface);
}

// ---- system --------------------------------------------------------------

fn system(ui: &mut Ui, widget: &Widget, r: Rect) {
    let t = *ui.t;
    let p = *ui.pal;
    let (main, _, _) = accent(ui, widget);
    let usage = ui.state.usage;
    let s = text();
    let meters = [
        (s.cpu.to_string(), usage.cpu, String::new(), main),
        (
            s.memory.to_string(),
            usage.memory(),
            format_bytes(usage.memory_used),
            p.secondary,
        ),
        (
            s.storage.to_string(),
            usage.disk(),
            format_bytes(usage.disk_used),
            p.tertiary,
        ),
    ];
    if widget.style == "bars" {
        let row = r.h / 3.0;
        for (i, (label, value, detail, colour)) in meters.into_iter().enumerate() {
            let y = r.y + row * i as f32;
            let label_h = t.font.normal * 1.5;
            ui.p.text(
                &label,
                Rect::new(r.x, y, r.w * 0.5, label_h),
                TextStyle::new(t.font.normal).weight(500.0),
                p.on_surface,
            );
            let right = format!("{}%  {detail}", (value * 100.0).round() as u32);
            ui.p.text(
                right.trim_end(),
                Rect::new(r.x + r.w * 0.4, y, r.w * 0.6, label_h),
                TextStyle::new(t.font.smaller),
                p.on_surface_variant,
            );
            let bar = Rect::new(r.x, y + label_h, r.w, (row - label_h) * 0.45);
            ui.p.rect(bar, bar.h / 2.0, p.surface_container_highest);
            ui.p.rect(
                Rect::new(
                    bar.x,
                    bar.y,
                    (bar.w * value.clamp(0.0, 1.0)).max(bar.h),
                    bar.h,
                ),
                bar.h / 2.0,
                colour,
            );
        }
        return;
    }
    let column = r.w / 3.0;
    let ring = (column * 0.38).min(r.h * 0.32);
    let width = (ring * 0.18).max(4.0);
    for (i, (label, value, _, colour)) in meters.into_iter().enumerate() {
        let cx = r.x + column * (i as f32 + 0.5);
        let cy = r.y + r.h * 0.42;
        ui.p.arc(
            cx,
            cy,
            ring,
            PI * 1.25,
            PI * 1.5,
            width,
            p.surface_container_highest,
        );
        ui.p.arc(
            cx,
            cy,
            ring,
            PI * 1.25,
            PI * 1.5 * value.clamp(0.0, 1.0),
            width,
            colour,
        );
        ui.p.text(
            &format!("{}%", (value * 100.0).round() as u32),
            Rect::new(cx - ring, cy - ring * 0.5, ring * 2.0, ring),
            TextStyle::new(ring * 0.45).weight(600.0).center(),
            p.on_surface,
        );
        ui.p.text(
            &label,
            Rect::new(
                cx - column / 2.0,
                cy + ring * 1.05,
                column,
                t.font.normal * 1.5,
            ),
            TextStyle::new(t.font.smaller).weight(500.0).center(),
            p.on_surface_variant,
        );
    }
}

// ---- edit mode -----------------------------------------------------------

fn grid(ui: &mut Ui, bounds: Rect) {
    let dot = ui.pal.on_surface.with_alpha(0.12);
    let step = GRID * 4.0;
    let mut y = bounds.y + step;
    while y < bounds.bottom() {
        let mut x = bounds.x + step;
        while x < bounds.right() {
            ui.p.circle(x, y, 1.2, dot);
            x += step;
        }
        y += step;
    }
}

/// Size of the resize grip in the bottom-right corner.
pub fn grip(r: Rect) -> Rect {
    Rect::new(r.right() - 22.0, r.bottom() - 22.0, 22.0, 22.0)
}

fn handles(ui: &mut Ui, index: usize, r: Rect) {
    let p = *ui.pal;
    let radius = ui.t.rounding.extra_large;
    // Outline.
    ui.p.rect(r.inset(-2.0), radius + 2.0, p.primary.with_alpha(0.55));
    // Resize grip.
    let g = grip(r);
    ui.p.circle(g.right() - 6.0, g.bottom() - 6.0, 7.0, p.primary);
    // Buttons along the top: style, colour, background, remove.
    let size = 30.0;
    let row = size * 4.0 + 6.0 * 3.0;
    let mut x = r.x + (r.w - row) / 2.0;
    let y = r.y - size / 2.0;
    let buttons = [
        (icons::BRUSH, Desk::CycleStyle(index)),
        (icons::PALETTE, Desk::CycleColor(index)),
        (icons::WALLPAPER, Desk::CycleBackground(index)),
        (icons::CLOSE, Desk::Remove(index)),
    ];
    for (glyph, action) in buttons {
        let remove = matches!(action, Desk::Remove(_));
        let (bg, fg) = if remove {
            (p.error, p.on_error)
        } else {
            (p.primary_container, p.on_primary_container)
        };
        ui.icon_button(
            Rect::new(x, y, size, size),
            glyph,
            18.0,
            1.0,
            Some(bg),
            fg,
            Action::Desk(action),
        );
        x += size + 6.0;
    }
}

/// The bar of buttons that adds widgets and ends editing.
fn toolbar(ui: &mut Ui, bounds: Rect, screen: u32) {
    let t = *ui.t;
    let p = *ui.pal;
    let s = text();
    let names = [s.w_clock, s.w_music, s.w_calendar, s.w_notes, s.w_system];
    let style = TextStyle::new(t.font.normal).weight(500.0).center();
    let chip_h = 40.0;
    let pad = 16.0;
    let mut widths: Vec<f32> = names
        .iter()
        .map(|name| ui.p.measure(&format!("+ {name}"), style).0 + pad * 2.0)
        .collect();
    widths.push(ui.p.measure(s.desk_done, style).0 + pad * 2.0);
    let gap = 8.0;
    let total: f32 = widths.iter().sum::<f32>() + gap * (widths.len() as f32 - 1.0) + 16.0;
    let bar = Rect::new(
        bounds.x + (bounds.w - total) / 2.0,
        bounds.bottom() - chip_h - 16.0 - 64.0,
        total,
        chip_h + 16.0,
    );
    ui.p.rect(bar, bar.h / 2.0, p.surface_container_high);
    let mut x = bar.x + 8.0;
    for (i, name) in names.iter().enumerate() {
        let chip = Rect::new(x, bar.y + 8.0, widths[i], chip_h);
        ui.p.rect(chip, chip_h / 2.0, p.secondary_container);
        ui.button(
            chip,
            chip_h / 2.0,
            p.on_secondary_container,
            Action::Desk(Desk::Add(KINDS[i].to_string(), screen)),
        );
        ui.p.text(&format!("+ {name}"), chip, style, p.on_secondary_container);
        x += widths[i] + gap;
    }
    let done = Rect::new(x, bar.y + 8.0, widths[names.len()], chip_h);
    ui.p.rect(done, chip_h / 2.0, p.primary);
    ui.button(
        done,
        chip_h / 2.0,
        p.on_primary,
        Action::Desk(Desk::Edit(false)),
    );
    ui.p.text(s.desk_done, done, style, p.on_primary);
}

/// The next style of `kind` after `current`.
pub fn next_style(kind: &str, current: &str) -> String {
    let styles = WIDGET_STYLES
        .iter()
        .find(|(k, _)| *k == kind)
        .map_or(&[][..], |(_, styles)| *styles);
    let at = styles.iter().position(|s| *s == current).unwrap_or(0);
    styles
        .get((at + 1) % styles.len().max(1))
        .copied()
        .unwrap_or_default()
        .to_string()
}

/// The next value in `list` after `current`.
pub fn next_of(list: &[&str], current: &str) -> String {
    let at = list.iter().position(|s| *s == current).unwrap_or(0);
    list[(at + 1) % list.len()].to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widgets_stay_on_screen() {
        let bounds = Rect::new(0.0, 0.0, 1000.0, 600.0);
        let widget = Widget {
            x: 0.95,
            y: 0.9,
            width: 300.0,
            height: 200.0,
            ..Widget::default()
        };
        let r = rect_of(&widget, bounds);
        assert!(r.right() <= 1000.0 && r.bottom() <= 600.0);
        assert_eq!((r.w, r.h), (300.0, 200.0));
    }

    #[test]
    fn styles_cycle() {
        assert_eq!(next_style("clock", "digital"), "analog");
        assert_eq!(next_style("clock", "stacked"), "digital");
        assert_eq!(next_style("calendar", "month"), "month");
        assert_eq!(next_of(&["glass", "solid", "none"], "none"), "glass");
    }
}
