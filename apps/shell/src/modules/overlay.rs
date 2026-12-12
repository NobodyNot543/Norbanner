//! Full-screen moments: the intro while the shell starts and the "Game
//! Over" while the computer shuts down or sleeps. Each can be turned off in Settings
//! → Appearance → Animations.
//!
//! Intro: on black, streaks of light race like meteors from every side
//! into the middle; when they hit, colour bursts out and floods the whole
//! screen, Norbanner's logo pops out of it, and it all gives way to the
//! shell.
//!
//! Game Over: the screen goes black and "GAME OVER" appears through
//! interference (colour split, slices that jump sideways, scan lines and
//! noise), then it switches off like an old tube: a bright line, a dot,
//! black.

use std::{f32::consts::TAU, time::Instant};

use norbanner_core::geom::Rect;
use norbanner_theme::Color;

use crate::{icons, render::paint::TextStyle, state::image_key, strings::word, ui::Ui};

/// How long the intro lasts, in seconds.
pub const INTRO: f32 = 2.4;
/// How long the Game Over lasts before shutdown or sleep.
pub const OUTRO: f32 = 3.4;

/// What fills the screen, and since when.
#[derive(Clone, Copy, Debug)]
pub enum Overlay {
    Intro(Instant),
    Outro(Instant),
    Sleep(Instant),
}

impl Overlay {
    /// Seconds since it started.
    pub fn elapsed(self, now: Instant) -> f32 {
        let (Self::Intro(start) | Self::Outro(start) | Self::Sleep(start)) = self;
        now.saturating_duration_since(start).as_secs_f32()
    }

    pub fn length(self) -> f32 {
        match self {
            Self::Intro(_) => INTRO,
            Self::Outro(_) | Self::Sleep(_) => OUTRO,
        }
    }

    pub fn done(self, now: Instant) -> bool {
        self.elapsed(now) >= self.length()
    }
}

/// A stable pseudo-random number in 0–1 for `(i, salt)`.
fn rnd(i: u32, salt: u32) -> f32 {
    let mut h = i
        .wrapping_mul(0x9e37_79b9)
        .wrapping_add(salt.wrapping_mul(0x85eb_ca6b));
    h ^= h >> 16;
    h = h.wrapping_mul(0x7feb_352d);
    h ^= h >> 15;
    h = h.wrapping_mul(0x846c_a68b);
    h ^= h >> 16;
    (h & 0xff_ffff) as f32 / 16_777_215.0
}

