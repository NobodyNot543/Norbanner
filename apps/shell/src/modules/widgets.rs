//! Norbanner's desktop: the wallpaper, the Desktop folder's icons and the
//! widgets (clocks, what is playing and its lyrics, the month, notes and
//! the system's load), drawn in the theme's colours over frosted glass,
//! flat or turned in depth.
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
pub const KINDS: [&str; 6] = ["clock", "music", "lyrics", "calendar", "notes", "system"];

/// Size of an icon's cell on the desktop, in logical pixels.
pub const CELL: (f32, f32) = (84.0, 96.0);

/// One item of the Desktop folder as the desktop draws it.
pub struct DeskIcon {
    pub id: String,
    pub name: String,
    pub rect: Rect,
    pub selected: bool,
}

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
pub fn draw(
    ui: &mut Ui,
    bounds: Rect,
    widgets: &[Widget],
    view: DeskView,
    desk_icons: &[DeskIcon],
    dragged: Option<(usize, (f32, f32))>,
) -> Vec<(usize, Rect)> {
    let mut placed = Vec::new();
    wallpaper(ui, bounds);
    for (i, icon) in desk_icons.iter().enumerate() {
        match dragged {
            // A dragged icon follows the pointer.
            Some((d, (x, y))) if d == i => {
                let moved = Rect::new(
                    x - icon.rect.w / 2.0,
                    y - icon.rect.h / 3.0,
                    icon.rect.w,
                    icon.rect.h,
                );
                desk_icon(ui, icon, moved);
            }
            _ => desk_icon(ui, icon, icon.rect),
        }
    }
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
        // Turned in depth only when shown as is: flat while editing, so the
        // handles line up.
        let tilt =
            ui.p.begin_tilt(r, if view.editing { 0.0 } else { widget.tilt });
        card(ui, widget, r, bounds);
        let inner = r.inset(ui.t.padding.large);
        match widget.kind.as_str() {
            "clock" => clock(ui, widget, inner),
            "music" => music(ui, widget, r, inner),
            "lyrics" => lyrics(ui, widget, inner),
            "calendar" => month(ui, widget, inner),
            "notes" => notes(ui, widget, inner, i, view),
            "system" => system(ui, widget, inner),
            _ => {}
        }
        ui.p.end_tilt(tilt);
        if view.editing {
            handles(ui, i, r);
        }
    }
    if view.editing {
        toolbar(ui, bounds, view.screen);
    }
    placed
}

/// The wallpaper over the whole screen, filled as Windows shows it.
fn wallpaper(ui: &mut Ui, bounds: Rect) {
    match ui.state.wallpaper.clone() {
        Some((generation, image)) => {
            let key = state::image_key(&format!("desk-wallpaper:{generation}"));
            ui.p.image(key, &image, bounds, 0.0);
        }
        None => ui.p.rect(bounds, 0.0, ui.pal.surface_dim),
    }
}

