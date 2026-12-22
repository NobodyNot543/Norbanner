//! The one look Control Center and Notification Center share: the chosen
//! appearance variant as colours, and the geometry every control uses.

use norbanner_core::geom::Rect;
use norbanner_theme::{Color, Palette};

use crate::{actions::Action, render::paint::TextStyle, ui::Ui};

/// Corner radius of buttons, tiles and rows.
pub const RADIUS: f32 = 12.0;
/// Height of a text button and of a toolbar button's side.
pub const BUTTON: f32 = 34.0;
/// Between the sheet and the drawer's edge.
pub const INSET: f32 = 6.0;
/// Between the sheet's edge and its content.
pub const PAD: f32 = 14.0;
/// Between controls side by side or stacked.
pub const GAP: f32 = 8.0;

/// The variants the configuration may name. `theme` follows Norbanner's own.
#[cfg(test)]
const STYLES: [&str; 6] = [
    "liquidDark",
    "glassDark",
    "glassLight",
    "white",
    "neon",
    "theme",
];

#[derive(Clone, Copy, Debug)]
pub struct Look {
    /// The sheet the content lies on; `None` draws on the drawer itself.
    pub sheet: Option<Color>,
    pub sheet_line: Color,
    /// Resting buttons, tiles and rows.
    pub tile: Color,
    pub tile_line: Color,
    pub text: Color,
    pub dim: Color,
    pub accent: Color,
    pub error: Color,
    /// A soft light around the sheet.
    pub glow: Option<Color>,
}

