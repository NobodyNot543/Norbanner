//! Full-screen moments: the intro while the shell starts and the "Game
//! Over" while the computer shuts down. Each can be turned off in Settings
//! → Appearance → Animations.
//!
//! Intro: on black, streaks of light fall like meteors from every side
//! into the middle, where Norbanner's logo lights up; light rays turn out
//! of it, the whole screen flashes and fades away to the shell.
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
pub const INTRO: f32 = 3.2;
/// How long the Game Over lasts before the computer shuts down.
pub const OUTRO: f32 = 3.4;

/// What fills the screen, and since when.
#[derive(Clone, Copy, Debug)]
pub enum Overlay {
    Intro(Instant),
    Outro(Instant),
}

impl Overlay {
    /// Seconds since it started.
    pub fn elapsed(self, now: Instant) -> f32 {
        let (Self::Intro(start) | Self::Outro(start)) = self;
        now.saturating_duration_since(start).as_secs_f32()
    }

    pub fn length(self) -> f32 {
        match self {
            Self::Intro(_) => INTRO,
            Self::Outro(_) => OUTRO,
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
        Overlay::Outro(_) => outro(ui, r, t),
    }
}

fn intro(ui: &mut Ui, r: Rect, t: f32) {
    let pal = *ui.pal;
    let (cx, cy) = r.center();
    let s = r.w.min(r.h);
    // Everything fades away to the shell at the end.
    let fade = 1.0 - ramp(t, 2.45, INTRO);
    if fade <= 0.0 {
        return;
    }
    ui.p.rect(r, 0.0, Color::rgba(0.01, 0.01, 0.025, fade));

    // A glow gathering in the middle as the meteors arrive.
    let gather = ramp(t, 0.3, 1.6) * fade;
    let core = s * (0.05 + 0.12 * gather);
    ui.p.glow(
        Rect::new(cx - core, cy - core, core * 2.0, core * 2.0),
        core,
        pal.primary.with_alpha(0.35 * gather),
        s * 0.12,
    );

    // Meteors: from every side into the middle, faster as they come.
    let colours = [pal.primary, pal.tertiary, Color::rgba(1.0, 1.0, 1.0, 1.0)];
    for i in 0..40u32 {
        let delay = 0.05 + rnd(i, 1) * 1.1;
        let length = 0.55 + rnd(i, 2) * 0.45;
        let p = (t - delay) / length;
        if !(0.0..1.0).contains(&p) {
            continue;
        }
        let angle = rnd(i, 3) * TAU;
        let (dx, dy) = (angle.cos(), angle.sin());
        let from = s * (0.75 + rnd(i, 4) * 0.5);
        let eased = p * p;
        let head = (
            cx + dx * from * (1.0 - eased),
            cy + dy * from * (1.0 - eased),
        );
        let tail_len = s * (0.06 + 0.2 * p);
        let tail = (head.0 + dx * tail_len, head.1 + dy * tail_len);
        let colour = colours[(i % 3) as usize];
        let alpha = fade * (1.0 - (p - 0.85).max(0.0) / 0.15);
        let width = 1.5 + rnd(i, 5) * 2.5;
        ui.p.line(tail, head, width * 2.5, colour.with_alpha(0.12 * alpha));
        ui.p.line(tail, head, width, colour.with_alpha(0.75 * alpha));
        ui.p.circle(head.0, head.1, width * 1.6, colour.with_alpha(alpha));
        ui.p.circle(head.0, head.1, width * 4.0, colour.with_alpha(0.15 * alpha));
    }

    // Rays turning out of the logo once it is lit.
    let rays = ramp(t, 1.35, 1.9) * (1.0 - ramp(t, 2.3, 2.9)) * fade;
    if rays > 0.0 {
        for i in 0..18u32 {
            let angle = i as f32 / 18.0 * TAU + t * 0.35 + rnd(i, 6) * 0.2;
            let reach = s * (0.25 + 0.55 * rnd(i, 7)) * (0.6 + 0.4 * rays);
            let (dx, dy) = (angle.cos(), angle.sin());
            let start = s * 0.09;
            ui.p.line(
                (cx + dx * start, cy + dy * start),
                (cx + dx * reach, cy + dy * reach),
                2.0 + 3.0 * rnd(i, 8),
                Color::rgba(1.0, 1.0, 1.0, 0.14 * rays),
            );
        }
    }

    // The logo, growing in as the light gathers, with its name under it.
    let shown = ramp(t, 0.9, 1.5) * fade;
    if shown > 0.0 {
        let side = s * 0.17 * (0.75 + 0.25 * shown + 0.05 * ramp(t, 1.9, 2.5));
        let logo = Rect::new(cx - side / 2.0, cy - side / 2.0, side, side);
        ui.p.glow(
            logo,
            side / 2.0,
            pal.primary.with_alpha(0.55 * shown),
            s * 0.06,
        );
        ui.p.faded(shown, |p| match ui.state.logo.clone() {
            Some(image) => p.image_fit(image_key(&format!("logo:{}", image.width)), &image, logo),
            None => p.icon(icons::DEPLOYED_CODE, cx, cy, side * 0.8, 1.0, pal.primary),
        });
        let name = ramp(t, 1.3, 1.8) * fade;
        let size = s * 0.04;
        ui.p.text_gradient(
            "NORBANNER",
            Rect::new(r.x, logo.bottom() + s * 0.03, r.w, size * 1.6),
            TextStyle::new(size).weight(850.0).center(),
            pal.primary.with_alpha(name),
            pal.tertiary.with_alpha(name),
        );
    }

    // The flash: the whole screen lights up, then gives way.
    let flash = ramp(t, 1.85, 2.05) * (1.0 - ramp(t, 2.05, 2.75));
    if flash > 0.0 {
        let tint = pal.primary_container;
        ui.p.rect(
            r,
            0.0,
            Color::rgba(
                0.85 + 0.15 * tint.r,
                0.85 + 0.15 * tint.g,
                0.85 + 0.15 * tint.b,
                0.88 * flash,
            ),
        );
    }
}

fn outro(ui: &mut Ui, r: Rect, t: f32) {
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
            word("shutting_down"),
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
