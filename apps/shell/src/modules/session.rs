//! The session bubble beside the power button (the user's picture): who is
//! signed in; sign out, shut down, sleep and restart as a row of buttons,
//! navigable with the keyboard; and the system's main colour.

use norbanner_config::SchemeSource;
use norbanner_core::geom::Rect;
use norbanner_shell::session::Action as SessionAction;
use norbanner_theme::Color;

use crate::{
    actions::Action,
    icons,
    render::paint::TextStyle,
    strings::word,
    ui::{Ctx, Ui},
};

pub const BUTTONS: [(SessionAction, char); 4] = [
    (SessionAction::Logout, icons::LOGOUT),
    (SessionAction::Shutdown, icons::POWER_SETTINGS_NEW),
    (SessionAction::Sleep, icons::BEDTIME),
    (SessionAction::Reboot, icons::CACHED),
];

#[derive(Default)]
pub struct SessionState {
    pub focused: usize,
}

impl SessionState {
    pub fn move_focus(&mut self, delta: i32) {
        self.focused = (self.focused as i32 + delta).rem_euclid(BUTTONS.len() as i32) as usize;
    }
}

/// The colours offered as the system's main colour; the first choice
/// (before these) is the wallpaper's.
pub const COLOURS: [u32; 8] = [
    0xd32f2f, 0xf57c00, 0xfbc02d, 0x388e3c, 0x00897b, 0x1e88e5, 0x5e35b1, 0xd81b60,
];

fn button_side(ui: &Ctx) -> f32 {
    ui.t.session_button * 0.72
}

fn header_height(ui: &Ctx) -> f32 {
    button_side(ui) * 0.8
}

fn swatch_side(ui: &Ctx) -> f32 {
    button_side(ui) * 0.42
}

pub fn size(ui: &Ctx) -> (f32, f32) {
    let t = ui.t;
    let n = BUTTONS.len() as f32;
    let b = button_side(ui);
    let w = n * b + (n - 1.0) * t.spacing.medium + t.padding.large * 2.0;
    let h = t.padding.large * 2.0
        + header_height(ui)
        + t.spacing.medium
        + b
        + t.spacing.large
        + t.font.smaller * 1.8
        + swatch_side(ui);
    (w, h)
}

/// The session bubble: who is signed in, the session buttons in a row, and
/// the system's main colour.
pub fn draw(ui: &mut Ui, rect: Rect, session: &SessionState) {
    let t = *ui.t;
    let pal = *ui.pal;
    let ctx = ui.ctx();
    let b = button_side(&ctx);
    let header_h = header_height(&ctx);
    let swatch = swatch_side(&ctx);
    let area = rect.inset(t.padding.large);

    // Who is signed in.
    let side = header_h * 0.8;
    let picture = Rect::new(area.x, area.y + (header_h - side) / 2.0, side, side);
    match ui.state.avatar.clone() {
        Some(image) => ui.p.image(
            crate::state::image_key("avatar"),
            &image,
            picture,
            side / 2.0,
        ),
        None => {
            let (cx, cy) = picture.center();
            ui.p.icon(icons::ACCOUNT_CIRCLE, cx, cy, side, 1.0, pal.primary);
        }
    }
    let name_x = picture.right() + t.spacing.medium;
    ui.p.text(
        &ui.state.user_name,
        Rect::new(name_x, area.y, area.right() - name_x, header_h),
        TextStyle::new(t.font.normal).weight(700.0),
        pal.on_surface,
    );

    // The session buttons.
    let mut x = area.x;
    let y = area.y + header_h + t.spacing.medium;
    for (i, (action, glyph)) in BUTTONS.iter().enumerate() {
        let r = Rect::new(x, y, b, b);
        let focused = i == session.focused;
        let hovered = ui.hovered(r);
        let danger = matches!(action, SessionAction::Shutdown);
        let (bg, fg) = if focused || hovered {
            if danger {
                (pal.error_container, pal.on_error_container)
            } else {
                (pal.secondary_container, pal.on_secondary_container)
            }
        } else {
            (ui.layer, pal.on_surface)
        };
        let radius = if hovered && ui.pressed {
            t.rounding.medium
        } else if focused || hovered {
            t.rounding.extra_large
        } else {
            t.rounding.large_increased
        };
        ui.p.rect(r, radius, bg);
        ui.button(r, radius, fg, Action::Session(*action));
        let (cx, cy) = r.center();
        ui.p.icon(
            *glyph,
            cx,
            cy,
            t.icon.large * 1.1,
            if focused || hovered { 1.0 } else { 0.0 },
            fg,
        );
        x += b + t.spacing.medium;
    }

    // The main colour: the wallpaper's, or one of these.
    let mut y = y + b + t.spacing.large;
    let label_h = t.font.smaller * 1.8;
    ui.p.text(
        word("main_colour"),
        Rect::new(area.x, y, area.w, label_h),
        TextStyle::new(t.font.smaller).weight(650.0),
        pal.on_surface_variant,
    );
    y += label_h;
    let theme = &ui.config.theme;
    let custom = (theme.source == SchemeSource::Custom)
        .then(|| u32::from_str_radix(theme.source_color.trim_start_matches('#'), 16).ok())
        .flatten();
    let count = COLOURS.len() as f32 + 1.0;
    let gap = ((area.w - count * swatch) / (count - 1.0)).max(2.0);
    let mut sx = area.x;
    // The wallpaper's colour (or Windows' accent): a picture symbol.
    {
        let r = Rect::new(sx, y, swatch, swatch);
        let chosen = custom.is_none();
        let (cx, cy) = r.center();
        if chosen {
            ui.p.circle(cx, cy, swatch / 2.0 + 2.5, pal.on_surface);
        }
        ui.p.circle(cx, cy, swatch / 2.0, pal.surface_container_highest);
        ui.p.icon(icons::WALLPAPER, cx, cy, swatch * 0.6, 0.0, pal.primary);
        ui.click(r, Action::SetMainColour(None));
        sx += swatch + gap;
    }
    for colour in COLOURS {
        let r = Rect::new(sx, y, swatch, swatch);
        let (cx, cy) = r.center();
        let hovered = ui.hovered(r);
        if custom == Some(colour) {
            ui.p.circle(cx, cy, swatch / 2.0 + 2.5, pal.on_surface);
        }
        let grow = if hovered { 1.0 } else { 0.0 };
        ui.p.circle(cx, cy, swatch / 2.0 + grow, Color::from_u32(colour));
        ui.click(r, Action::SetMainColour(Some(colour)));
        sx += swatch + gap;
    }
}
