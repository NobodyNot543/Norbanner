//! "Beautiful" lyrics, for the desktop's lyrics widget and the lyrics
//! island: each word is swept by a soft edge of light as it is sung,
//! lifting, growing a little and glowing, then settling; long words are
//! emphasised; lines scroll smoothly, the ones around dimmer the farther
//! they are; pauses show three dots that fill and breathe; behind it all
//! the cover's colours turn slowly.
//!
//! Everything is worked out from the song's position at each frame, so
//! nothing is kept between frames.

use std::{f32::consts::PI, time::Duration};

use norbanner_core::{
    geom::Rect,
    lyrics::{Line, index_at},
};
use norbanner_theme::Color;

use crate::{render::paint::TextStyle, state, ui::Ui};

/// A word and when it is sung, in seconds.
struct Timed {
    text: String,
    begin: f32,
    end: f32,
}

/// A word laid out: which word, its row and its x within the row.
struct Placed {
    word: usize,
    row: usize,
    x: f32,
    w: f32,
}

/// Words held at least this long are emphasised (more lift and glow).
const EMPHASIS: f32 = 1.0;

fn words_of(line: &Line, next_at: Option<Duration>) -> Vec<Timed> {
    let mut words = Vec::new();
    let mut start = 0;
    for (k, word) in line.words.iter().enumerate() {
        let text = line
            .text
            .get(start..word.end)
            .unwrap_or_default()
            .trim()
            .to_string();
        start = word.end;
        let begin = word.at.as_secs_f32();
        let end = line
            .words
            .get(k + 1)
            .map(|w| w.at.as_secs_f32())
            .or_else(|| next_at.map(|n| n.as_secs_f32()))
            .unwrap_or(begin + 0.8)
            .clamp(begin + 0.05, begin + 3.0);
        if !text.is_empty() {
            words.push(Timed { text, begin, end });
        }
    }
    if words.is_empty() && !line.text.trim().is_empty() {
        let at = line.at.as_secs_f32();
        words = line
            .text
            .split_whitespace()
            .map(|w| Timed {
                text: w.to_string(),
                begin: at,
                end: at + 0.4,
            })
            .collect();
    }
    words
}

/// Lays words in rows no wider than `width`; returns them, the number of
/// rows and each row's width.
fn flow(
    ui: &mut Ui,
    words: &[Timed],
    width: f32,
    style: TextStyle,
) -> (Vec<Placed>, usize, Vec<f32>) {
    let space = style.size * 0.28;
    let mut placed = Vec::new();
    let mut widths = vec![0.0_f32];
    let mut row = 0;
    for (i, word) in words.iter().enumerate() {
        let (w, _) = ui.p.measure(&word.text, style);
        let lead = if widths[row] > 0.0 { space } else { 0.0 };
        if widths[row] > 0.0 && widths[row] + lead + w > width {
            row += 1;
            widths.push(0.0);
        }
        let lead = if widths[row] > 0.0 { space } else { 0.0 };
        let x = widths[row] + lead;
        widths[row] = x + w;
        placed.push(Placed { word: i, row, x, w });
    }
    (placed, row + 1, widths)
}

/// The largest size (up to `max`) at which a line's words fit `rows_max`
/// rows of `width`.
fn fit(
    ui: &mut Ui,
    words: &[Timed],
    width: f32,
    style: TextStyle,
    max: f32,
    rows_max: usize,
) -> f32 {
    let mut size = max;
    while size > 12.0 {
        let (_, rows, _) = flow(ui, words, width, TextStyle { size, ..style });
        if rows <= rows_max {
            break;
        }
        size *= 0.92;
    }
    size.max(12.0)
}

/// How a word moves at `now` (seconds): its lift (in sizes, upwards),
/// scale and glow (0–1).
fn motion(word: &Timed, now: f32) -> (f32, f32, f32) {
    let length = word.end - word.begin;
    let strong = if length >= EMPHASIS { 1.8 } else { 1.0 };
    if now < word.begin {
        return (0.0, 1.0, 0.0);
    }
    if now < word.end {
        let p = (now - word.begin) / length;
        let rise = 1.0 - (1.0 - p).powi(3);
        let swell = (p * PI).sin();
        return (
            0.06 * strong * rise,
            1.0 + 0.03 * strong * swell,
            (0.55 * strong * swell.max(rise * 0.6)).min(1.0),
        );
    }
    // Sung: settles back down, keeping a little of the lift.
    let after = now - word.end;
    let settle = (-after * 5.0).exp();
    (
        (0.02 + 0.04 * strong * settle) * 1.0,
        1.0,
        (0.33 * strong * settle).min(1.0),
    )
}