fn luminance(c: Color) -> f32 {
    let linear = |v: f32| {
        if v <= 0.040_45 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(c.r) + 0.7152 * linear(c.g) + 0.0722 * linear(c.b)
}

/// The WCAG contrast of two opaque colours, 1 to 21.
#[must_use]
pub fn contrast(a: Color, b: Color) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// `colour`, taken towards white or black until it reads on `ground`.
fn legible(colour: Color, ground: Color) -> Color {
    let ground = Color::rgba(ground.r, ground.g, ground.b, 1.0);
    let towards: f32 = if luminance(ground) < 0.18 { 1.0 } else { 0.0 };
    // Darkened or lightened colours lose their hue: give it some back.
    let mean = (colour.r + colour.g + colour.b) / 3.0;
    let rich = |v: f32| (mean + (v - mean) * 1.8).clamp(0.0, 1.0);
    let colour = if contrast(colour, ground) >= 4.5 {
        colour
    } else {
        Color::rgba(rich(colour.r), rich(colour.g), rich(colour.b), 1.0)
    };
    let mut out = colour;
    for step in 0..=20 {
        let k = step as f32 / 20.0;
        let mix = |v: f32| v + (towards - v) * k;
        out = Color::rgba(mix(colour.r), mix(colour.g), mix(colour.b), 1.0);
        if contrast(out, ground) >= 4.5 {
            break;
        }
    }
    out
}

impl Look {
    #[must_use]
    pub fn new(style: &str, pal: &Palette) -> Self {
        let rgb = |r, g, b, a| Color::rgba(r, g, b, a);
        let white = |a| rgb(1.0, 1.0, 1.0, a);
        let ink = |a| rgb(0.05, 0.08, 0.14, a);
        // Sheet, its line, tile, tile line, text, second text.
        let (sheet, sheet_line, tile, tile_line, text, dim) = match style {
            "glassLight" => (
                rgb(0.92, 0.95, 0.98, 0.90),
                white(0.70),
                white(0.66),
                ink(0.07),
                rgb(0.08, 0.11, 0.16, 1.0),
                rgb(0.26, 0.31, 0.39, 1.0),
            ),
            "white" => (
                rgb(0.99, 0.99, 1.0, 1.0),
                ink(0.08),
                rgb(0.94, 0.95, 0.97, 1.0),
                ink(0.05),
                rgb(0.07, 0.09, 0.12, 1.0),
                rgb(0.29, 0.32, 0.37, 1.0),
            ),
            "glassDark" => (
                rgb(0.10, 0.11, 0.14, 0.88),
                white(0.12),
                white(0.07),
                white(0.06),
                rgb(0.94, 0.96, 0.99, 1.0),
                rgb(0.71, 0.75, 0.81, 1.0),
            ),
            "neon" => (
                rgb(0.025, 0.03, 0.075, 0.95),
                rgb(0.25, 0.75, 1.0, 0.55),
                rgb(0.20, 0.55, 1.0, 0.12),
                rgb(0.30, 0.70, 1.0, 0.22),
                rgb(0.92, 0.97, 1.0, 1.0),
                rgb(0.63, 0.79, 0.93, 1.0),
            ),
            "theme" => (
                pal.surface_container_low,
                pal.outline_variant.fade(0.4),
                pal.surface_container_high,
                pal.outline_variant.fade(0.3),
                pal.on_surface,
                pal.on_surface_variant,
            ),
            // liquidDark
            _ => (
                rgb(0.045, 0.055, 0.08, 0.80),
                white(0.15),
                white(0.08),
                white(0.07),
                rgb(0.95, 0.97, 1.0, 1.0),
                rgb(0.70, 0.76, 0.84, 1.0),
            ),
        };
        let ground = if style == "theme" { pal.surface } else { sheet };
        let accent = if style == "neon" {
            rgb(0.25, 0.80, 1.0, 1.0)
        } else {
            legible(pal.primary, ground)
        };
        Self {
            sheet: (style != "theme").then_some(sheet),
            sheet_line,
            tile,
            tile_line,
            text,
            dim,
            accent,
            error: legible(pal.error, ground),
            glow: (style == "neon").then(|| accent.with_alpha(0.30)),
        }
    }

    /// The sheet inside a drawer at `drawer`; the content area within it.
    pub fn sheet(&self, ui: &mut Ui<'_, '_>, drawer: Rect) -> Rect {
        let sheet = drawer.inset(INSET);
        let radius = ui.t.rounding.large_increased.max(RADIUS + 4.0);
        if let Some(fill) = self.sheet {
            if let Some(glow) = self.glow {
                ui.p.glow(sheet, radius, glow, INSET);
            }
            ui.p.rect(sheet, radius, fill);
            ui.p.outline(sheet.inset(0.5), radius, 1.0, self.sheet_line);
        }
        sheet.inset(PAD)
    }

    /// The resting, active or disabled surface of a control, with its state
    /// layer and click when it can be pressed. What is drawn is what is hit.
    pub fn control(
        &self,
        ui: &mut Ui<'_, '_>,
        rect: Rect,
        active: bool,
        accent: Color,
        action: Option<Action>,
    ) {
        let radius = RADIUS.min(rect.h / 2.0);
        let (fill, line) = if active {
            (accent.with_alpha(0.18), accent.with_alpha(0.45))
        } else {
            (self.tile, self.tile_line)
        };
        ui.p.rect(rect, radius, fill);
        ui.p.outline(rect.inset(0.5), radius, 1.0, line);
        if let Some(action) = action {
            ui.button(rect, radius, self.text, action);
        }
    }

    /// A square toolbar button holding one icon.
    pub fn icon_button(
        &self,
        ui: &mut Ui<'_, '_>,
        rect: Rect,
        glyph: char,
        colour: Color,
        action: Action,
    ) {
        self.control(ui, rect, false, self.accent, Some(action));
        let (x, y) = rect.center();
        ui.p.icon(glyph, x, y, rect.h * 0.52, 0.0, colour);
    }

    /// A text button, its label centred.
    pub fn button(
        &self,
        ui: &mut Ui<'_, '_>,
        rect: Rect,
        glyph: Option<char>,
        label: &str,
        colour: Color,
        action: Action,
    ) {
        self.control(ui, rect, false, self.accent, Some(action));
        let style = TextStyle::new(ui.t.font.small).weight(600.0);
        let (text_w, _) = ui.p.measure(label, style);
        let icon_w = if glyph.is_some() { 22.0 } else { 0.0 };
        let width = (text_w.ceil() + icon_w).min(rect.w - 12.0);
        let x = rect.x + (rect.w - width) / 2.0;
        if let Some(glyph) = glyph {
            ui.p.icon(glyph, x + 8.0, rect.y + rect.h / 2.0, 16.0, 0.0, colour);
        }
        ui.p.text(
            label,
            Rect::new(x + icon_w, rect.y, (width - icon_w).max(1.0), rect.h),
            style,
            colour,
        );
    }

    /// A section's small caption.
    pub fn caption(&self, ui: &mut Ui<'_, '_>, rect: Rect, label: &str) {
        let style = TextStyle::new(ui.t.font.small * 0.82).weight(700.0);
        ui.p.text(label, rect, style, self.dim);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use norbanner_theme::{Theme, Variant};

    #[test]
    fn every_variant_keeps_its_words_readable_in_both_themes() {
        for dark in [true, false] {
            let pal = Theme::from_source(0x0030_60d0, dark, Variant::Fidelity).palette;
            for style in STYLES {
                let look = Look::new(style, &pal);
                let ground = look.sheet.unwrap_or(pal.surface);
                let ground = Color::rgba(ground.r, ground.g, ground.b, 1.0);
                for (name, colour) in [
                    ("text", look.text),
                    ("dim", look.dim),
                    ("accent", look.accent),
                    ("error", look.error),
                ] {
                    let ratio = contrast(colour, ground);
                    assert!(ratio >= 4.4, "{style} dark={dark} {name}: {ratio}");
                }
            }
        }
    }
}
