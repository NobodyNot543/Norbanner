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
    media::{Control, Repeat},
    render::paint::TextStyle,
    state::{self, format_date},
    strings::text,
    ui::Ui,
};

/// Kinds the toolbar can add, in its order.
pub const KINDS: [&str; 7] = [
    "clock", "music", "lyrics", "calendar", "notes", "system", "claude",
];

/// Size of an icon's cell on the desktop, in logical pixels.
pub const CELL: (f32, f32) = (84.0, 96.0);

/// A box grouping a category's items on the desktop.
pub struct Fence {
    pub rect: Rect,
    pub title: String,
    pub glyph: char,
    /// The category's key (see `DeskGroup::key`).
    pub key: &'static str,
    pub count: usize,
    /// Only the title shows.
    pub collapsed: bool,
}

/// What the desktop draws under its widgets: the items, their category
/// boxes, a selection rectangle, and items being dragged (their indices
/// and how far they moved).
pub struct DeskExtras<'a> {
    pub icons: &'a [DeskIcon],
    pub fences: &'a [Fence],
    pub band: Option<Rect>,
    pub dragged: Option<(Vec<usize>, (f32, f32))>,
    /// The item under the pointer and how far its hover effect has come
    /// (0–1), and the one it left, fading out.
    pub hover: Option<(String, f32)>,
    pub hover_left: Option<(String, f32)>,
    /// While items are dragged: the free cells, the cells they will take,
    /// the category box under the pointer, and how far they have faded in.
    pub slots: &'a [Rect],
    pub targets: &'a [Rect],
    pub drop_fence: Option<&'a str>,
    pub drop_fade: f32,
}

/// How long an icon's hover effect takes to come in or go.
pub const HOVER_TIME: std::time::Duration = std::time::Duration::from_millis(160);