/// Draws a line's words in `area` (rows centred, from its top), swept
/// and moving as they are sung. `active` lines move; others are plain at
/// `alpha`.
#[allow(clippy::too_many_arguments)]
fn draw_line(
    ui: &mut Ui,
    words: &[Timed],
    placed: &[Placed],
    widths: &[f32],
    area: Rect,
    style: TextStyle,
    now: f32,
    active: bool,
    alpha: f32,
) {
    let p = *ui.pal;
    let line_h = style.size * 1.3;
    let lit = p.on_surface;
    let dim = p.on_surface.with_alpha(0.32);
    for spot in placed {
        let word = &words[spot.word];
        let x = area.x + (area.w - widths[spot.row]) / 2.0 + spot.x;
        let y = area.y + spot.row as f32 * line_h;
        let rect = Rect::new(x, y, spot.w + 2.0, line_h);
        if !active {
            let colour = if now >= word.end { lit } else { dim };
            ui.p.text(&word.text, rect, style, colour.with_alpha(colour.a * alpha));
            continue;
        }
        let (lift, scale, glow) = motion(word, now);
        let rect = Rect::new(rect.x, rect.y - lift * style.size, rect.w, rect.h);
        let (cx, cy) = rect.center();
        ui.p.scaled(scale, cx, cy, |painter| {
            if glow > 0.01 {
                let halo = Rect::new(
                    rect.x - 2.0,
                    cy - style.size * 0.45,
                    rect.w + 4.0,
                    style.size * 0.9,
                );
                painter.glow(
                    halo,
                    style.size * 0.4,
                    lit.with_alpha(0.28 * glow),
                    style.size * (0.35 + 0.4 * glow),
                );
            }
            if now >= word.end {
                painter.text(&word.text, rect, style, lit);
            } else if now < word.begin {
                painter.text(&word.text, rect, style, dim);
            } else {
                // A soft edge of light runs across the word.
                let p = (now - word.begin) / (word.end - word.begin);
                let edge = rect.x + rect.w * (-0.25 + 1.25 * p);
                let feather = rect.w * 0.25 + 6.0;
                painter.text_sweep(&word.text, rect, style, (edge - feather, edge), lit, dim);
            }
        });
    }
}

/// Three dots that fill one after another through a pause, breathing.
fn interlude(ui: &mut Ui, cx: f32, cy: f32, size: f32, progress: f32, time: f32) {
    let p = *ui.pal;
    let breath = 1.0 + 0.12 * (time * 3.2).sin();
    let gap = size * 0.9;
    for i in 0..3 {
        let fill = ((progress * 3.0) - i as f32).clamp(0.0, 1.0);
        let x = cx + (i as f32 - 1.0) * gap;
        let r = size * 0.22 * breath * (0.85 + 0.15 * fill);
        ui.p.circle(x, cy, r, p.on_surface.with_alpha(0.25 + 0.75 * fill));
        if fill > 0.0 {
            ui.p.glow(
                Rect::new(x - r, cy - r, r * 2.0, r * 2.0),
                r,
                p.on_surface.with_alpha(0.25 * fill),
                r,
            );
        }
    }
}

/// The cover's colours, blurred and slowly turning, behind the lyrics.
pub fn backdrop(ui: &mut Ui, card: Rect, radius: f32, time: f32) {
    let Some((id, wash)) = ui.state.ambient.clone() else {
        return;
    };
    let key = state::image_key(&format!("ambient:{id}"));
    ui.p.image_turned(key, &wash, card, radius, time * 7.0, 1.6);
    ui.p.faded(0.55, |painter| {
        painter.image_turned(key, &wash, card, radius, -time * 4.5 + 90.0, 2.1);
    });
    ui.p.rect(card, radius, Color::rgba(0.0, 0.0, 0.0, 0.32));
}

/// The song's position with the user's lyrics correction, in seconds, and
/// the lyrics.
fn now_and_lines(ui: &Ui) -> Option<(f32, std::sync::Arc<Vec<Line>>)> {
    let view = ui.state.lyrics.as_ref()?;
    let timeline = ui.state.media.as_ref()?.timeline?;
    let mut position = timeline
        .position_at(std::time::Instant::now())
        .as_secs_f32();
    position += view.offset_ms as f32 / 1000.0;
    Some((position.max(0.0), view.lines.clone()))
}

/// Seconds since the shell started, for what moves on its own.
fn clock(ui: &Ui) -> f32 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    ui.now
        .duration_since(*START.get_or_init(std::time::Instant::now))
        .as_secs_f32()
}