/// An item of the Desktop folder: its icon and name, highlighted when
/// selected or under the pointer.
fn desk_icon(ui: &mut Ui, icon: &DeskIcon, r: Rect) {
    let p = *ui.pal;
    if icon.selected {
        ui.p.rect(r.inset(2.0), 10.0, p.primary.with_alpha(0.35));
    } else if ui.hovered(r) {
        ui.p.rect(r.inset(2.0), 10.0, p.on_surface.with_alpha(0.14));
    }
    let side = 46.0;
    let image_rect = Rect::new(r.x + (r.w - side) / 2.0, r.y + 6.0, side, side);
    match ui.state.icons.get(&icon.id) {
        Some(image) => {
            ui.p.image_fit(state::image_key(&icon.id), &image, image_rect)
        }
        None => {
            ui.p.rect(image_rect.inset(6.0), 8.0, p.surface_container_high)
        }
    }
    let label = Rect::new(
        r.x + 2.0,
        image_rect.bottom() + 2.0,
        r.w - 4.0,
        r.bottom() - image_rect.bottom() - 4.0,
    );
    let style = TextStyle::new(12.0).weight(500.0).center().wrap();
    // A soft shadow keeps names readable on any wallpaper.
    let shadow = Color::rgba(0.0, 0.0, 0.0, 0.75);
    ui.p.text(
        &icon.name,
        Rect::new(label.x + 1.0, label.y + 1.0, label.w, label.h),
        style,
        shadow,
    );
    ui.p.text(&icon.name, label, style, Color::rgba(1.0, 1.0, 1.0, 1.0));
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
            if widget.shows("seconds") {
                hand(ui, seconds / 60.0, radius * 0.82, radius * 0.02, main);
            }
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
            if widget.shows("date") {
                ui.p.text(
                    &format_date(c.year, c.month, c.day, "dddd d"),
                    Rect::new(r.x, top + line * 2.0, r.w, line * 0.3),
                    TextStyle::new(line * 0.2).weight(500.0).center(),
                    p.on_surface_variant,
                );
            }
        }
        _ => {
            let seconds = widget.shows("seconds");
            let size = (r.h * 0.55).min(r.w / if seconds { 4.6 } else { 3.2 });
            let time = if seconds {
                format!("{}:{:02}:{:02}", c.hour_text(twelve), c.minute, c.second)
            } else {
                format!("{}:{:02}", c.hour_text(twelve), c.minute)
            };
            let date = format_date(c.year, c.month, c.day, "dddd, d MMMM");
            let date_h = if widget.shows("date") {
                size * 0.32
            } else {
                0.0
            };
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

fn format_time(seconds: f32) -> String {
    let total = seconds.max(0.0) as u32;
    format!("{}:{:02}", total / 60, total % 60)
}

/// The line being sung and the one after it, when lyrics are known.
fn sung_line(ui: &Ui) -> Option<(String, Option<String>)> {
    let view = ui.state.lyrics.as_ref()?;
    let current = view.current?;
    let line = view.lines.get(current)?.text.clone();
    let next = view.lines.get(current + 1).map(|l| l.text.clone());
    Some((line, next))
}

fn music(ui: &mut Ui, widget: &Widget, card: Rect, r: Rect) {
    let t = *ui.t;
    let p = *ui.pal;
    let (main, on_main, _) = accent(ui, widget);
    let track = ui.state.media.clone();
    let s = text();
    let art = track.as_ref().and_then(|t| t.artwork.clone());
    let art_key = state::image_key(&format!(
        "cover:{}:{}",
        track.as_ref().map_or("", |t| &t.title),
        art.as_ref().map_or(0, |a| a.width)
    ));
    let style = widget.style.as_str();
    // The cover tints the card: ambient light from the album.
    if let Some(art) = &art
        && widget.background != "none"
    {
        let radius = t.rounding.extra_large;
        let amount = if style == "cover" { 1.0 } else { 0.28 };
        ui.p.faded(amount, |painter| painter.image(art_key, art, card, radius));
        if style == "cover" {
            // Darker towards the bottom, where the text sits.
            let fade = Rect::new(card.x, card.y + card.h * 0.3, card.w, card.h * 0.7);
            ui.p.rect_gradient(
                fade,
                radius,
                p.surface.with_alpha(0.0),
                p.surface.with_alpha(0.92),
            );
        }
    }
    let cover_on = widget.shows("cover") && style == "card";
    let cover = if cover_on { r.h.min(r.w * 0.38) } else { 0.0 };
    if cover_on {
        let cover_rect = Rect::new(r.x, r.y + (r.h - cover) / 2.0, cover, cover);
        ui.p.glow(cover_rect, t.rounding.large, main.with_alpha(0.55), 14.0);
        match &art {
            Some(art) => ui.p.image(art_key, art, cover_rect, t.rounding.large),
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
    let centered = style != "card";
    let gap = if cover_on { t.spacing.large } else { 0.0 };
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
    let lyric = if widget.shows("lyrics") {
        sung_line(ui)
    } else {
        None
    };
    let title_h = if widget.shows("title") {
        t.font.large * 1.45
    } else {
        0.0
    };
    let mut artist_h = if widget.shows("artist") {
        t.font.normal * 1.4
    } else {
        0.0
    };
    let mut lyric_h = if lyric.is_some() {
        t.font.normal * 1.5
    } else {
        0.0
    };
    let bar_h = if widget.shows("progress") { 5.0 } else { 0.0 };
    let mut time_h = if widget.shows("time") {
        t.font.smaller * 1.5
    } else {
        0.0
    };
    let gaps = t.spacing.small * 3.0;
    // Everything must fit the card: drop the times, then the lyric line,
    // then the artist, and shrink the buttons to what is left.
    let text_h = |time_h: f32, lyric_h: f32, artist_h: f32| {
        title_h + artist_h + lyric_h + bar_h + time_h + gaps
    };
    let wanted_play = (r.h * 0.33).clamp(30.0, 56.0);
    let controls_on = widget.shows("controls");
    let needs = |text: f32| text + if controls_on { 30.0 } else { 0.0 };
    if needs(text_h(time_h, lyric_h, artist_h)) > r.h {
        time_h = 0.0;
    }
    if needs(text_h(time_h, lyric_h, artist_h)) > r.h {
        lyric_h = 0.0;
    }
    if needs(text_h(time_h, lyric_h, artist_h)) > r.h {
        artist_h = 0.0;
    }
    let lyric = if lyric_h > 0.0 { lyric } else { None };
    let room = r.h - text_h(time_h, lyric_h, artist_h);
    let play = if controls_on {
        wanted_play.min(room).max(0.0)
    } else {
        0.0
    };
    let controls_h = if play >= 24.0 { play } else { 0.0 };
    let button = play * 0.8;
    let total = text_h(time_h, lyric_h, artist_h) + controls_h;
    let mut y = if style == "cover" {
        (r.bottom() - total).max(r.y)
    } else {
        r.y + (r.h - total).max(0.0) / 2.0
    };
    let align = |style: TextStyle| if centered { style.center() } else { style };
    if title_h > 0.0 {
        ui.p.text(
            &title,
            Rect::new(x, y, w, title_h),
            align(TextStyle::new(t.font.large).weight(650.0)),
            p.on_surface,
        );
        y += title_h;
    }
    if artist_h > 0.0 {
        ui.p.text(
            &artist,
            Rect::new(x, y, w, artist_h),
            align(TextStyle::new(t.font.normal).weight(500.0)),
            main,
        );
        y += artist_h;
    }
    if let Some((line, _)) = &lyric {
        ui.p.text(
            line,
            Rect::new(x, y, w, lyric_h),
            align(TextStyle::new(t.font.normal)),
            p.on_surface_variant,
        );
        y += lyric_h;
    }
    y += t.spacing.small;
    let timeline = track.as_ref().and_then(|t| t.timeline);
    let (position, duration) = timeline.map_or((0.0, 0.0), |timeline| {
        (
            timeline.position_at(Instant::now()).as_secs_f32(),
            timeline.duration.as_secs_f32(),
        )
    });
    let done = if duration > 0.0 {
        (position / duration).clamp(0.0, 1.0)
    } else {
        0.0
    };
    if bar_h > 0.0 {
        let bar = Rect::new(x, y, w, bar_h);
        ui.p.rect(bar, bar_h / 2.0, p.on_surface.with_alpha(0.15));
        let filled = (bar.w * done).max(bar_h);
        ui.p.rect_gradient(
            Rect::new(bar.x, bar.y, filled, bar_h),
            bar_h / 2.0,
            main,
            p.secondary,
        );
        ui.p.circle(bar.x + filled, bar.y + bar_h / 2.0, bar_h * 1.3, main);
        y += bar_h + t.spacing.small;
    }
    if time_h > 0.0 && duration > 0.0 {
        let style = TextStyle::new(t.font.smaller);
        ui.p.text(
            &format_time(position),
            Rect::new(x, y, w / 2.0, time_h),
            style,
            p.on_surface_variant,
        );
        let total_text = format_time(duration);
        let (tw, _) = ui.p.measure(&total_text, style);
        ui.p.text(
            &total_text,
            Rect::new(x + w - tw, y, tw, time_h),
            style,
            p.on_surface_variant,
        );
    }
    y += time_h + t.spacing.small;
    if controls_h > 0.0 {
        let playing = track.as_ref().is_some_and(|t| t.playing);
        let row = button * 2.0 + play + t.spacing.medium * 2.0;
        let mut bx = if centered { x + (w - row) / 2.0 } else { x };
        let controls = [
            (
                icons::SKIP_PREVIOUS,
                Control::Previous,
                track.as_ref().is_some_and(|t| t.previous),
                button,
            ),
            (
                if playing {
                    icons::PAUSE
                } else {
                    icons::PLAY_ARROW
                },
                Control::PlayPause,
                track.as_ref().is_some_and(|t| t.toggle),
                play,
            ),
            (
                icons::SKIP_NEXT,
                Control::Next,
                track.as_ref().is_some_and(|t| t.next),
                button,
            ),
        ];
        for (glyph, control, enabled, size) in controls {
            let b = Rect::new(bx, y + (play - size) / 2.0, size, size);
            let is_play = control == Control::PlayPause;
            if is_play && enabled {
                ui.p.glow(b, size / 2.0, main.with_alpha(0.6), 10.0);
            }
            let (bg, fg) = if is_play {
                (Some(main), on_main)
            } else {
                (None, p.on_surface)
            };
            if enabled {
                ui.icon_button(b, glyph, size * 0.55, 1.0, bg, fg, Action::Media(control));
            } else {
                let (cx, cy) = b.center();
                ui.p.icon(glyph, cx, cy, size * 0.55, 1.0, p.outline);
            }
            bx += size + t.spacing.medium;
        }
    }
}

// ---- lyrics --------------------------------------------------------------

fn lyrics(ui: &mut Ui, widget: &Widget, r: Rect) {
    let t = *ui.t;
    let p = *ui.pal;
    let (main, _, _) = accent(ui, widget);
    let track = ui.state.media.clone();
    let mut y = r.y;
    if widget.shows("title")
        && let Some(track) = &track
    {
        let head = t.font.smaller * 1.6;
        let label = if track.artist.is_empty() {
            track.title.clone()
        } else {
            format!("{} · {}", track.title, track.artist)
        };
        ui.p.text(
            &label,
            Rect::new(r.x, y, r.w, head),
            TextStyle::new(t.font.smaller).weight(500.0).center(),
            p.on_surface_variant,
        );
        y += head;
    }
    let area = Rect::new(r.x, y, r.w, r.bottom() - y);
    let Some((line, next)) = sung_line(ui) else {
        let note = if track.is_none() {
            text().nothing_playing
        } else {
            crate::strings::word("nothing_lyrics")
        };
        ui.p.text(
            note,
            area,
            TextStyle::new(t.font.normal).center(),
            p.on_surface_variant,
        );
        return;
    };
    let size = (area.h * 0.3).clamp(14.0, 34.0);
    let strong = TextStyle::new(size).weight(650.0).center();
    match next {
        Some(next) if widget.style != "single" => {
            let first = Rect::new(area.x, area.y, area.w, area.h * 0.58);
            ui.p.text_gradient(&line, first, strong, main, p.secondary);
            ui.p.text(
                &next,
                Rect::new(area.x, first.bottom(), area.w, area.h - first.h),
                TextStyle::new(size * 0.7).center(),
                p.on_surface_variant.with_alpha(0.75),
            );
        }
        _ => ui.p.text_gradient(&line, area, strong, main, p.secondary),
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
    let names = [
        s.w_clock,
        s.w_music,
        crate::strings::word("lyrics"),
        s.w_calendar,
        s.w_notes,
        s.w_system,
    ];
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

/// Whether `r` comes closer than a small gap to any of `others`: widgets
/// never sit on top of each other.
pub fn overlaps(r: Rect, others: &[Rect]) -> bool {
    let gap = GRID / 2.0;
    others.iter().any(|o| {
        r.x < o.right() + gap
            && r.right() + gap > o.x
            && r.y < o.bottom() + gap
            && r.bottom() + gap > o.y
    })
}

/// The place nearest `want` (same size, inside `bounds`) that touches none
/// of `others`, searched outwards on the grid.
pub fn free_spot(want: Rect, bounds: Rect, others: &[Rect]) -> Option<Rect> {
    let fit = |x: f32, y: f32| {
        Rect::new(
            x.clamp(bounds.x, (bounds.right() - want.w).max(bounds.x)),
            y.clamp(bounds.y, (bounds.bottom() - want.h).max(bounds.y)),
            want.w,
            want.h,
        )
    };
    let first = fit(want.x, want.y);
    if !overlaps(first, others) {
        return Some(first);
    }
    let step = GRID * 2.0;
    let rings = (bounds.w.max(bounds.h) / step).ceil() as i32;
    for k in 1..=rings {
        let mut best: Option<(f32, Rect)> = None;
        for dx in -k..=k {
            for dy in -k..=k {
                if dx.abs() != k && dy.abs() != k {
                    continue;
                }
                let r = fit(want.x + dx as f32 * step, want.y + dy as f32 * step);
                if overlaps(r, others) {
                    continue;
                }
                let d = (r.x - want.x).powi(2) + (r.y - want.y).powi(2);
                if best.is_none_or(|(bd, _)| d < bd) {
                    best = Some((d, r));
                }
            }
        }
        if let Some((_, r)) = best {
            return Some(r);
        }
    }
    None
}

/// Cells of a `cols`×`rows` icon grid that widgets cover: icons never sit
/// behind a widget. Cells are numbered column by column.
pub fn blocked_cells(origin: (f32, f32), cols: u32, rows: u32, widgets: &[Rect]) -> Vec<bool> {
    let mut blocked = vec![false; (cols * rows) as usize];
    for c in 0..cols {
        for r in 0..rows {
            let cell = Rect::new(
                origin.0 + c as f32 * CELL.0,
                origin.1 + r as f32 * CELL.1,
                CELL.0,
                CELL.1,
            )
            .inset(6.0);
            blocked[(c * rows + r) as usize] = widgets.iter().any(|w| {
                cell.x < w.right()
                    && cell.right() > w.x
                    && cell.y < w.bottom()
                    && cell.bottom() > w.y
            });
        }
    }
    blocked
}

/// The free cell nearest `want` (column, row), if any.
pub fn nearest_free(want: (u32, u32), rows: u32, free: &[bool]) -> Option<(u32, u32)> {
    (0..free.len() as u32)
        .filter(|&n| free[n as usize])
        .map(|n| (n / rows, n % rows))
        .min_by_key(|&(c, r)| {
            let dc = i64::from(c) - i64::from(want.0);
            let dr = i64::from(r) - i64::from(want.1);
            // Prefer staying in the same column, as a list would.
            dc * dc * 4 + dr * dr
        })
}

/// Where each icon goes: its saved cell when free; else, if it had one,
/// the free cell nearest it (a widget took its place); else the first free
/// cell, column by column as Windows fills them.
pub fn place_icons(
    cols: u32,
    rows: u32,
    blocked: &[bool],
    saved: &[Option<(u32, u32)>],
) -> Vec<Option<(u32, u32)>> {
    let mut free: Vec<bool> = blocked.iter().map(|b| !b).collect();
    let mut cells: Vec<Option<(u32, u32)>> = vec![None; saved.len()];
    let fits = |c: u32, r: u32| c < cols && r < rows;
    for (i, cell) in saved.iter().enumerate() {
        if let Some((c, r)) = *cell
            && fits(c, r)
            && free[(c * rows + r) as usize]
        {
            free[(c * rows + r) as usize] = false;
            cells[i] = Some((c, r));
        }
    }
    for (i, cell) in saved.iter().enumerate() {
        if cells[i].is_some() {
            continue;
        }
        let spot = match *cell {
            Some((c, r)) => nearest_free((c.min(cols - 1), r.min(rows - 1)), rows, &free),
            None => (0..free.len() as u32)
                .find(|&n| free[n as usize])
                .map(|n| (n / rows, n % rows)),
        };
        if let Some((c, r)) = spot {
            free[(c * rows + r) as usize] = false;
            cells[i] = Some((c, r));
        }
    }
    cells
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_keep_out_of_widgets() {
        // A 3×3 grid; a widget covers the middle column.
        let widget = Rect::new(CELL.0, 0.0, CELL.0, CELL.1 * 3.0);
        let blocked = blocked_cells((0.0, 0.0), 3, 3, &[widget]);
        assert_eq!(
            blocked,
            [false, false, false, true, true, true, false, false, false]
        );
        // One icon saved in the middle column moves next to it; one saved
        // freely stays; a new one takes the first free cell.
        let cells = place_icons(3, 3, &blocked, &[Some((1, 1)), Some((2, 2)), None]);
        assert_eq!(cells[1], Some((2, 2)));
        assert!(matches!(cells[0], Some((c, 1)) if c != 1));
        assert_eq!(cells[2], Some((0, 0)));
    }

    #[test]
    fn widgets_find_room_beside_each_other() {
        let bounds = Rect::new(0.0, 0.0, 1000.0, 600.0);
        let other = Rect::new(100.0, 100.0, 300.0, 150.0);
        let want = Rect::new(150.0, 120.0, 200.0, 100.0);
        assert!(overlaps(want, &[other]));
        let spot = free_spot(want, bounds, &[other]);
        assert!(spot.is_some_and(|spot| !overlaps(spot, &[other])
            && spot.right() <= bounds.right()
            && spot.bottom() <= bounds.bottom()));
        // Already free: it stays.
        let free = Rect::new(600.0, 300.0, 100.0, 100.0);
        assert_eq!(free_spot(free, bounds, &[other]), Some(free));
    }

    #[test]
    fn widgets_touching_cells_do_not_block_them() {
        let widget = Rect::new(CELL.0, 0.0, CELL.0, CELL.1);
        let blocked = blocked_cells((0.0, 0.0), 3, 1, &[widget]);
        assert_eq!(blocked, [false, true, false]);
    }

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