/// One item of the Desktop folder as the desktop draws it.
pub struct DeskIcon {
    pub id: String,
    pub name: String,
    pub rect: Rect,
    pub selected: bool,
    /// A folder: drawn in the theme's colours when the user wants.
    pub folder: bool,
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
    extras: DeskExtras,
) -> Vec<(usize, Rect)> {
    let mut placed = Vec::new();
    wallpaper(ui, bounds);
    let dragging = extras.dragged.is_some();
    for fence in extras.fences {
        draw_fence(ui, fence, bounds);
        if dragging {
            // Every box takes items; the one under the pointer glows.
            let target = extras.drop_fence == Some(fence.key);
            let f = extras.drop_fade;
            let (glow, fill) = if target { (0.65, 0.16) } else { (0.22, 0.04) };
            ui.p.glow(
                fence.rect,
                18.0,
                ui.pal.primary.with_alpha(glow * f),
                if target { 16.0 } else { 8.0 },
            );
            ui.p.rect(fence.rect, 18.0, ui.pal.primary.with_alpha(fill * f));
        }
    }
    drop_places(ui, extras.slots, extras.targets, extras.drop_fade);
    let desk_icons = extras.icons;
    let amount = |id: &str| {
        let ease = |t: f32| 1.0 - (1.0 - t).powi(3);
        match (&extras.hover, &extras.hover_left) {
            (Some((h, t)), _) if h == id => ease(*t),
            (_, Some((h, t))) if h == id => ease(*t),
            _ => 0.0,
        }
    };
    let (moving, shift) = extras.dragged.unwrap_or_default();
    // Items staying put first, then the dragged ones above them.
    for (i, icon) in desk_icons.iter().enumerate() {
        if !moving.contains(&i) {
            desk_icon(ui, icon, icon.rect, amount(&icon.id));
        }
    }
    for &i in &moving {
        let icon = &desk_icons[i];
        let moved = Rect::new(
            icon.rect.x + shift.0,
            icon.rect.y + shift.1,
            icon.rect.w,
            icon.rect.h,
        );
        desk_icon(ui, icon, moved, 0.0);
    }
    if let Some(band) = extras.band {
        ui.p.rect(band, 4.0, ui.pal.primary.with_alpha(0.18));
        ui.p.rect(band.inset(-1.0), 5.0, ui.pal.primary.with_alpha(0.0));
        let edge = ui.pal.primary.with_alpha(0.7);
        ui.p.line((band.x, band.y), (band.right(), band.y), 1.0, edge);
        ui.p.line(
            (band.x, band.bottom()),
            (band.right(), band.bottom()),
            1.0,
            edge,
        );
        ui.p.line((band.x, band.y), (band.x, band.bottom()), 1.0, edge);
        ui.p.line(
            (band.right(), band.y),
            (band.right(), band.bottom()),
            1.0,
            edge,
        );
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
            "lyrics" => lyrics(ui, widget, r, inner),
            "calendar" => month(ui, widget, inner),
            "notes" => notes(ui, widget, inner, i, view),
            "system" => system(ui, widget, inner),
            "claude" => claude(ui, widget, inner),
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

/// A category box: frosted glass with the category's icon, name and count.
fn draw_fence(ui: &mut Ui, fence: &Fence, bounds: Rect) {
    let p = *ui.pal;
    let r = fence.rect;
    let radius = 18.0;
    match ui.state.backdrop.clone() {
        Some((generation, image)) => {
            let key = state::image_key(&format!("desk-glass:{generation}"));
            ui.p.image_window(key, &image, bounds, r, radius);
            ui.p.rect(r, radius, p.surface.with_alpha(0.42));
        }
        None => ui.p.rect(r, radius, p.surface_container.with_alpha(0.7)),
    }
    ui.p.rect_gradient(
        r,
        radius,
        p.on_surface.with_alpha(0.06),
        p.on_surface.with_alpha(0.0),
    );
    let head = Rect::new(r.x + 12.0, r.y + 4.0, r.w - 24.0, 28.0);
    ui.p.icon(
        fence.glyph,
        head.x + 9.0,
        head.y + head.h / 2.0,
        17.0,
        1.0,
        p.primary,
    );
    let style = TextStyle::new(13.0).weight(650.0);
    let count = fence.count.to_string();
    let (cw, _) = ui.p.measure(&count, style);
    // The fold arrow at the end of the title; the title is the handle
    // that moves the box.
    let arrow = (head.right() - 8.0, head.y + head.h / 2.0);
    let hovered = ui.hovered(Rect::new(r.right() - 30.0, r.y, 30.0, 34.0));
    let turn = if fence.collapsed { 180.0 } else { 0.0 };
    ui.p.rotated(turn, arrow.0, arrow.1, |painter| {
        painter.icon(
            icons::EXPAND_LESS,
            arrow.0,
            arrow.1,
            18.0,
            0.0,
            if hovered {
                p.primary
            } else {
                p.on_surface_variant
            },
        );
    });
    let head = Rect::new(head.x, head.y, head.w - 22.0, head.h);
    ui.p.text(
        &fence.title,
        Rect::new(head.x + 24.0, head.y, head.w - 24.0 - cw - 8.0, head.h),
        style,
        p.on_surface,
    );
    ui.p.text(
        &count,
        Rect::new(head.right() - cw, head.y, cw, head.h),
        style.weight(500.0),
        p.on_surface_variant,
    );
}

/// Where dragged items can land: a soft glass slot in every free cell, and
/// the cells they will take lit in the accent.
/// Seconds since the shell started, for animations that run on their own.
fn anim_time(now: Instant) -> f32 {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    now.duration_since(*START.get_or_init(Instant::now))
        .as_secs_f32()
}

fn drop_places(ui: &mut Ui, slots: &[Rect], targets: &[Rect], fade: f32) {
    if fade <= 0.0 || (slots.is_empty() && targets.is_empty()) {
        return;
    }
    let p = *ui.pal;
    let Some((px, py)) = ui.pointer else {
        return;
    };
    // Cells light up around the pointer only, brighter the nearer they
    // are, their edges glowing in a ripple that runs outwards from it.
    const REACH: f32 = 260.0;
    let time = anim_time(ui.now);
    for slot in slots {
        let (cx, cy) = slot.center();
        let d = ((cx - px).powi(2) + (cy - py).powi(2)).sqrt();
        let near = (1.0 - d / REACH).clamp(0.0, 1.0);
        if near <= 0.0 {
            continue;
        }
        let near = near * near * fade;
        let ripple = 0.5 + 0.5 * (time * 7.0 - d / 38.0).sin();
        let r = slot.inset(8.0);
        ui.p.rect(r, 14.0, p.primary.with_alpha(0.07 * near));
        ui.p.outline(
            r,
            14.0,
            1.5,
            p.primary.with_alpha((0.25 + 0.55 * ripple) * near),
        );
        if ripple > 0.75 {
            ui.p.glow(
                r,
                14.0,
                p.primary.with_alpha(0.25 * (ripple - 0.75) * 4.0 * near),
                8.0,
            );
        }
    }
    // Where the items will land: lit, with a bright, breathing edge.
    let breath = 0.5 + 0.5 * (time * 5.0).sin();
    for target in targets {
        let r = target.inset(5.0);
        ui.p.glow(
            r,
            16.0,
            p.primary.with_alpha((0.45 + 0.25 * breath) * fade),
            16.0,
        );
        ui.p.rect(r, 16.0, p.primary.with_alpha(0.22 * fade));
        ui.p.outline(
            r,
            16.0,
            2.2,
            p.primary.with_alpha((0.75 + 0.25 * breath) * fade),
        );
    }
}

/// A folder drawn in the theme's colours: the back with its tab in the
/// darker tone, the front lit from the top, a soft line along its edge.
fn themed_folder(ui: &mut Ui, r: Rect) {
    let p = *ui.pal;
    let r = r.inset(r.w * 0.06);
    let (w, h) = (r.w, r.h);
    let back = p.primary_container;
    // The tab and the back.
    ui.p.rect(
        Rect::new(r.x, r.y + h * 0.1, w * 0.46, h * 0.2),
        h * 0.07,
        back,
    );
    ui.p.rect(Rect::new(r.x, r.y + h * 0.18, w, h * 0.72), h * 0.1, back);
    // A sheet peeking out.
    ui.p.rect(
        Rect::new(r.x + w * 0.1, r.y + h * 0.24, w * 0.8, h * 0.3),
        h * 0.05,
        p.on_primary_container.with_alpha(0.55),
    );
    // The front, lit from above.
    let front = Rect::new(r.x, r.y + h * 0.32, w, h * 0.6);
    ui.p.glow(front, h * 0.1, Color::rgba(0.0, 0.0, 0.0, 0.25), 4.0);
    ui.p.rect_gradient(front, h * 0.1, p.primary, p.tertiary);
    ui.p.rect(
        Rect::new(front.x + w * 0.08, front.y + 1.5, front.w - w * 0.16, 1.5),
        0.75,
        Color::rgba(1.0, 1.0, 1.0, 0.35),
    );
}

/// An item of the Desktop folder: its icon and name, highlighted when
/// selected, and the hover effect chosen in the settings (`amount` 0–1).
fn desk_icon(ui: &mut Ui, icon: &DeskIcon, r: Rect, amount: f32) {
    let p = *ui.pal;
    let effect = ui.config.desktop.hover_effect.as_str();
    if icon.selected {
        ui.p.rect(r.inset(2.0), 10.0, p.primary.with_alpha(0.35));
    }
    let a = amount.clamp(0.0, 1.0);
    let (grow, rise) = match effect {
        "lift" => (0.12 * a, -5.0 * a),
        "tile" => (0.05 * a, 0.0),
        _ => (0.0, 0.0),
    };
    if a > 0.0 {
        match effect {
            "tile" => {
                let tile = r.inset(3.0);
                ui.p.rect(tile, 14.0, p.surface_container_high.with_alpha(0.55 * a));
                ui.p.rect_gradient(
                    tile,
                    14.0,
                    p.on_surface.with_alpha(0.12 * a),
                    p.on_surface.with_alpha(0.0),
                );
            }
            "none" if !icon.selected => {
                ui.p.rect(r.inset(2.0), 10.0, p.on_surface.with_alpha(0.14 * a))
            }
            _ => {}
        }
    }
    let side = 46.0 * (1.0 + grow);
    let image_rect = Rect::new(
        r.x + (r.w - side) / 2.0,
        r.y + 6.0 + rise - (side - 46.0) / 2.0,
        side,
        side,
    );
    if a > 0.0 {
        match effect {
            "lift" => {
                // A shadow that stays on the desk as the icon rises.
                let shadow = Rect::new(
                    image_rect.x + 6.0,
                    r.y + 6.0 + 46.0 - 6.0,
                    image_rect.w - 12.0,
                    8.0,
                );
                ui.p.glow(shadow, 4.0, Color::rgba(0.0, 0.0, 0.0, 0.45 * a), 8.0);
            }
            "glow" => {
                ui.p.glow(
                    image_rect.inset(4.0),
                    side / 2.0,
                    p.primary.with_alpha(0.7 * a),
                    16.0 * a,
                );
            }
            _ => {}
        }
    }
    if icon.folder && ui.config.desktop.themed_folders {
        themed_folder(ui, image_rect);
    } else {
        match ui.state.icons.get(&icon.id) {
            Some(image) => {
                ui.p.image_fit(state::image_key(&icon.id), &image, image_rect)
            }
            None => {
                ui.p.rect(image_rect.inset(6.0), 8.0, p.surface_container_high)
            }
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
        "liquid" => liquid_glass(ui, r, radius, bounds),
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

/// Liquid glass: the wallpaper seen through the card slightly magnified,
/// as through a lens, a little frost, light caught along the top edge and
/// rim, a shade at the bottom and a shadow under it.
fn liquid_glass(ui: &mut Ui, r: Rect, radius: f32, bounds: Rect) {
    let white = |a: f32| Color::rgba(1.0, 1.0, 1.0, a);
    let black = |a: f32| Color::rgba(0.0, 0.0, 0.0, a);
    ui.p.glow(
        Rect::new(r.x + 6.0, r.y + 10.0, r.w - 12.0, r.h - 6.0),
        radius,
        black(0.3),
        14.0,
    );
    // The wallpaper behind, magnified about the card's middle.
    let (cx, cy) = r.center();
    let zoom = 1.07;
    let lens = Rect::new(
        cx - (cx - bounds.x) * zoom,
        cy - (cy - bounds.y) * zoom,
        bounds.w * zoom,
        bounds.h * zoom,
    );
    match ui.state.wallpaper.clone() {
        Some((generation, image)) => {
            let key = state::image_key(&format!("desk-wallpaper:{generation}"));
            ui.p.image_window(key, &image, lens, r, radius);
        }
        None => {
            ui.p.rect(r, radius, ui.pal.surface_container.with_alpha(0.5))
        }
    }
    // A little frost and the glass's own faint tint.
    if let Some((generation, image)) = ui.state.backdrop.clone() {
        let key = state::image_key(&format!("desk-glass:{generation}"));
        ui.p.faded(0.35, |painter| {
            painter.image_window(key, &image, bounds, r, radius)
        });
    }
    ui.p.rect(r, radius, white(0.06));
    // Light caught on the top and a shade towards the bottom.
    ui.p.rect_gradient(
        Rect::new(r.x, r.y, r.w, r.h * 0.45),
        radius,
        white(0.22),
        white(0.0),
    );
    ui.p.rect_gradient(
        Rect::new(r.x, r.bottom() - r.h * 0.3, r.w, r.h * 0.3),
        radius,
        black(0.0),
        black(0.14),
    );
    // The rim: bright, with a darker line just inside it for thickness.
    ui.p.outline(r.inset(0.5), radius, 1.3, white(0.55));
    ui.p.outline(r.inset(2.0), radius - 1.5, 1.0, black(0.12));
    // A sheen along the top-left edge.
    ui.p.rect_gradient(
        Rect::new(r.x + radius * 0.6, r.y + 2.0, r.w * 0.5, 2.0),
        1.0,
        white(0.7),
        white(0.0),
    );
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
            let style = TextStyle::new(line * 0.95)
                .weight(700.0)
                .center()
                .face(&widget.font);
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
                TextStyle::new(size)
                    .weight(650.0)
                    .center()
                    .face(&widget.font),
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

fn music(ui: &mut Ui, widget: &Widget, card: Rect, r: Rect) {
    match widget.style.as_str() {
        "wave" => music_wave(ui, widget, card, r),
        "vinyl" => music_vinyl(ui, widget, card, r),
        "poster" => music_poster(ui, widget, card, r),
        "pill" => music_pill(ui, widget, r),
        _ => music_glass(ui, widget, card, r),
    }
}

/// The cover, rounded, or the theme's colour with a note when there is
/// none.
fn cover_art(
    ui: &mut Ui,
    track: Option<&crate::media::Track>,
    rect: Rect,
    radius: f32,
    main: Color,
) {
    match track.and_then(|t| t.artwork.clone()) {
        Some(art) => ui.p.image(art_key(track), &art, rect, radius),
        None => {
            ui.p.rect(rect, radius, main.with_alpha(0.85));
            let (cx, cy) = rect.center();
            ui.p.icon(
                icons::MUSIC_NOTE,
                cx,
                cy,
                rect.w.min(rect.h) * 0.42,
                1.0,
                ui.pal.on_primary,
            );
        }
    }
}

/// A thin progress bar with the times beside or under it.
fn progress_line(
    ui: &mut Ui,
    widget: &Widget,
    track: Option<&crate::media::Track>,
    r: Rect,
    main: Color,
) -> f32 {
    let t = *ui.t;
    let p = *ui.pal;
    let mut used = 0.0;
    let (position, duration) = position_of(track);
    if widget.shows("progress") {
        let bar = Rect::new(r.x, r.y, r.w, 4.0);
        ui.p.rect(bar, 2.0, p.on_surface.with_alpha(0.15));
        let done = if duration > 0.0 {
            (position / duration).clamp(0.0, 1.0)
        } else {
            0.0
        };
        if done > 0.0 {
            ui.p.rect_gradient(
                Rect::new(bar.x, bar.y, (bar.w * done).max(4.0), 4.0),
                2.0,
                main,
                p.secondary,
            );
        }
        used += 4.0 + t.spacing.small;
    }
    if widget.shows("time") && duration > 0.0 {
        let h = t.font.smaller * 1.4;
        let style = TextStyle::new(t.font.smaller);
        let y = r.y + used;
        ui.p.text(
            &format_time(position),
            Rect::new(r.x, y, r.w / 2.0, h),
            style,
            p.on_surface_variant,
        );
        let total = format_time(duration);
        let (tw, _) = ui.p.measure(&total, style);
        ui.p.text(
            &total,
            Rect::new(r.right() - tw, y, tw, h),
            style,
            p.on_surface_variant,
        );
        used += h;
    }
    used
}

/// Vinyl: the cover with a record peeking out behind it, turning slowly
/// while the song plays; the names, a thin bar and the controls beside.
fn music_vinyl(ui: &mut Ui, widget: &Widget, card: Rect, r: Rect) {
    let t = *ui.t;
    let p = *ui.pal;
    let (main, _, _) = accent(ui, widget);
    let track = ui.state.media.clone();
    let track = track.as_ref();
    ambient_wash(ui, widget, card, 0.55);
    let side = r.h.min(r.w * 0.42);
    let cover = Rect::new(r.x, r.y + (r.h - side) / 2.0, side, side);
    // The record: grooves, a sheen, and the cover as its label, turned
    // with the song (a few degrees a second).
    let radius = side * 0.48;
    let (dcx, dcy) = (cover.x + side * 0.62, cover.y + side / 2.0);
    let (position, _) = position_of(track);
    let turn = position * 40.0;
    ui.p.circle(dcx, dcy, radius, Color::rgba(0.06, 0.06, 0.07, 1.0));
    for k in 1..7 {
        let g = radius * (0.42 + k as f32 * 0.085);
        ui.p.arc(dcx, dcy, g, 0.0, TAU, 0.8, Color::rgba(1.0, 1.0, 1.0, 0.05));
    }
    ui.p.rotated(turn, dcx, dcy, |painter| {
        painter.arc(
            dcx,
            dcy,
            radius * 0.8,
            -0.5,
            0.9,
            radius * 0.12,
            Color::rgba(1.0, 1.0, 1.0, 0.07),
        );
        painter.arc(
            dcx,
            dcy,
            radius * 0.8,
            PI - 0.5,
            0.9,
            radius * 0.12,
            Color::rgba(1.0, 1.0, 1.0, 0.07),
        );
    });
    let label = Rect::new(
        dcx - radius * 0.36,
        dcy - radius * 0.36,
        radius * 0.72,
        radius * 0.72,
    );
    ui.p.rotated(turn, dcx, dcy, |painter| {
        if let Some(art) = track.and_then(|t| t.artwork.clone()) {
            painter.image(art_key(track), &art, label, label.w / 2.0);
        } else {
            painter.circle(dcx, dcy, label.w / 2.0, main);
        }
    });
    ui.p.circle(dcx, dcy, radius * 0.05, p.surface);
    // The sleeve in front.
    ui.p.glow(
        cover,
        t.rounding.medium,
        Color::rgba(0.0, 0.0, 0.0, 0.5),
        10.0,
    );
    cover_art(ui, track, cover, t.rounding.medium, main);
    // Names, bar and controls.
    let x = dcx + radius + t.spacing.large;
    let w = r.right() - x;
    let (title, artist) = title_and_artist(track);
    let controls_h = if widget.shows("controls") {
        (r.h * 0.3).clamp(28.0, 42.0)
    } else {
        0.0
    };
    let line = t.font.large * 1.35;
    let mut y = r.y + (r.h * 0.08).min(8.0);
    if widget.shows("title") {
        ui.p.text(
            &title,
            Rect::new(x, y, w, line),
            TextStyle::new(t.font.large).weight(700.0),
            p.on_surface,
        );
        y += line;
    }
    if widget.shows("artist") {
        ui.p.text(
            &artist,
            Rect::new(x, y, w, line * 0.8),
            TextStyle::new(t.font.normal).weight(500.0),
            main,
        );
        y += line * 0.8;
    }
    y += t.spacing.small;
    let room = r.bottom() - controls_h - y;
    if room > 4.0 {
        progress_line(ui, widget, track, Rect::new(x, y, w, room), main);
    }
    if controls_h > 0.0 {
        let row = Rect::new(x, r.bottom() - controls_h, w, controls_h);
        transport(ui, track, row, main, main, p.on_primary);
    }
}

/// Poster: the cover large on top fading into the card, then the names,
/// the times and the controls; side by side when the widget is wide.
fn music_poster(ui: &mut Ui, widget: &Widget, card: Rect, r: Rect) {
    let t = *ui.t;
    let p = *ui.pal;
    let (main, _, _) = accent(ui, widget);
    let track = ui.state.media.clone();
    let track = track.as_ref();
    let (title, artist) = title_and_artist(track);
    let controls_h = if widget.shows("controls") {
        (r.w * 0.13).clamp(30.0, 46.0)
    } else {
        0.0
    };
    let wide = r.w > r.h * 1.25;
    let (art_rect, text_rect) = if wide {
        let side = card.h;
        (
            Rect::new(card.x, card.y, side, side),
            Rect::new(
                card.x + side + t.spacing.large,
                r.y,
                r.right() - card.x - side - t.spacing.large,
                r.h,
            ),
        )
    } else {
        let h = (card.h * 0.55).min(card.w);
        (
            Rect::new(card.x, card.y, card.w, h),
            Rect::new(
                r.x,
                card.y + h + t.spacing.small,
                r.w,
                r.bottom() - card.y - h - t.spacing.small,
            ),
        )
    };
    let radius = t.rounding.extra_large;
    // The cover fills its part of the card and melts into it.
    ui.p.clip(art_rect);
    cover_art(ui, track, art_rect.inset(-1.0), radius, main);
    ui.p.unclip();
    let fade = if wide {
        Rect::new(
            art_rect.right() - art_rect.w * 0.35,
            art_rect.y,
            art_rect.w * 0.35,
            art_rect.h,
        )
    } else {
        Rect::new(
            art_rect.x,
            art_rect.bottom() - art_rect.h * 0.4,
            art_rect.w,
            art_rect.h * 0.4,
        )
    };
    let under = match widget.background.as_str() {
        "none" => p.surface.with_alpha(0.0),
        _ => p.surface_container.with_alpha(0.9),
    };
    if wide {
        ui.p.rect(fade, 0.0, under.with_alpha(under.a * 0.5));
    } else {
        ui.p.rect_gradient(fade, 0.0, under.with_alpha(0.0), under);
    }
    let mut y = text_rect.y;
    let line = t.font.large * 1.4;
    if widget.shows("title") {
        ui.p.text(
            &title,
            Rect::new(text_rect.x, y, text_rect.w, line),
            TextStyle::new(t.font.large * 1.1).weight(750.0),
            p.on_surface,
        );
        y += line;
    }
    if widget.shows("artist") {
        ui.p.text(
            &artist,
            Rect::new(text_rect.x, y, text_rect.w, line * 0.8),
            TextStyle::new(t.font.normal).weight(500.0),
            main,
        );
        y += line * 0.8;
    }
    y += t.spacing.small;
    let room = text_rect.bottom() - controls_h - y;
    if room > 4.0 {
        progress_line(
            ui,
            widget,
            track,
            Rect::new(text_rect.x, y, text_rect.w, room),
            main,
        );
    }
    if controls_h > 0.0 {
        let row = Rect::new(
            text_rect.x,
            text_rect.bottom() - controls_h,
            text_rect.w,
            controls_h,
        );
        transport(ui, track, row, main, main, p.on_primary);
    }
}

/// Pill: small and round: the cover turning in a circle, the names, and
/// play with the song's progress as a ring around it.
fn music_pill(ui: &mut Ui, widget: &Widget, r: Rect) {
    let t = *ui.t;
    let p = *ui.pal;
    let (main, on_main, _) = accent(ui, widget);
    let track = ui.state.media.clone();
    let track = track.as_ref();
    let (title, artist) = title_and_artist(track);
    let playing = track.is_some_and(|t| t.playing);
    let side = r.h.min(64.0);
    let (ccx, ccy) = (r.x + side / 2.0, r.y + r.h / 2.0);
    let (position, duration) = position_of(track);
    // The cover, round, turning slowly.
    ui.p.rotated(position * 40.0, ccx, ccy, |painter| {
        let rect = Rect::new(ccx - side / 2.0, ccy - side / 2.0, side, side);
        match track.and_then(|t| t.artwork.clone()) {
            Some(art) => painter.image(art_key(track), &art, rect, side / 2.0),
            None => painter.circle(ccx, ccy, side / 2.0, main),
        }
    });
    ui.p.circle(ccx, ccy, side * 0.08, p.surface);
    // Play, with a ring of the song's progress.
    let play = side * 0.78;
    let pcx = r.right() - play / 2.0;
    let ring = play / 2.0 + 4.0;
    ui.p.arc(pcx, ccy, ring, 0.0, TAU, 3.0, p.on_surface.with_alpha(0.14));
    if duration > 0.0 && widget.shows("progress") {
        ui.p.arc(
            pcx,
            ccy,
            ring,
            0.0,
            TAU * (position / duration).clamp(0.0, 1.0),
            3.0,
            main,
        );
    }
    let play_rect = Rect::new(pcx - play / 2.0, ccy - play / 2.0, play, play);
    if track.is_some_and(|t| t.toggle) {
        ui.icon_button(
            play_rect,
            if playing {
                icons::PAUSE
            } else {
                icons::PLAY_ARROW
            },
            play * 0.5,
            1.0,
            Some(main),
            on_main,
            Action::Media(Control::PlayPause),
        );
    }
    // Next, when there is room.
    let mut right = pcx - ring - 6.0;
    let small = play * 0.6;
    if widget.shows("controls") && r.w > 300.0 && track.is_some_and(|t| t.next) {
        let b = Rect::new(right - small, ccy - small / 2.0, small, small);
        ui.icon_button(
            b,
            icons::SKIP_NEXT,
            small * 0.75,
            1.0,
            None,
            p.on_surface,
            Action::Media(Control::Next),
        );
        right = b.x - 4.0;
    }
    let x = r.x + side + t.spacing.large;
    let w = (right - x).max(0.0);
    let line = t.font.normal * 1.5;
    ui.p.text(
        &title,
        Rect::new(x, ccy - line, w, line),
        TextStyle::new(t.font.normal * 1.08).weight(700.0),
        p.on_surface,
    );
    ui.p.text(
        &artist,
        Rect::new(x, ccy, w, line * 0.9),
        TextStyle::new(t.font.smaller).weight(500.0),
        main,
    );
}

// ---- lyrics --------------------------------------------------------------

/// A word of the line being sung, where it is and how far it is sung.
struct SungWord {
    text: String,
    rect: Rect,
    /// 0 before it starts, 1 once it is over, between while it is sung.
    progress: f32,
    /// Seconds since it started (negative before).
    since: f32,
}

/// The line being sung at the song's position: its index and the position
/// (lyrics offset included).
fn lyric_now(ui: &Ui) -> Option<(usize, std::time::Duration)> {
    let view = ui.state.lyrics.as_ref()?;
    let timeline = ui.state.media.as_ref()?.timeline?;
    let mut position = timeline.position_at(Instant::now());
    let offset = std::time::Duration::from_millis(u64::from(view.offset_ms.unsigned_abs()));
    position = if view.offset_ms >= 0 {
        position + offset
    } else {
        position.saturating_sub(offset)
    };
    let index = norbanner_core::lyrics::index_at(&view.lines, position).or(view.current)?;
    Some((index, position))
}

/// Lays a line's words out in rows inside `area`, at the largest size that
/// fits (down to a small one), the block resting on the area's bottom.
/// Returns the words and the size used.
fn lay_words(
    ui: &mut Ui,
    line: &norbanner_core::lyrics::Line,
    position: std::time::Duration,
    next_at: Option<std::time::Duration>,
    area: Rect,
    style: TextStyle,
    max_size: f32,
) -> (Vec<SungWord>, f32) {
    // The words and when each is sung (from the lyrics' timing).
    let mut words: Vec<(String, f32, f32)> = Vec::new();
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
            .min(begin + 2.5)
            .max(begin + 0.05);
        if !text.is_empty() {
            words.push((text, begin, end));
        }
    }
    if words.is_empty() {
        words = line
            .text
            .split_whitespace()
            .map(|w| {
                (
                    w.to_string(),
                    line.at.as_secs_f32(),
                    line.at.as_secs_f32() + 0.3,
                )
            })
            .collect();
    }
    let now = position.as_secs_f32();
    // Largest size whose rows fit the height.
    let mut size = max_size;
    let rows = loop {
        let s = style_sized(style, size);
        let space = size * 0.3;
        let mut rows: Vec<Vec<(usize, f32)>> = vec![Vec::new()];
        let mut width = 0.0;
        for (i, (text, _, _)) in words.iter().enumerate() {
            let (w, _) = ui.p.measure(text, s);
            let extra = if rows.last().is_some_and(|r| !r.is_empty()) {
                space
            } else {
                0.0
            };
            if width + extra + w > area.w && rows.last().is_some_and(|r| !r.is_empty()) {
                rows.push(Vec::new());
                width = 0.0;
            } else {
                width += extra;
            }
            width += w;
            if let Some(row) = rows.last_mut() {
                row.push((i, w));
            }
        }
        let height = rows.len() as f32 * size * 1.28;
        if height <= area.h || size <= 11.0 {
            break rows;
        }
        size = (size * 0.9).max(11.0);
    };
    let line_h = size * 1.28;
    let space = size * 0.3;
    // Rows that do not fit even so: the latest ones stay (they are sung).
    let shown = ((area.h / line_h).floor() as usize).max(1);
    let skip = rows.len().saturating_sub(shown);
    let rows = &rows[skip..];
    let top = area.bottom() - rows.len() as f32 * line_h;
    let mut out = Vec::new();
    for (r, row) in rows.iter().enumerate() {
        let total: f32 =
            row.iter().map(|(_, w)| w).sum::<f32>() + space * row.len().saturating_sub(1) as f32;
        let mut x = area.x + (area.w - total) / 2.0;
        let y = top + r as f32 * line_h;
        for &(i, w) in row {
            let (text, begin, end) = &words[i];
            out.push(SungWord {
                text: text.clone(),
                rect: Rect::new(x, y, w, line_h),
                progress: ((now - begin) / (end - begin)).clamp(0.0, 1.0),
                since: now - begin,
            });
            x += w + space;
        }
    }
    (out, size)
}

fn style_sized(style: TextStyle, size: f32) -> TextStyle {
    TextStyle { size, ..style }
}

/// The lyrics, alive: words fill, pop, bob or glow as they are sung,
/// following the song; each new line slides in. Long lines wrap and shrink
/// to fit, resting at the bottom.
fn lyrics(ui: &mut Ui, widget: &Widget, card: Rect, r: Rect) {
    let t = *ui.t;
    let p = *ui.pal;
    let (main, _, _) = accent(ui, widget);
    if widget.style == "beautiful"
        && super::lyric_fx::widget(
            ui,
            card,
            r,
            t.rounding.extra_large,
            &widget.font,
            &widget.background,
        )
    {
        return;
    }
    ambient_wash(ui, widget, card, 0.5);
    let track = ui.state.media.clone();
    let mut area = r;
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
            Rect::new(r.x, r.y, r.w, head),
            TextStyle::new(t.font.smaller).weight(500.0).center(),
            p.on_surface_variant,
        );
        area = Rect::new(r.x, r.y + head, r.w, r.h - head);
    }
    let Some((index, position)) = lyric_now(ui) else {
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
    let Some(view) = ui.state.lyrics.clone() else {
        return;
    };
    let line = &view.lines[index];
    let next = view.lines.get(index + 1);
    let effect = widget.style.as_str();
    let time = anim_time(ui.now);
    // The next line, small and faint, when there is room for it.
    let mut words_area = area;
    if effect == "lines"
        && area.h > 90.0
        && let Some(next) = next.filter(|n| !n.text.is_empty())
    {
        let h = (area.h * 0.28).min(t.font.normal * 2.6);
        words_area = Rect::new(area.x, area.y, area.w, area.h - h);
        ui.p.text(
            &next.text,
            Rect::new(area.x, area.bottom() - h, area.w, h),
            TextStyle::new(t.font.normal)
                .center()
                .wrap()
                .face(&widget.font),
            p.on_surface_variant.with_alpha(0.6),
        );
    }
    let weight = if effect == "neon" { 800.0 } else { 700.0 };
    let style = TextStyle::new(20.0).weight(weight).face(&widget.font);
    let max_size = (words_area.h * 0.42).clamp(14.0, 46.0);
    let (words, size) = lay_words(
        ui,
        line,
        position,
        next.map(|n| n.at),
        words_area,
        style,
        max_size,
    );
    let style = style_sized(style, size);
    // Each new line slides up and fades in.
    let entered = (position.saturating_sub(line.at).as_secs_f32() / 0.32).clamp(0.0, 1.0);
    let ease = 1.0 - (1.0 - entered).powi(3);
    let lift = (1.0 - ease) * size * 0.8;
    let typed_chars = if effect == "typewriter" {
        // Characters typed so far: every sung word, and part of the one
        // being sung.
        words
            .iter()
            .map(|w| (w.text.chars().count() as f32 * w.progress).round() as usize)
            .collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    ui.p.faded(ease, |painter| {
        for (i, word) in words.iter().enumerate() {
            let rect = Rect::new(word.rect.x, word.rect.y + lift, word.rect.w, word.rect.h);
            let (cx, cy) = rect.center();
            let active = word.progress > 0.0 && word.progress < 1.0;
            let sung = word.progress >= 1.0;
            match effect {
                "pop" => {
                    if word.since < 0.0 {
                        painter.text(&word.text, rect, style, p.on_surface.with_alpha(0.12));
                        continue;
                    }
                    // A springy pop as the word arrives.
                    let s = word.since;
                    let scale = 1.0 + 0.45 * (-7.0 * s).exp() * (16.0 * s).cos();
                    let colour = if active { main } else { p.on_surface };
                    painter.scaled(scale.max(0.3), cx, cy, |painter| {
                        if active {
                            painter.glow(rect.inset(4.0), 8.0, main.with_alpha(0.35), 10.0);
                        }
                        painter.text(&word.text, rect, style, colour);
                    });
                }
                "wave" => {
                    let bob = (time * 3.2 + i as f32 * 0.7).sin() * size * 0.07;
                    let jump = if active {
                        -(word.progress * PI).sin() * size * 0.28
                    } else {
                        0.0
                    };
                    let moved = Rect::new(rect.x, rect.y + bob + jump, rect.w, rect.h);
                    let colour = if active {
                        main
                    } else if sung {
                        p.on_surface
                    } else {
                        p.on_surface.with_alpha(0.45)
                    };
                    painter.text(&word.text, moved, style, colour);
                }
                "neon" => {
                    let flicker = 0.86 + 0.14 * (time * 23.0 + i as f32 * 1.7).sin().abs();
                    let strength = if active {
                        1.0
                    } else if sung {
                        0.7
                    } else {
                        0.25
                    };
                    painter.glow(
                        rect.inset(6.0),
                        10.0,
                        main.with_alpha(0.5 * strength * flicker),
                        14.0,
                    );
                    let colour = if active {
                        Color::rgba(1.0, 1.0, 1.0, flicker)
                    } else {
                        main.with_alpha((0.35 + 0.65 * strength) * flicker)
                    };
                    painter.text(&word.text, rect, style, colour);
                }
                "typewriter" => {
                    let shown = typed_chars.get(i).copied().unwrap_or(0);
                    if shown == 0 {
                        continue;
                    }
                    let partial: String = word.text.chars().take(shown).collect();
                    painter.text(
                        &partial,
                        rect,
                        style,
                        if active { main } else { p.on_surface },
                    );
                    if active && (time * 2.0).fract() < 0.6 {
                        let (w, _) = painter.measure(&partial, style);
                        let x = rect.x + w + 2.0;
                        painter.rect(Rect::new(x, cy - size * 0.45, 2.0, size * 0.9), 1.0, main);
                    }
                }
                // Karaoke (and the classic two lines): colour fills each
                // word as it is sung; the word being sung grows and glows.
                _ => {
                    let bump = if active {
                        (word.progress * PI).sin() * 0.08
                    } else {
                        0.0
                    };
                    painter.scaled(1.0 + bump, cx, cy, |painter| {
                        if active {
                            painter.glow(rect.inset(5.0), 8.0, main.with_alpha(0.3), 10.0);
                        }
                        let base = if sung {
                            main
                        } else {
                            p.on_surface.with_alpha(0.5)
                        };
                        painter.text(&word.text, rect, style, base);
                        if active {
                            painter.clip(Rect::new(rect.x, rect.y, rect.w * word.progress, rect.h));
                            painter.text(&word.text, rect, style, main);
                            painter.unclip();
                        }
                    });
                }
            }
        }
    });
}

// ---- music: glass and wave -------------------------------------------------

/// Shuffle: two crossing paths with arrowheads, drawn (the icon font has no
/// such glyph).
fn draw_shuffle(ui: &mut Ui, cx: f32, cy: f32, size: f32, c: Color) {
    let h = size * 0.36;
    let w = 1.8;
    ui.p.line((cx - h, cy - h * 0.7), (cx + h, cy + h * 0.7), w, c);
    ui.p.line((cx - h, cy + h * 0.7), (cx + h, cy - h * 0.7), w, c);
    let a = h * 0.45;
    for (tip, dir) in [
        ((cx + h, cy - h * 0.7), -1.0),
        ((cx + h, cy + h * 0.7), 1.0),
    ] {
        ui.p.line(tip, (tip.0 - a, tip.1), w, c);
        ui.p.line(tip, (tip.0, tip.1 - dir * a), w, c);
    }
}

/// Repeat: a loop with an arrow; `one` adds a dot for "this song".
fn draw_repeat(ui: &mut Ui, cx: f32, cy: f32, size: f32, c: Color, one: bool) {
    let (hw, hh) = (size * 0.36, size * 0.24);
    let w = 1.8;
    ui.p.line((cx - hw, cy - hh), (cx + hw, cy - hh), w, c);
    ui.p.line((cx + hw, cy - hh), (cx + hw, cy + hh * 0.3), w, c);
    ui.p.line((cx + hw, cy + hh), (cx - hw, cy + hh), w, c);
    ui.p.line((cx - hw, cy + hh), (cx - hw, cy - hh * 0.3), w, c);
    let a = hh * 0.8;
    ui.p.line((cx + hw, cy - hh), (cx + hw - a, cy - hh - a), w, c);
    ui.p.line((cx - hw, cy + hh), (cx - hw + a, cy + hh + a), w, c);
    if one {
        ui.p.circle(cx, cy, size * 0.09, c);
    }
}

/// A toggle drawn by hand (shuffle or repeat): accent when on.
fn toggle_button(
    ui: &mut Ui,
    b: Rect,
    on: bool,
    main: Color,
    action: Action,
    kind: Control,
    repeat: Repeat,
) {
    let p = *ui.pal;
    let colour = if on { main } else { p.on_surface_variant };
    ui.button(b, b.w / 2.0, p.on_surface, action);
    let (cx, cy) = b.center();
    match kind {
        Control::Shuffle => draw_shuffle(ui, cx, cy, b.w * 0.8, colour),
        _ => draw_repeat(ui, cx, cy, b.w * 0.8, colour, repeat == Repeat::One),
    }
    if on {
        ui.p.circle(cx, b.bottom() - 2.0, 1.6, main);
    }
}

/// Little bars that dance with the music (smoothly, from the song's
/// position, while it plays).
fn equalizer(ui: &mut Ui, right: f32, top: f32, h: f32, playing: bool, c: Color) {
    let (position, _) = position_of(ui.state.media.as_ref());
    let second = position * 2.2;
    let (bar, gap) = (3.0, 3.0);
    for i in 0..4 {
        let level = if playing {
            0.35 + 0.65 * (((second * 1.7 + i as f32 * 2.3).sin() + 1.0) / 2.0)
        } else {
            0.25
        };
        let bh = (h * level).max(3.0);
        let x = right - (4 - i) as f32 * (bar + gap) + gap;
        ui.p.rect(Rect::new(x, top + h - bh, bar, bh), bar / 2.0, c);
    }
}

/// Previous, play/pause, next, with shuffle and repeat on the sides when
/// the player offers them, across `row`.
#[allow(clippy::too_many_arguments)]
fn transport(
    ui: &mut Ui,
    track: Option<&crate::media::Track>,
    row: Rect,
    main: Color,
    play_fill: Color,
    play_ink: Color,
) {
    let p = *ui.pal;
    let size = row.h;
    let small = size * 0.62;
    let playing = track.is_some_and(|t| t.playing);
    let (cx, cy) = row.center();
    let step = (row.w / 4.6).min(size * 1.5);
    // Play in the middle.
    let play = Rect::new(cx - size / 2.0, cy - size / 2.0, size, size);
    if track.is_some_and(|t| t.toggle) {
        ui.p.glow(play, size / 2.0, main.with_alpha(0.45), 10.0);
        ui.icon_button(
            play,
            if playing {
                icons::PAUSE
            } else {
                icons::PLAY_ARROW
            },
            size * 0.52,
            1.0,
            Some(play_fill),
            play_ink,
            Action::Media(Control::PlayPause),
        );
    } else {
        ui.p.icon(icons::PLAY_ARROW, cx, cy, size * 0.52, 1.0, p.outline);
    }
    let side = |ui: &mut Ui, dx: f32, glyph: char, control: Control, enabled: bool| {
        let b = Rect::new(cx + dx - small / 2.0, cy - small / 2.0, small, small);
        if enabled {
            ui.icon_button(
                b,
                glyph,
                small * 0.7,
                1.0,
                None,
                p.on_surface,
                Action::Media(control),
            );
        } else {
            ui.p.icon(glyph, cx + dx, cy, small * 0.7, 1.0, p.outline);
        }
    };
    side(
        ui,
        -step,
        icons::SKIP_PREVIOUS,
        Control::Previous,
        track.is_some_and(|t| t.previous),
    );
    side(
        ui,
        step,
        icons::SKIP_NEXT,
        Control::Next,
        track.is_some_and(|t| t.next),
    );
    if let Some(on) = track.and_then(|t| t.shuffle) {
        let b = Rect::new(
            cx - step * 2.0 - small / 2.0,
            cy - small / 2.0,
            small,
            small,
        );
        toggle_button(
            ui,
            b,
            on,
            main,
            Action::Media(Control::Shuffle),
            Control::Shuffle,
            Repeat::Off,
        );
    }
    if let Some(mode) = track.and_then(|t| t.repeat) {
        let b = Rect::new(
            cx + step * 2.0 - small / 2.0,
            cy - small / 2.0,
            small,
            small,
        );
        toggle_button(
            ui,
            b,
            mode != Repeat::Off,
            main,
            Action::Media(Control::Repeat),
            Control::Repeat,
            mode,
        );
    }
}

/// The song's cover as a soft wash of colour over the card (never its
/// shapes or letters), then the theme's surface over it so text reads.
fn ambient_wash(ui: &mut Ui, widget: &Widget, card: Rect, amount: f32) {
    if widget.background == "none" {
        return;
    }
    let Some((id, wash)) = ui.state.ambient.clone() else {
        return;
    };
    let radius = ui.t.rounding.extra_large;
    let key = state::image_key(&format!("ambient:{id}"));
    ui.p.faded(amount, |painter| painter.image(key, &wash, card, radius));
    ui.p.rect(card, radius, ui.pal.surface.with_alpha(0.28));
}

fn position_of(track: Option<&crate::media::Track>) -> (f32, f32) {
    track
        .and_then(|t| t.timeline)
        .map_or((0.0, 0.0), |timeline| {
            (
                timeline.position_at(Instant::now()).as_secs_f32(),
                timeline.duration.as_secs_f32(),
            )
        })
}

fn art_key(track: Option<&crate::media::Track>) -> u64 {
    state::image_key(&format!(
        "cover:{}:{}",
        track.map_or("", |t| &t.title),
        track
            .and_then(|t| t.artwork.as_ref())
            .map_or(0, |a| a.width)
    ))
}

fn title_and_artist(track: Option<&crate::media::Track>) -> (String, String) {
    let s = text();
    match track {
        Some(track) => (
            track.title.clone(),
            if track.artist.is_empty() {
                s.unknown_artist.to_string()
            } else {
                track.artist.clone()
            },
        ),
        None => (s.nothing_playing.to_string(), String::new()),
    }
}

/// Glass: the cover beside the title, a dancing equalizer, the times
/// around the progress bar, and the controls in a row below.
fn music_glass(ui: &mut Ui, widget: &Widget, card: Rect, r: Rect) {
    let t = *ui.t;
    let p = *ui.pal;
    let (main, _, _) = accent(ui, widget);
    let track = ui.state.media.clone();
    let track = track.as_ref();
    let radius = t.rounding.extra_large;
    let _ = radius;
    ambient_wash(ui, widget, card, 0.6);
    let (title, artist) = title_and_artist(track);
    let playing = track.is_some_and(|t| t.playing);
    // Rows: header (cover + names), times and bar, controls.
    let controls_h = (r.h * 0.3).clamp(30.0, 46.0);
    let time_h = 16.0;
    let cover = (r.h - controls_h - time_h - t.spacing.medium * 2.0).clamp(36.0, 72.0);
    let head = Rect::new(r.x, r.y, r.w, cover);
    let cover_rect = Rect::new(head.x, head.y, cover, cover);
    match track.and_then(|t| t.artwork.clone()) {
        Some(art) => {
            ui.p.image(art_key(track), &art, cover_rect, t.rounding.medium)
        }
        None => {
            ui.p.rect(cover_rect, t.rounding.medium, main.with_alpha(0.85));
            let (cx, cy) = cover_rect.center();
            ui.p.icon(icons::MUSIC_NOTE, cx, cy, cover * 0.45, 1.0, p.on_primary);
        }
    }
    let eq_w = 4.0 * 6.0;
    let text_x = cover_rect.right() + t.spacing.large;
    let text_w = head.right() - text_x - eq_w - t.spacing.medium;
    let (cy, line) = (head.y + head.h / 2.0, t.font.large * 1.35);
    ui.p.text(
        &title,
        Rect::new(text_x, cy - line, text_w, line),
        TextStyle::new(t.font.large).weight(650.0),
        p.on_surface,
    );
    ui.p.text(
        &artist,
        Rect::new(text_x, cy, text_w, line * 0.85),
        TextStyle::new(t.font.normal),
        p.on_surface_variant,
    );
    equalizer(ui, head.right(), cy - 10.0, 20.0, playing, main);
    // Times and bar.
    let y = head.bottom() + t.spacing.medium;
    let (position, duration) = position_of(track);
    let style = TextStyle::new(t.font.smaller);
    let left = format_time(position);
    let right = if duration > 0.0 {
        format!("-{}", format_time(duration - position))
    } else {
        String::new()
    };
    let (lw, _) = ui.p.measure(&left, style);
    let (rw, _) = ui.p.measure("-00:00", style);
    ui.p.text(
        &left,
        Rect::new(r.x, y, lw, time_h),
        style,
        p.on_surface_variant,
    );
    ui.p.text(
        &right,
        Rect::new(r.right() - rw, y, rw, time_h),
        style,
        p.on_surface_variant,
    );
    let bar = Rect::new(
        r.x + lw + 10.0,
        y + time_h / 2.0 - 2.0,
        r.w - lw - rw - 20.0,
        4.0,
    );
    ui.p.rect(bar, 2.0, p.on_surface.with_alpha(0.16));
    let done = if duration > 0.0 {
        (position / duration).clamp(0.0, 1.0)
    } else {
        0.0
    };
    if done > 0.0 {
        ui.p.rect(
            Rect::new(bar.x, bar.y, (bar.w * done).max(4.0), 4.0),
            2.0,
            p.on_surface.with_alpha(0.85),
        );
    }
    // Controls.
    let row = Rect::new(r.x, r.bottom() - controls_h, r.w, controls_h);
    transport(ui, track, row, main, p.on_surface, p.surface);
}

/// Wave: the player's app and name on top, the title beside a large play
/// button, and a wavy progress line between previous and next.
fn music_wave(ui: &mut Ui, widget: &Widget, card: Rect, r: Rect) {
    let t = *ui.t;
    let p = *ui.pal;
    let (main, _, container) = accent(ui, widget);
    let track = ui.state.media.clone();
    let track = track.as_ref();
    let radius = t.rounding.extra_large;
    let _ = radius;
    ambient_wash(ui, widget, card, 0.85);
    let (title, artist) = title_and_artist(track);
    let playing = track.is_some_and(|t| t.playing);
    // Top: the app's icon and name.
    let badge = 26.0;
    let app = track.map(|t| t.app.clone()).unwrap_or_default();
    let app_id = format!("shell:AppsFolder\\{app}");
    let app_name = ui.state.icons.name(&app_id).unwrap_or_else(|| {
        app.trim_end_matches(".exe")
            .rsplit(['\\', '!', '.'])
            .next()
            .unwrap_or_default()
            .to_string()
    });
    let b = Rect::new(r.x, r.y, badge, badge);
    ui.p.circle(
        b.x + badge / 2.0,
        b.y + badge / 2.0,
        badge / 2.0,
        p.surface_container_highest,
    );
    match (!app.is_empty())
        .then(|| ui.state.icons.get(&app_id))
        .flatten()
    {
        Some(icon) => {
            ui.p.image_fit(state::image_key(&app_id), &icon, b.inset(4.0))
        }
        None => ui.p.icon(
            icons::MUSIC_NOTE,
            b.x + badge / 2.0,
            b.y + badge / 2.0,
            16.0,
            1.0,
            main,
        ),
    }
    if !app_name.is_empty() {
        let style = TextStyle::new(t.font.smaller).weight(600.0);
        let (w, _) = ui.p.measure(&app_name, style);
        let chip = Rect::new(r.right() - w - 20.0, r.y + 1.0, w + 20.0, badge - 2.0);
        ui.p.rect(chip, chip.h / 2.0, p.on_surface.with_alpha(0.08));
        ui.p.rect(
            chip.inset(0.5),
            chip.h / 2.0,
            Color::rgba(0.0, 0.0, 0.0, 0.0),
        );
        ui.p.text(&app_name, chip, style.center(), p.on_surface);
    }
    // Middle: title and artist beside the big play button.
    let bottom_h = 30.0;
    let mid = Rect::new(
        r.x,
        b.bottom() + t.spacing.small,
        r.w,
        r.bottom() - bottom_h - b.bottom() - t.spacing.medium,
    );
    let button = mid.h.clamp(34.0, 56.0);
    let play = Rect::new(
        mid.right() - button,
        mid.y + (mid.h - button) / 2.0,
        button,
        button,
    );
    if track.is_some_and(|t| t.toggle) {
        ui.p.rect(play, button * 0.32, container);
        ui.button(
            play,
            button * 0.32,
            p.on_primary_container,
            Action::Media(Control::PlayPause),
        );
        let (cx, cy) = play.center();
        ui.p.icon(
            if playing {
                icons::PAUSE
            } else {
                icons::PLAY_ARROW
            },
            cx,
            cy,
            button * 0.5,
            1.0,
            p.on_primary_container,
        );
    }
    let text_w = play.x - mid.x - t.spacing.medium;
    let line = t.font.large * 1.4;
    let cy = mid.y + mid.h / 2.0;
    ui.p.text(
        &title.to_uppercase(),
        Rect::new(mid.x, cy - line, text_w, line),
        TextStyle::new(t.font.large).weight(750.0),
        p.on_surface,
    );
    ui.p.text(
        &artist.to_uppercase(),
        Rect::new(mid.x, cy, text_w, line * 0.8),
        TextStyle::new(t.font.smaller).weight(500.0),
        p.on_surface_variant,
    );
    // Bottom: previous, the wave, next, shuffle, repeat.
    let row = Rect::new(r.x, r.bottom() - bottom_h, r.w, bottom_h);
    let s = bottom_h * 0.8;
    let (_, rcy) = row.center();
    let mut x = row.x;
    let prev = Rect::new(x, rcy - s / 2.0, s, s);
    if track.is_some_and(|t| t.previous) {
        ui.icon_button(
            prev,
            icons::SKIP_PREVIOUS,
            s * 0.75,
            1.0,
            None,
            p.on_surface,
            Action::Media(Control::Previous),
        );
    }
    x += s + 6.0;
    let toggles = usize::from(track.and_then(|t| t.shuffle).is_some())
        + usize::from(track.and_then(|t| t.repeat).is_some());
    let right_w = s * (1 + toggles) as f32 + 6.0 * (1 + toggles) as f32;
    let wave = Rect::new(x, rcy - 6.0, row.right() - right_w - x - 6.0, 12.0);
    let (position, duration) = position_of(track);
    let done = if duration > 0.0 {
        (position / duration).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let split = wave.x + wave.w * done;
    // Played: a gentle wave that drifts while playing; to come: flat.
    let phase = if playing { position * 5.0 } else { 0.0 };
    let mut last = (wave.x, rcy);
    let mut px = wave.x;
    while px < split {
        let nx = (px + 3.0).min(split);
        let ny = rcy + (nx / 7.0 + phase).sin() * 3.0;
        ui.p.line(last, (nx, ny), 2.4, main);
        last = (nx, ny);
        px = nx;
    }
    ui.p.line(
        (split, rcy),
        (wave.right(), rcy),
        2.4,
        p.on_surface.with_alpha(0.25),
    );
    ui.p.circle(split, rcy, 5.0, main);
    let mut x = wave.right() + 6.0;
    let next = Rect::new(x, rcy - s / 2.0, s, s);
    if track.is_some_and(|t| t.next) {
        ui.icon_button(
            next,
            icons::SKIP_NEXT,
            s * 0.75,
            1.0,
            None,
            p.on_surface,
            Action::Media(Control::Next),
        );
    }
    x += s + 6.0;
    if let Some(on) = track.and_then(|t| t.shuffle) {
        toggle_button(
            ui,
            Rect::new(x, rcy - s / 2.0, s, s),
            on,
            main,
            Action::Media(Control::Shuffle),
            Control::Shuffle,
            Repeat::Off,
        );
        x += s + 6.0;
    }
    if let Some(mode) = track.and_then(|t| t.repeat) {
        toggle_button(
            ui,
            Rect::new(x, rcy - s / 2.0, s, s),
            mode != Repeat::Off,
            main,
            Action::Media(Control::Repeat),
            Control::Repeat,
            mode,
        );
    }
}

// ---- Claude ----------------------------------------------------------------

/// Claude Code's tokens: today in large, the last five hours and the week,
/// and a bar for each of the last seven days.
fn claude(ui: &mut Ui, widget: &Widget, r: Rect) {
    use norbanner_shell::claude_usage::short;
    let t = *ui.t;
    let p = *ui.pal;
    let (main, _, _) = accent(ui, widget);
    // Header: the name and the model last used.
    let head = t.font.normal * 1.6;
    ui.p.icon(
        icons::TERMINAL,
        r.x + 9.0,
        r.y + head / 2.0,
        18.0,
        1.0,
        main,
    );
    ui.p.text(
        "Claude Code",
        Rect::new(r.x + 24.0, r.y, r.w * 0.6, head),
        TextStyle::new(t.font.normal).weight(650.0),
        p.on_surface,
    );
    let Some(usage) = ui.state.claude.clone() else {
        ui.p.text(
            crate::strings::word("reading"),
            Rect::new(r.x, r.y + head, r.w, r.h - head),
            TextStyle::new(t.font.normal).center(),
            p.on_surface_variant,
        );
        return;
    };
    if !usage.found {
        ui.p.text(
            crate::strings::word("no_claude"),
            Rect::new(r.x, r.y + head, r.w, r.h - head),
            TextStyle::new(t.font.normal).center().wrap(),
            p.on_surface_variant,
        );
        return;
    }
    let model = usage.model.trim_start_matches("claude-").to_string();
    if !model.is_empty() {
        let style = TextStyle::new(t.font.smaller).weight(600.0);
        let (w, _) = ui.p.measure(&model, style);
        let chip = Rect::new(r.right() - w - 16.0, r.y + 2.0, w + 16.0, head - 4.0);
        ui.p.rect(chip, chip.h / 2.0, main.with_alpha(0.18));
        ui.p.text(&model, chip, style.center(), main);
    }
    let body = Rect::new(
        r.x,
        r.y + head + t.spacing.small,
        r.w,
        r.h - head - t.spacing.small,
    );
    let chart_style = widget.style == "chart";
    let chart_w = if chart_style {
        body.w
    } else {
        (body.w * 0.42).min(150.0)
    };
    // Today, large.
    let numbers = Rect::new(
        body.x,
        body.y,
        if chart_style {
            body.w
        } else {
            body.w - chart_w - t.spacing.medium
        },
        if chart_style { body.h * 0.42 } else { body.h },
    );
    let big = (numbers.h * 0.42).clamp(18.0, 44.0);
    ui.p.text_gradient(
        &short(usage.today.all()),
        Rect::new(numbers.x, numbers.y, numbers.w, big * 1.2),
        TextStyle::new(big).weight(750.0),
        main,
        p.secondary,
    );
    ui.p.text(
        crate::strings::word("tokens_today"),
        Rect::new(
            numbers.x,
            numbers.y + big * 1.2,
            numbers.w,
            t.font.smaller * 1.5,
        ),
        TextStyle::new(t.font.smaller).weight(500.0),
        p.on_surface_variant,
    );
    // The last five hours and the week, one per line, the number in the
    // accent.
    let line_h = t.font.smaller * 1.5;
    let mut y = numbers.y + big * 1.2 + t.font.smaller * 1.6;
    for (key, n) in [
        ("last_5h", usage.five_hours.all()),
        ("week", usage.week.all()),
    ] {
        if y + line_h > numbers.bottom() + 1.0 {
            break;
        }
        let style = TextStyle::new(t.font.smaller);
        let label = crate::strings::word(key);
        let (lw, _) = ui.p.measure(label, style);
        ui.p.text(
            label,
            Rect::new(numbers.x, y, lw, line_h),
            style,
            p.on_surface_variant,
        );
        ui.p.text(
            &short(n),
            Rect::new(numbers.x + lw + 8.0, y, numbers.w - lw - 8.0, line_h),
            style.weight(650.0),
            p.on_surface,
        );
        y += line_h;
    }
    // Seven days of bars, today brightest.
    let chart = if chart_style {
        Rect::new(
            body.x,
            numbers.bottom() + t.spacing.small,
            body.w,
            body.bottom() - numbers.bottom() - t.spacing.small,
        )
    } else {
        Rect::new(body.right() - chart_w, body.y, chart_w, body.h)
    };
    let label_h = 14.0;
    let most = usage.days.iter().copied().max().unwrap_or(0).max(1) as f32;
    let slot = chart.w / 7.0;
    let first = (ui.state.clock.weekday + 1) % 7;
    for (i, &n) in usage.days.iter().enumerate() {
        let x = chart.x + slot * i as f32;
        let full = chart.h - label_h - 2.0;
        let h = (full * n as f32 / most).max(3.0);
        let bar = Rect::new(x + slot * 0.2, chart.y + full - h, slot * 0.6, h);
        let today = i == 6;
        ui.p.rect(
            bar,
            bar.w.min(6.0) / 2.0,
            if today { main } else { main.with_alpha(0.35) },
        );
        let wd = (first + i as u32) % 7;
        let name = format_date(2023, 1, 1 + wd, "ddd");
        let initial: String = name.chars().take(1).collect::<String>().to_uppercase();
        ui.p.text(
            &initial,
            Rect::new(x, chart.bottom() - label_h, slot, label_h),
            TextStyle::new(10.0)
                .center()
                .weight(if today { 700.0 } else { 400.0 }),
            if today {
                p.on_surface
            } else {
                p.on_surface_variant
            },
        );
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
        "Claude",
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