/// 0 before `from`, 1 after `to`, smooth between.
fn ramp(t: f32, from: f32, to: f32) -> f32 {
    let x = ((t - from) / (to - from)).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

pub fn draw(ui: &mut Ui, r: Rect, overlay: Overlay, now: Instant) {
    let t = overlay.elapsed(now);
    match overlay {
        Overlay::Intro(_) => intro(ui, r, t),
        Overlay::Outro(_) => outro(ui, r, t, "shutting_down"),
        Overlay::Sleep(_) => outro(ui, r, t, "going_to_sleep"),
    }
}

/// When the meteors hit the logo.
const IMPACT: f32 = 1.0;

/// 1 − (1 − x)³: fast, then settling.
fn out_cubic(x: f32) -> f32 {
    1.0 - (1.0 - x.clamp(0.0, 1.0)).powi(3)
}

fn intro(ui: &mut Ui, r: Rect, t: f32) {
    let pal = *ui.pal;
    let logo_image = ui.state.logo.clone();
    let (cx, cy) = r.center();
    let s = r.w.min(r.h);
    let reach = (r.w * r.w + r.h * r.h).sqrt() * 0.5;
    // Everything gives way to the shell once the colour has filled it.
    let fade = 1.0 - ramp(t, 1.45, INTRO);
    if fade <= 0.0 {
        return;
    }
    let white = Color::rgba(1.0, 1.0, 1.0, 1.0);
    ui.p.faded(fade, |p| {
        p.rect(r, 0.0, Color::rgba(0.0, 0.0, 0.0, 1.0));

        // Meteors: from every side, faster and faster, all into the middle
        // at the same moment.
        let colours = [pal.primary, pal.tertiary, white];
        for i in 0..44u32 {
            let start = rnd(i, 1) * 0.4;
            let arrive = IMPACT - rnd(i, 2) * 0.08;
            let k = (t - start) / (arrive - start);
            if !(0.0..1.0).contains(&k) {
                continue;
            }
            let angle = rnd(i, 3) * TAU;
            let (dx, dy) = (angle.cos(), angle.sin());
            let away = reach * (0.9 + rnd(i, 4) * 0.6) * (1.0 - k.powf(2.4));
            let head = (cx + dx * away, cy + dy * away);
            let tail_len = s * (0.04 + 0.32 * k * k);
            let tail = (head.0 + dx * tail_len, head.1 + dy * tail_len);
            let colour = colours[(i % 3) as usize];
            let alpha = ramp(k, 0.0, 0.15);
            let width = 1.2 + rnd(i, 5) * 2.2;
            p.line(tail, head, width * 3.0, colour.with_alpha(0.15 * alpha));
            p.line(tail, head, width, colour.with_alpha(0.85 * alpha));
            p.circle(head.0, head.1, width * 1.4, white.with_alpha(alpha));
        }
        // The point they all race to, brightening as they come.
        let coming = ramp(t, 0.5, IMPACT);
        if t < IMPACT {
            p.circle(
                cx,
                cy,
                s * (0.003 + 0.01 * coming),
                white.with_alpha(0.3 + 0.7 * coming),
            );
        }

        let since = t - IMPACT;
        if since < 0.0 {
            return;
        }
        // Boom: colour bursts out of the middle and floods the screen.
        let burst = out_cubic(since / 0.55);
        let radius = reach * 2.4 * burst;
        p.radial(
            cx,
            cy,
            radius,
            &[
                (0.0, white),
                (0.12, pal.primary_container),
                (0.35, pal.primary),
                (0.65, pal.tertiary),
                (0.85, pal.secondary.with_alpha(0.7)),
                (1.0, pal.secondary.with_alpha(0.0)),
            ],
        );
        // A second, later wave of the other accent, so the colour moves.
        let wave = out_cubic((since - 0.12) / 0.6);
        if wave > 0.0 {
            p.radial(
                cx,
                cy,
                reach * 2.0 * wave,
                &[
                    (0.0, pal.tertiary.with_alpha(0.0)),
                    (0.55, pal.tertiary.with_alpha(0.45)),
                    (0.8, pal.primary.with_alpha(0.3)),
                    (1.0, pal.primary.with_alpha(0.0)),
                ],
            );
        }
        // The white-hot heart of the hit.
        let heat = 1.0 - ramp(since, 0.05, 0.4);
        if heat > 0.0 {
            p.radial(
                cx,
                cy,
                s * (0.1 + 0.5 * burst),
                &[(0.0, white.with_alpha(heat)), (1.0, white.with_alpha(0.0))],
            );
        }
        // The shock wave.
        let ring = since / 0.5;
        if ring < 1.0 {
            p.arc(
                cx,
                cy,
                reach * 1.3 * out_cubic(ring),
                0.0,
                TAU,
                s * 0.02 * (1.0 - ring) + 1.0,
                white.with_alpha(0.8 * (1.0 - ring)),
            );
        }
        // Sparks thrown out of it.
        let flight = since / 0.8;
        if flight < 1.0 {
            for i in 0..70u32 {
                let angle = rnd(i, 9) * TAU;
                let (dx, dy) = (angle.cos(), angle.sin());
                let far = s * (0.15 + 0.9 * rnd(i, 10)) * out_cubic(flight);
                let head = (cx + dx * far, cy + dy * far);
                let trail = s * 0.05 * (1.0 - flight);
                let tail = (head.0 - dx * trail, head.1 - dy * trail);
                let colour = colours[(i % 3) as usize];
                p.line(
                    tail,
                    head,
                    1.0 + 2.0 * rnd(i, 11),
                    colour.with_alpha(1.0 - flight),
                );
            }
        }
        // The logo, popping out of the hit: too big, then settling.
        let pop = since / 0.35;
        let scale = if pop < 1.0 {
            0.4 + 0.8 * out_cubic(pop)
        } else {
            1.2 - 0.2 * out_cubic((since - 0.35) / 0.3)
        };
        let side = s * 0.2 * scale;
        let logo = Rect::new(cx - side / 2.0, cy - side / 2.0, side, side);
        p.radial(
            cx,
            cy,
            side * 1.1,
            &[(0.0, white.with_alpha(0.55)), (1.0, white.with_alpha(0.0))],
        );
        p.faded(ramp(since, 0.0, 0.08), |p| match &logo_image {
            Some(image) => p.image_fit(image_key(&format!("logo:{}", image.width)), image, logo),
            None => p.icon(icons::DEPLOYED_CODE, cx, cy, side * 0.8, 1.0, white),
        });
    });
}

fn outro(ui: &mut Ui, r: Rect, t: f32, status: &str) {
    let (cx, cy) = r.center();
    let s = r.w.min(r.h);
    let black = ramp(t, 0.0, 0.35);
    ui.p.rect(r, 0.0, Color::rgba(0.0, 0.0, 0.0, black));
    if black < 0.99 {
        return;
    }
    // Interference changes about sixteen times a second.
    let tick = (t * 16.0) as u32;
    let glitching = rnd(tick, 2) > 0.55;
    let size = s * 0.13;
    let text_rect = Rect::new(r.x, cy - size * 0.75, r.w, size * 1.5);
    let style = TextStyle::new(size).weight(900.0).center();
    // The tube switches off after the words.
    let off = ramp(t, 2.55, 2.85);
    let shown = ramp(t, 0.35, 0.65) * (1.0 - off);
    // Flickers while it settles.
    let flicker = if t < 1.0 && rnd(tick, 3) < 0.35 {
        0.25
    } else {
        1.0
    };
    let alpha = shown * flicker;
    if alpha > 0.0 {
        let jump = if glitching {
            (rnd(tick, 1) - 0.5) * s * 0.025
        } else {
            0.0
        };
        let split = s * if glitching { 0.009 } else { 0.004 };
        let at = |dx: f32| text_rect.offset(dx + jump, 0.0);
        ui.p.text(
            "GAME OVER",
            at(-split),
            style,
            Color::rgba(1.0, 0.1, 0.25, 0.75 * alpha),
        );
        ui.p.text(
            "GAME OVER",
            at(split),
            style,
            Color::rgba(0.1, 0.9, 1.0, 0.75 * alpha),
        );
        ui.p.text(
            "GAME OVER",
            at(0.0),
            style,
            Color::rgba(1.0, 1.0, 1.0, alpha),
        );
        // Slices of the words that jump sideways.
        if glitching {
            for j in 0..3u32 {
                let band_h = size * (0.06 + 0.12 * rnd(tick, 10 + j));
                let band_y = text_rect.y + rnd(tick, 20 + j) * (text_rect.h - band_h);
                let band = Rect::new(r.x, band_y, r.w, band_h);
                let shift = (rnd(tick, 30 + j) - 0.5) * s * 0.08;
                ui.p.clip(band);
                ui.p.rect(band, 0.0, Color::rgba(0.0, 0.0, 0.0, 1.0));
                ui.p.text(
                    "GAME OVER",
                    text_rect.offset(shift, 0.0),
                    style,
                    Color::rgba(1.0, 1.0, 1.0, alpha),
                );
                ui.p.unclip();
            }
        }
        // What is happening, small, under the words.
        let small = s * 0.022;
        ui.p.text(
            word(status),
            Rect::new(r.x, text_rect.bottom() + s * 0.02, r.w, small * 1.6),
            TextStyle::new(small).weight(600.0).center(),
            Color::rgba(1.0, 1.0, 1.0, 0.55 * alpha),
        );
        // Noise.
        for k in 0..36u32 {
            let w = s * (0.004 + 0.03 * rnd(tick * 64 + k, 40));
            let h = s * 0.003;
            ui.p.rect(
                Rect::new(
                    r.x + rnd(tick * 64 + k, 41) * r.w,
                    r.y + rnd(tick * 64 + k, 42) * r.h,
                    w,
                    h,
                ),
                0.0,
                Color::rgba(1.0, 1.0, 1.0, 0.08 + 0.25 * rnd(tick * 64 + k, 43)),
            );
        }
    }
    // Scan lines over everything while the words show.
    if shown > 0.0 {
        let mut y = r.y;
        while y < r.bottom() {
            ui.p.rect(
                Rect::new(r.x, y, r.w, 1.0),
                0.0,
                Color::rgba(0.0, 0.0, 0.0, 0.35 * shown),
            );
            y += 4.0;
        }
    }
    // Switching off: a bright line that narrows to a dot, then black.
    let line_in = ramp(t, 2.55, 2.75);
    if line_in > 0.0 {
        let narrow = ramp(t, 2.8, 3.1);
        let gone = ramp(t, 3.1, 3.3);
        let w = r.w * (1.0 - narrow) + s * 0.01;
        let h = size * (1.0 - line_in) + 3.0;
        let glow = Color::rgba(0.8, 0.95, 1.0, 1.0 - gone);
        let bar = Rect::new(cx - w / 2.0, cy - h / 2.0, w, h);
        ui.p.glow(bar, h / 2.0, glow.with_alpha(0.6 * (1.0 - gone)), s * 0.02);
        ui.p.rect(bar, h / 2.0, glow);
    }
}
