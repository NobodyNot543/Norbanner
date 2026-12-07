//! The volume mixer: a bubble out of the volume slider's side, toward the
//! screen's middle, opened by the button under the sliders. A row for each
//! app playing on the default speakers: its icon (a click mutes it), its
//! name, a horizontal slider and the level. Under the apps, the speakers
//! and the microphones (a click makes one the default), spatial sound and a
//! microphone test with its level.

use norbanner_core::geom::Rect;

use norbanner_shell::audio_devices::Device;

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

/// The most devices of each kind it lists.
const MAX_DEVICES: usize = 5;

/// A section's title ("Output", "Input").
fn label_height(t: &Tokens) -> f32 {
    t.font.smaller * 2.2
}

/// A device, spatial sound or the microphone test.
fn line_height(t: &Tokens) -> f32 {
    t.osd_slider_width * 2.2
}

/// The devices part's height: a title and the devices for each kind, the
/// spatial sound line under the speakers and the test under the
/// microphones.
fn devices_height(ctx: &Ctx) -> f32 {
    let t = ctx.t;
    let outputs = ctx.state.outputs.len().min(MAX_DEVICES) as f32;
    let inputs = ctx.state.inputs.len().min(MAX_DEVICES) as f32;
    t.spacing.medium + label_height(t) * 2.0 + (outputs + inputs + 2.0) * line_height(t)
}