/// The lyrics widget in the Beautiful style: the lines scrolling past, the
/// one being sung alive, over the cover's turning colours.
pub fn widget(ui: &mut Ui, card: Rect, area: Rect, radius: f32, font: &str) -> bool {
    let time = clock(ui);
    backdrop(ui, card, radius, time);
    let Some((now, lines)) = now_and_lines(ui) else {
        return false;
    };
    let style = TextStyle::new(20.0).weight(750.0).face(font);
    let size = (area.w / 15.0).clamp(16.0, 34.0);
    let style = TextStyle { size, ..style };
    let line_h = size * 1.3;
    let gap = size * 0.55;
    let position = Duration::from_secs_f32(now);
    let current = index_at(&lines, position);
    // Before the first line or in a gap: the dots, where the line will be.
    let anchor = area.y + area.h * 0.3;
    ui.p.clip(card);
    let Some(index) = current else {
        let first = lines.first().map_or(0.0, |l| l.at.as_secs_f32());
        interlude(
            ui,
            area.center().0,
            anchor + line_h / 2.0,
            size,
            (now / first.max(0.1)).clamp(0.0, 1.0),
            time,
        );
        ui.p.unclip();
        return true;
    };
    // Each line laid out once: words, places, rows, widths.
    let shown: Vec<usize> = (index.saturating_sub(2)..(index + 4).min(lines.len())).collect();
    let mut laid = Vec::new();
    for &n in &shown {
        let words = words_of(&lines[n], lines.get(n + 1).map(|l| l.at));
        let (placed, rows, widths) = flow(ui, &words, area.w, style);
        laid.push((n, words, placed, rows, widths));
    }
    let height = |rows: usize| rows.max(1) as f32 * line_h;
    // The sung line sits at the anchor; the scroll eases in from the line
    // before when it changes.
    let since = now - lines[index].at.as_secs_f32();
    let ease = 1.0 - (1.0 - (since / 0.55).clamp(0.0, 1.0)).powi(3);
    let previous_h = laid
        .iter()
        .find(|(n, ..)| *n + 1 == index)
        .map_or(0.0, |(.., rows, _)| height(*rows) + gap);
    let mut y = anchor + previous_h * (1.0 - ease);
    // Lines above the sung one, going up.
    let above: Vec<_> = laid.iter().filter(|(n, ..)| *n < index).collect();
    let mut up = y;
    for (n, words, placed, rows, widths) in above.iter().rev() {
        up -= height(*rows) + gap;
        let distance = (index - n) as f32;
        let alpha = (0.55 - 0.2 * distance).max(0.0);
        let r = Rect::new(area.x, up, area.w, height(*rows));
        draw_line(ui, words, placed, widths, r, style, now, false, alpha);
    }
    for (n, words, placed, rows, widths) in laid.iter().filter(|(n, ..)| *n >= index) {
        let r = Rect::new(area.x, y, area.w, height(*rows));
        if *n == index && lines[*n].text.trim().is_empty() {
            // An instrumental pause: the dots fill until the next line.
            let end = lines.get(n + 1).map_or(now + 1.0, |l| l.at.as_secs_f32());
            let start = lines[*n].at.as_secs_f32();
            interlude(
                ui,
                r.center().0,
                r.y + line_h / 2.0,
                size,
                (now - start) / (end - start).max(0.1),
                time,
            );
        } else {
            let distance = (n - index) as f32;
            let alpha = (0.75 - 0.2 * distance).max(0.1);
            draw_line(ui, words, placed, widths, r, style, now, *n == index, alpha);
        }
        y += height(*rows) + gap;
    }
    ui.p.unclip();
    true
}

/// The lyrics island in the Beautiful style: the line being sung, alive,
/// rising in as it starts; the dots through pauses.
pub fn island(ui: &mut Ui, inner: Rect) -> bool {
    let time = clock(ui);
    let Some((now, lines)) = now_and_lines(ui) else {
        return false;
    };
    let position = Duration::from_secs_f32(now);
    let base = TextStyle::new(16.0).weight(700.0);
    let Some(index) = index_at(&lines, position) else {
        let (cx, cy) = inner.center();
        interlude(ui, cx, cy, 16.0, 0.5, time);
        return true;
    };
    let line = &lines[index];
    if line.text.trim().is_empty() {
        let end = lines
            .get(index + 1)
            .map_or(now + 1.0, |l| l.at.as_secs_f32());
        let start = line.at.as_secs_f32();
        let (cx, cy) = inner.center();
        interlude(
            ui,
            cx,
            cy,
            16.0,
            (now - start) / (end - start).max(0.1),
            time,
        );
        return true;
    }
    let words = words_of(line, lines.get(index + 1).map(|l| l.at));
    let size = fit(ui, &words, inner.w, base, (inner.h * 0.6).min(20.0), 2);
    let style = TextStyle { size, ..base };
    let (placed, rows, widths) = flow(ui, &words, inner.w, style);
    let h = rows as f32 * size * 1.3;
    // Rises into place as the line starts.
    let since = now - line.at.as_secs_f32();
    let ease = 1.0 - (1.0 - (since / 0.4).clamp(0.0, 1.0)).powi(3);
    let r = Rect::new(
        inner.x,
        inner.y + (inner.h - h) / 2.0 + (1.0 - ease) * size,
        inner.w,
        h,
    );
    let before = ui.p.opacity;
    ui.p.opacity = before * ease;
    draw_line(ui, &words, &placed, &widths, r, style, now, true, 1.0);
    ui.p.opacity = before;
    true
}
