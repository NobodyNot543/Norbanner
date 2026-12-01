//! The volume mixer: a bubble out of the volume slider's side, toward the
//! screen's middle, opened by the button under the sliders. A row for each
//! app playing on the default speakers: its icon (a click mutes it), its
//! name, a horizontal slider and the level.

use norbanner_core::geom::Rect;

use crate::{
    actions::Action,
    icons,
    render::paint::TextStyle,
    state::MixerEntry,
    strings::word,
    tokens::Tokens,
    ui::{Ctx, Slider, Ui},
};

/// The most apps it lists.
const MAX_ROWS: usize = 8;

fn width(t: &Tokens) -> f32 {
    t.osd_slider_width * 23.0
}

fn header_height(t: &Tokens) -> f32 {
    t.font.normal * 2.0
}

fn row_height(t: &Tokens) -> f32 {
    t.osd_slider_width * 3.3
}

pub fn size(ctx: &Ctx) -> (f32, f32) {
    let t = ctx.t;
    let rows = ctx.state.mixer.len().clamp(1, MAX_ROWS) as f32;
    (
        width(t) + t.padding.medium * 2.0,
        header_height(t) + rows * row_height(t) + t.padding.medium * 2.0,
    )
}

pub fn draw(ui: &mut Ui, rect: Rect) {
    let t = *ui.t;
    let pal = *ui.pal;
    let area = rect.inset(t.padding.medium);
    let hh = header_height(&t);
    ui.p.text(
        word("volume_mixer"),
        Rect::new(area.x + t.spacing.small, area.y, area.w, hh),
        TextStyle::new(t.font.normal).weight(650.0),
        pal.on_surface,
    );
    let apps: Vec<MixerEntry> = ui.state.mixer.iter().take(MAX_ROWS).cloned().collect();
    if apps.is_empty() {
        ui.p.text(
            word("mixer_empty"),
            Rect::new(
                area.x + t.spacing.small,
                area.y + hh,
                area.w,
                row_height(&t),
            ),
            TextStyle::new(t.font.small),
            pal.on_surface_variant,
        );
        return;
    }
    let rh = row_height(&t);
    for (i, app) in apps.iter().enumerate() {
        let row = Rect::new(area.x, area.y + hh + i as f32 * rh, area.w, rh);
        app_row(ui, row, app);
    }
}

fn app_row(ui: &mut Ui, row: Rect, app: &MixerEntry) {
    let t = *ui.t;
    let pal = *ui.pal;
    let muted = app.muted;
    if ui.hovered(row) {
        ui.p.rect(row, t.rounding.medium, pal.on_surface.with_alpha(0.05));
    }
    ui.scroll(row, Action::AppVolumeStep(app.id, 0));
    let cy = row.y + row.h / 2.0;

    // The icon: a click mutes or unmutes the app.
    let side = row.h * 0.6;
    let at = Rect::new(row.x + t.spacing.small, cy - side / 2.0, side, side);
    let hit = at.inset(-4.0);
    if ui.hovered(hit) {
        ui.p.rect(hit, t.rounding.small, pal.on_surface.with_alpha(0.1));
    }
    ui.click(hit, Action::MixerMute(app.id));
    match &app.icon {
        Some(icon) => {
            let key = app.key;
            ui.p.faded(if muted { 0.4 } else { 1.0 }, |p| {
                p.image_fit(key, icon, at)
            });
        }
        None => {
            let (icx, icy) = at.center();
            ui.p.icon(icons::MUSIC_NOTE, icx, icy, side * 0.8, 1.0, pal.primary);
        }
    }
    if muted {
        let (bx, by) = (at.right() - 1.0, at.bottom() - 1.0);
        let r = side * 0.3;
        ui.p.circle(bx, by, r, pal.surface_container_highest);
        ui.p.icon(icons::VOLUME_OFF, bx, by, r * 1.5, 1.0, pal.error);
    }

    // The level on the right.
    let pct = format!("{}", (app.level * 100.0).round() as u32);
    let style = TextStyle::new(t.font.small).weight(600.0);
    let (pw, _) = ui.p.measure("100", style);
    let pct_rect = Rect::new(row.right() - pw - t.spacing.small, row.y, pw, row.h);
    let (tw, _) = ui.p.measure(&pct, style);
    ui.p.text(
        &pct,
        Rect::new(pct_rect.right() - tw, row.y, tw, row.h),
        style,
        if muted {
            pal.on_surface_variant
        } else {
            pal.on_surface
        },
    );

    // The name above, the slider under it.
    let x = at.right() + t.spacing.medium;
    let w = (pct_rect.x - t.spacing.medium - x).max(0.0);
    let name_h = t.font.smaller * 1.5;
    ui.p.text(
        &app.name,
        Rect::new(x, row.y + row.h * 0.1, w, name_h),
        TextStyle::new(t.font.smaller).weight(550.0),
        pal.on_surface_variant,
    );
    let thick = t.osd_slider_width * 0.5;
    let track = Rect::new(x, cy + row.h * 0.16 - thick / 2.0, w, thick);
    let (a, b) = if muted {
        (pal.outline, pal.outline_variant)
    } else {
        (pal.primary, pal.tertiary)
    };
    ui.p.rect(track, thick / 2.0, pal.surface_container_highest);
    let level = app.level.clamp(0.0, 1.0);
    let filled = (track.w * level).max(thick);
    ui.p.rect_gradient(
        Rect::new(track.x, track.y, filled, thick),
        thick / 2.0,
        b,
        a,
    );
    let kx = track.x + filled - thick / 2.0;
    let ky = track.y + thick / 2.0;
    let knob = thick * if ui.hovered(row) { 1.0 } else { 0.85 };
    ui.p.circle(kx, ky, knob, pal.on_primary);
    ui.p.circle(kx, ky, knob * 0.45, a);
    // Grab anywhere along the track, the row's full height.
    ui.hslider(
        Rect::new(track.x, row.y, track.w, row.h),
        Slider::App(app.id),
    );
}

/// The mixer button's symbol: three small sliders at different levels.
pub fn tune_glyph(ui: &mut Ui, cx: f32, cy: f32, size: f32, c: norbanner_theme::Color) {
    let gap = size * 0.32;
    let h = size * 0.8;
    for (k, level) in [0.35_f32, 0.75, 0.5].into_iter().enumerate() {
        let x = cx + (k as f32 - 1.0) * gap;
        let top = cy - h / 2.0;
        ui.p.line((x, top), (x, top + h), size * 0.09, c.with_alpha(0.55));
        let ky = top + h * (1.0 - level);
        ui.p.circle(x, ky, size * 0.13, c);
    }
}