pub fn size(ctx: &Ctx) -> (f32, f32) {
    let t = ctx.t;
    let rows = ctx.state.mixer.len().clamp(1, MAX_ROWS) as f32;
    (
        width(t) + t.padding.medium * 2.0,
        header_height(t) + rows * row_height(t) + devices_height(ctx) + t.padding.medium * 2.0,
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
    let rh = row_height(&t);
    if apps.is_empty() {
        ui.p.text(
            word("mixer_empty"),
            Rect::new(area.x + t.spacing.small, area.y + hh, area.w, rh),
            TextStyle::new(t.font.small),
            pal.on_surface_variant,
        );
    }
    for (i, app) in apps.iter().enumerate() {
        let row = Rect::new(area.x, area.y + hh + i as f32 * rh, area.w, rh);
        app_row(ui, row, app);
    }
    let top = area.y + hh + apps.len().max(1) as f32 * rh;
    devices(ui, Rect::new(area.x, top, area.w, area.bottom() - top));
}

/// The speakers with spatial sound, then the microphones with the test.
fn devices(ui: &mut Ui, r: Rect) {
    let t = *ui.t;
    let pal = *ui.pal;
    // A hairline between the apps and the devices.
    ui.p.rect(
        Rect::new(
            r.x + t.spacing.small,
            r.y + t.spacing.medium / 2.0,
            r.w - t.spacing.small * 2.0,
            1.0,
        ),
        0.5,
        pal.outline_variant.with_alpha(0.6),
    );
    let mut y = r.y + t.spacing.medium;
    let (lh, dh) = (label_height(&t), line_height(&t));
    let outputs: Vec<Device> = ui.state.outputs.iter().take(MAX_DEVICES).cloned().collect();
    let inputs: Vec<Device> = ui.state.inputs.iter().take(MAX_DEVICES).cloned().collect();

    section(ui, Rect::new(r.x, y, r.w, lh), word("audio_output"));
    y += lh;
    for device in &outputs {
        device_line(ui, Rect::new(r.x, y, r.w, dh), device, icons::SPEAKER);
        y += dh;
    }
    // Spatial sound: Windows' own setting for the speakers.
    let line = Rect::new(r.x, y, r.w, dh);
    let hovered = ui.hovered(line);
    if hovered {
        ui.p.rect(line, t.rounding.medium, pal.on_surface.with_alpha(0.06));
    }
    ui.click(line, Action::OpenSpatialSound);
    let cy = line.y + dh / 2.0;
    let icon_x = line.x + t.spacing.small + dh * 0.3;
    ui.p.icon(
        icons::SPATIAL_AUDIO,
        icon_x,
        cy,
        dh * 0.55,
        0.0,
        pal.primary,
    );
    let text_x = icon_x + dh * 0.5;
    ui.p.text(
        word("spatial_sound"),
        Rect::new(text_x, line.y, line.right() - text_x - dh, dh),
        TextStyle::new(t.font.small).weight(550.0),
        pal.on_surface,
    );
    ui.p.icon(
        icons::OPEN_IN_NEW,
        line.right() - dh * 0.5,
        cy,
        dh * 0.45,
        0.0,
        if hovered {
            pal.on_surface
        } else {
            pal.on_surface_variant
        },
    );
    y += dh;

    section(ui, Rect::new(r.x, y, r.w, lh), word("audio_input"));
    y += lh;
    for device in &inputs {
        device_line(ui, Rect::new(r.x, y, r.w, dh), device, icons::MIC);
        y += dh;
    }
    mic_test(ui, Rect::new(r.x, y, r.w, dh));
}

fn section(ui: &mut Ui, r: Rect, title: &str) {
    let t = *ui.t;
    ui.p.text(
        title,
        Rect::new(r.x + t.spacing.small, r.y, r.w, r.h),
        TextStyle::new(t.font.smaller).weight(650.0),
        ui.pal.on_surface_variant,
    );
}

/// A device: its symbol, its name and a tick on the default one. A click
/// on another makes it the default.
fn device_line(ui: &mut Ui, line: Rect, device: &Device, glyph: char) {
    let t = *ui.t;
    let pal = *ui.pal;
    let hovered = ui.hovered(line);
    if device.default {
        ui.p.rect(line, t.rounding.medium, pal.primary.with_alpha(0.14));
    } else if hovered {
        ui.p.rect(line, t.rounding.medium, pal.on_surface.with_alpha(0.06));
    }
    if !device.default {
        ui.click(line, Action::SetAudioDevice(device.id.clone()));
    }
    let dh = line.h;
    let cy = line.y + dh / 2.0;
    let icon_x = line.x + t.spacing.small + dh * 0.3;
    let ink = if device.default {
        pal.primary
    } else {
        pal.on_surface_variant
    };
    ui.p.icon(
        glyph,
        icon_x,
        cy,
        dh * 0.5,
        if device.default { 1.0 } else { 0.0 },
        ink,
    );
    let text_x = icon_x + dh * 0.5;
    ui.p.text(
        &device.name,
        Rect::new(text_x, line.y, line.right() - text_x - dh, dh),
        TextStyle::new(t.font.small).weight(if device.default { 650.0 } else { 450.0 }),
        if device.default {
            pal.on_surface
        } else {
            pal.on_surface_variant
        },
    );
    if device.default {
        ui.p.icon(
            icons::CHECK,
            line.right() - dh * 0.5,
            cy,
            dh * 0.5,
            0.0,
            pal.primary,
        );
    }
}

/// The microphone test: a button; while it runs, the level as a bar that
/// moves with the voice.
fn mic_test(ui: &mut Ui, line: Rect) {
    let t = *ui.t;
    let pal = *ui.pal;
    let dh = line.h;
    let level = ui.state.mic_level;
    let label = if level.is_some() {
        word("mic_testing")
    } else {
        word("mic_test")
    };
    let style = TextStyle::new(t.font.small).weight(600.0);
    let (tw, _) = ui.p.measure(label, style);
    let button = Rect::new(
        line.x + t.spacing.small,
        line.y + dh * 0.12,
        tw + dh * 1.3,
        dh * 0.76,
    );
    let on = level.is_some();
    let (bg, fg) = if on {
        (pal.primary, pal.on_primary)
    } else {
        (pal.secondary_container, pal.on_secondary_container)
    };
    ui.p.rect(button, button.h / 2.0, bg);
    ui.button(button, button.h / 2.0, fg, Action::ToggleMicTest);
    let (_, bcy) = button.center();
    ui.p.icon(icons::MIC, button.x + dh * 0.42, bcy, dh * 0.42, 1.0, fg);
    ui.p.text(
        label,
        Rect::new(button.x + dh * 0.75, button.y, tw + dh * 0.5, button.h),
        style,
        fg,
    );
    // The level: a bar beside the button.
    let x = button.right() + t.spacing.medium;
    let w = line.right() - t.spacing.small - x;
    if w > 8.0 {
        let thick = (dh * 0.22).max(3.0);
        let bar = Rect::new(x, line.y + (dh - thick) / 2.0, w, thick);
        ui.p.rect(bar, thick / 2.0, pal.surface_container_highest);
        if let Some(level) = level {
            // Voices peak low: the square root spreads them over the bar.
            let shown = level.clamp(0.0, 1.0).sqrt();
            if shown > 0.01 {
                ui.p.rect_gradient(
                    Rect::new(bar.x, bar.y, (bar.w * shown).max(thick), thick),
                    thick / 2.0,
                    pal.primary,
                    pal.tertiary,
                );
            }
        }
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
