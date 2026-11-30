//! The app's side of the desktop: one layer per screen, drawn only when
//! something on it changed and windows do not cover it; editing (drag,
//! resize, restyle, add, remove) and writing notes.

use std::{sync::Arc, thread, time::Instant};

use norbanner_config::{WIDGET_PARTS, WIDGET_STYLES, Widget, widget_min_size};
use norbanner_core::geom::Rect;
use norbanner_shell::desktop_items::{self, DesktopItem};
use windows::Win32::{
    Foundation::POINT,
    UI::{
        Input::KeyboardAndMouse::{
            GetDoubleClickTime, VIRTUAL_KEY, VK_BACK, VK_ESCAPE, VK_RETURN, VK_V,
        },
        WindowsAndMessaging::{GetCursorPos, SetForegroundWindow},
    },
};

use super::{App, Work, wake};
use crate::{
    actions::{Action, Desk},
    desktop::{DesktopLayer, Drag, Grab},
    menu::Entry,
    modules::widgets::{self, CELL, DeskIcon, DeskView, GRID},
    strings::{self, word},
    tokens::Tokens,
    ui::{HitKind, Ui},
};

const COLORS: [&str; 3] = ["primary", "secondary", "tertiary"];
const BACKGROUNDS: [&str; 3] = ["glass", "solid", "none"];
/// Icons of the widget kinds, in `widgets::KINDS` order.
const WIDGET_GLYPHS: [char; 7] = [
    crate::icons::SCHEDULE,
    crate::icons::MUSIC_NOTE,
    crate::icons::CHAT,
    crate::icons::APPS,
    crate::icons::CONTENT_PASTE,
    crate::icons::MEMORY,
    crate::icons::TERMINAL,
];

/// Tilt presets of the widget menu: degrees and their words.
const TILTS: [(f32, &str); 5] = [
    (0.0, "tilt_none"),
    (14.0, "tilt_left"),
    (26.0, "tilt_left_strong"),
    (-14.0, "tilt_right"),
    (-26.0, "tilt_right_strong"),
];

/// A desktop item held by the pointer.
#[derive(Clone, Debug)]
pub struct IconDrag {
    pub id: String,
    /// The layer it was picked on, and where.
    pub layer: usize,
    pub from: (f32, f32),
    /// It has moved far enough to be a drag rather than a click.
    pub moved: bool,
}

impl App {
    /// Creates, moves or removes desktop layers to match the screens (none
    /// while the desktop is turned off).
    pub(super) fn sync_desks(&mut self) {
        if !self.config.desktop.enabled {
            self.desks.clear();
            self.desk_editing = false;
            self.desk_note = None;
            return;
        }
        let screens: Vec<(isize, windows::Win32::Foundation::RECT, f32)> = self
            .screens
            .iter()
            .map(|s| (s.monitor, s.rect, s.scale))
            .collect();
        self.desks
            .retain(|d| screens.iter().any(|(m, _, _)| *m == d.monitor));
        for (monitor, rect, scale) in screens {
            if let Some(desk) = self.desks.iter_mut().find(|d| d.monitor == monitor) {
                if (desk.rect != rect || (desk.scale - scale).abs() > f32::EPSILON)
                    && let Err(error) = desk.relocate(&self.gpu, rect, scale)
                {
                    norbanner_shell::log::line(&format!("desktop: {error:#}"));
                }
            } else {
                match DesktopLayer::new(&self.gpu, monitor, rect, scale) {
                    Ok(desk) => self.desks.push(desk),
                    Err(error) => {
                        norbanner_shell::log::line(&format!("desktop: {error:#}"));
                    }
                }
            }
        }
        self.keep_desks_low();
        for desk in &mut self.desks {
            desk.check_covered();
            desk.dirty = true;
        }
        if self.state.wallpaper.is_none() {
            self.load_backdrop();
        }
        self.request_desk_items();
    }

    /// Lists the Desktop folder off the UI thread (and, the first time,
    /// where Windows' desktop shows each item).
    pub(super) fn request_desk_items(&mut self) {
        if self.desks.is_empty() || !self.config.desktop.icons {
            return;
        }
        self.desk_items_stamp = desktop_items::stamp();
        let tx = self.work_tx.clone();
        let control = self.control.0 as isize;
        let first = self.config.desktop.icon_cells.is_empty();
        let _ = thread::Builder::new()
            .name("desktop-items".into())
            .spawn(move || {
                // SAFETY: COM for this worker thread only.
                let _ = unsafe {
                    windows::Win32::System::Com::CoInitializeEx(
                        None,
                        windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
                    )
                };
                let items = desktop_items::list();
                let layout = if first {
                    desktop_items::windows_layout()
                } else {
                    Vec::new()
                };
                let _ = tx.send(Work::DeskItems(items, layout));
                wake(control);
            });
    }

    /// The Desktop folder's items arrived: places new ones, the first time
    /// where Windows' desktop had them.
    pub(super) fn desk_items_arrived(
        &mut self,
        items: Vec<DesktopItem>,
        layout: &[(String, i32, i32)],
    ) {
        if !layout.is_empty()
            && self.config.desktop.icon_cells.is_empty()
            && let Some(main) = (0..self.desks.len()).find(|&i| self.desk_number(i) == 0)
        {
            {
                let desk = &self.desks[main];
                let work = desk.work_area();
                let s = desk.scale;
                for (id, x, y) in layout {
                    let lx = *x as f32 / s - work.x;
                    let ly = *y as f32 / s - work.y;
                    let col = (lx / CELL.0).round().max(0.0) as u32;
                    let row = (ly / CELL.1).round().max(0.0) as u32;
                    self.config
                        .desktop
                        .icon_cells
                        .entry(id.to_lowercase())
                        .or_insert([col, row]);
                }
                self.save_icon_cells();
            }
        }
        for item in &items {
            let _ = self.state.icons.get(&item.id);
        }
        self.desk_items = items;
        self.mark_desks_dirty();
    }

    /// Where each item goes on the main screen: saved cells first, then
    /// the first free cells, column by column as Windows fills them.
    fn icon_layout(&self, desk: &DesktopLayer) -> Vec<DeskIcon> {
        if !self.config.desktop.icons {
            return Vec::new();
        }
        let work = desk.work_area();
        let cols = (work.w / CELL.0).floor().max(1.0) as u32;
        let rows = (work.h / CELL.1).floor().max(1.0) as u32;
        let blocked = self.widget_cells(desk, work, cols, rows);
        let saved: Vec<Option<(u32, u32)>> = self
            .desk_items
            .iter()
            .map(|item| {
                self.config
                    .desktop
                    .icon_cells
                    .get(&item.id.to_lowercase())
                    .map(|[c, r]| (*c, *r))
            })
            .collect();
        let cells = widgets::place_icons(cols, rows, &blocked, &saved);
        self.desk_items
            .iter()
            .zip(cells)
            .filter_map(|(item, cell)| {
                let (c, r) = cell?;
                Some(DeskIcon {
                    id: item.id.clone(),
                    name: item.name.clone(),
                    rect: Rect::new(
                        work.x + c as f32 * CELL.0,
                        work.y + r as f32 * CELL.1,
                        CELL.0,
                        CELL.1,
                    ),
                    selected: self.desk_selected.as_deref() == Some(item.id.as_str()),
                })
            })
            .collect()
    }

    /// Which cells of the main screen's icon grid widgets cover.
    fn widget_cells(&self, desk: &DesktopLayer, work: Rect, cols: u32, rows: u32) -> Vec<bool> {
        let bounds = desk.bounds();
        let rects: Vec<Rect> = self
            .config
            .desktop
            .widgets
            .iter()
            .filter(|w| w.screen == 0)
            .map(|w| widgets::rect_of(w, bounds))
            .collect();
        widgets::blocked_cells((work.x, work.y), cols, rows, &rects)
    }

    fn save_icon_cells(&mut self) {
        let cells = self.config.desktop.icon_cells.clone();
        self.save_config(|c| c.desktop.icon_cells = cells);
    }

    /// Reads Claude Code's logs on a worker (only what is new since the
    /// last time) and sends the totals back.
    pub(super) fn request_claude(&self) {
        use std::sync::atomic::Ordering;
        if self.claude_busy.swap(true, Ordering::AcqRel) {
            return;
        }
        let tracker = Arc::clone(&self.claude);
        let busy = Arc::clone(&self.claude_busy);
        let tx = self.work_tx.clone();
        let control = self.control.0 as isize;
        let spawned = thread::Builder::new()
            .name("claude-usage".into())
            .spawn(move || {
                let usage = tracker.lock().ok().map(|mut tracker| {
                    tracker.refresh(
                        std::time::SystemTime::now(),
                        norbanner_shell::claude_usage::local_offset(),
                    )
                });
                busy.store(false, Ordering::Release);
                if let Some(usage) = usage {
                    let _ = tx.send(Work::Claude(usage));
                    wake(control);
                }
            });
        if spawned.is_err() {
            self.claude_busy.store(false, Ordering::Release);
        }
    }

    /// Whether a widget on the desktop shows what is playing.
    pub(super) fn desk_shows_media(&self) -> bool {
        !self.desks.is_empty()
            && self
                .config
                .desktop
                .widgets
                .iter()
                .any(|w| w.kind == "music" || w.kind == "lyrics")
    }

    /// Whether a widget on the desktop shows lyrics.
    pub(super) fn desk_wants_lyrics(&self) -> bool {
        !self.desks.is_empty()
            && self
                .config
                .desktop
                .widgets
                .iter()
                .any(|w| w.kind == "lyrics" || (w.kind == "music" && w.shows("lyrics")))
    }

    fn desk_ids(&self) -> Vec<isize> {
        self.desks.iter().map(DesktopLayer::id).collect()
    }

    /// Puts each layer back right in front of Windows' desktop.
    pub(super) fn keep_desks_low(&self) {
        let ids = self.desk_ids();
        for desk in &self.desks {
            desk.keep_low(&ids);
        }
    }

    /// Which screen number (0 = main, then left to right) a layer shows,
    /// the number widgets are stored with.
    fn desk_number(&self, index: usize) -> u32 {
        let main = |d: &DesktopLayer| {
            d.rect.left <= 0 && d.rect.top <= 0 && d.rect.right > 0 && d.rect.bottom > 0
        };
        let mut order: Vec<usize> = (0..self.desks.len()).collect();
        order.sort_by_key(|&i| {
            (
                !main(&self.desks[i]),
                self.desks[i].rect.left,
                self.desks[i].rect.top,
            )
        });
        order.iter().position(|&i| i == index).unwrap_or(0) as u32
    }

    pub(super) fn desk_index(&self, hwnd: isize) -> Option<usize> {
        self.desks.iter().position(|d| d.id() == hwnd)
    }

    pub(super) fn mark_desks_dirty(&mut self) {
        for desk in &mut self.desks {
            desk.dirty = true;
        }
    }

    /// Whether a layer has something to draw now.
    pub(super) fn desk_wants_frame(&self) -> bool {
        self.desks
            .iter()
            .any(|d| d.dirty && (!d.covered || d.raised()))
    }

    /// Once a second: what changes with time redraws, the load is sampled
    /// for a system widget, and layers learn whether windows cover them.
    pub(super) fn desk_second(&mut self, clock_minute_changed: bool) {
        if self.desks.is_empty() {
            return;
        }
        for desk in &mut self.desks {
            desk.check_covered();
        }
        if self.config.desktop.icons && desktop_items::stamp() != self.desk_items_stamp {
            self.request_desk_items();
        }
        // Claude Code's tokens: every half minute while a widget shows them.
        let claude_shown = self
            .config
            .desktop
            .widgets
            .iter()
            .any(|w| w.kind == "claude")
            && self.desks.iter().any(|d| !d.covered || d.raised());
        if claude_shown
            && (self.state.claude.is_none() || self.state.clock.second.is_multiple_of(30))
        {
            self.request_claude();
        }
        let playing = self.state.media.as_ref().is_some_and(|t| t.playing);
        let numbers: Vec<u32> = (0..self.desks.len()).map(|i| self.desk_number(i)).collect();
        let mut sample = false;
        for (i, desk) in self.desks.iter_mut().enumerate() {
            if desk.covered && !desk.raised() {
                continue;
            }
            let shown = self
                .config
                .desktop
                .widgets
                .iter()
                .filter(|w| w.screen == numbers[i]);
            let mut needs = false;
            for widget in shown {
                needs |= match widget.kind.as_str() {
                    "clock" => widget.shows("seconds") || clock_minute_changed,
                    "music" => playing,
                    "calendar" => clock_minute_changed,
                    "system" => {
                        sample = true;
                        true
                    }
                    _ => false,
                };
            }
            desk.dirty |= needs;
        }
        if sample {
            self.state.usage = self.sampler.sample();
        }
    }

    /// Draws the layers that changed and show.
    pub(super) fn draw_desks(&mut self, now: Instant) {
        let view = DeskView {
            editing: self.desk_editing,
            note: self.desk_note,
            screen: 0,
            caret: true,
        };
        let numbers: Vec<u32> = (0..self.desks.len()).map(|i| self.desk_number(i)).collect();
        let palette = self.theme.palette;
        let icon_sets: Vec<Vec<DeskIcon>> = self
            .desks
            .iter()
            .enumerate()
            .map(|(i, desk)| {
                if numbers[i] == 0 {
                    self.icon_layout(desk)
                } else {
                    Vec::new()
                }
            })
            .collect();
        let dragged_icon = self.desk_icon_drag.clone().filter(|d| d.moved);
        for (i, desk) in self.desks.iter_mut().enumerate() {
            if !desk.dirty || (desk.covered && !desk.raised()) {
                continue;
            }
            let icons = &icon_sets[i];
            let dragged = dragged_icon.as_ref().and_then(|drag| {
                let at = icons.iter().position(|icon| icon.id == drag.id)?;
                Some((at, desk.pointer?))
            });
            desk.dirty = false;
            let tokens = Tokens::for_scale(&self.config, desk.scale);
            let bounds = desk.bounds();
            let pointer = desk.pointer;
            let pressed = desk.pressed.is_some() || desk.drag.is_some();
            let scale = desk.scale;
            let mut hits = Vec::new();
            let mut placed = Vec::new();
            let config = &self.config;
            let state = &self.state;
            let view = DeskView {
                screen: numbers[i],
                ..view
            };
            let drawn = self.gpu.frame_clear(desk.surface(), 96.0 * scale, |p| {
                let mut ui = Ui {
                    p,
                    pal: &palette,
                    t: &tokens,
                    config,
                    state,
                    hits: &mut hits,
                    pointer,
                    pressed,
                    now,
                    layer: palette.surface_container,
                };
                placed = widgets::draw(
                    &mut ui,
                    bounds,
                    &config.desktop.widgets,
                    view,
                    icons,
                    dragged,
                );
            });
            desk.icons = icons
                .iter()
                .map(|icon| (icon.id.clone(), icon.rect))
                .collect();
            if let Err(error) = drawn {
                norbanner_shell::log::line(&format!("could not draw the desktop: {error:#}"));
            }
            desk.hits = hits;
            desk.placed = placed;
        }
    }

    /// Follows the pointer over the layers: whether they take the mouse,
    /// and hover feedback.
    pub(super) fn desk_poll(&mut self) {
        if self.desks.is_empty() {
            return;
        }
        let mut point = POINT::default();
        // SAFETY: Out-pointer is a valid local.
        if unsafe { GetCursorPos(&mut point) }.is_err() {
            return;
        }
        for desk in &mut self.desks {
            let r = desk.rect;
            let inside =
                point.x >= r.left && point.x < r.right && point.y >= r.top && point.y < r.bottom;
            let logical = inside.then(|| desk.to_logical(point.x - r.left, point.y - r.top));
            let before = desk.pointer.and_then(|(x, y)| {
                desk.hits
                    .iter()
                    .rev()
                    .find(|h| h.rect.contains(x, y))
                    .map(|h| h.rect)
            });
            let after = logical.and_then(|(x, y)| {
                desk.hits
                    .iter()
                    .rev()
                    .find(|h| h.rect.contains(x, y))
                    .map(|h| h.rect)
            });
            if before != after {
                desk.dirty = true;
            }
            desk.pointer = logical;
            desk.update_transparency(logical, point);
        }
    }

    fn desk_action_at(&self, i: usize, x: f32, y: f32) -> Option<Action> {
        self.desks[i]
            .hits
            .iter()
            .rev()
            .find(|h| h.rect.contains(x, y))
            .and_then(|h| match &h.kind {
                HitKind::Click(action) => Some(action.clone()),
                _ => None,
            })
    }

    pub(super) fn desk_mouse_move(&mut self, i: usize, x: i32, y: i32) {
        let (lx, ly) = self.desks[i].to_logical(x, y);
        self.desks[i].pointer = Some((lx, ly));
        if let Some(drag) = &mut self.desk_icon_drag
            && drag.layer == i
        {
            let (dx, dy) = (lx - drag.from.0, ly - drag.from.1);
            if drag.moved || dx * dx + dy * dy > 36.0 {
                drag.moved = true;
                self.desks[i].dirty = true;
            }
            return;
        }
        let Some(mut drag) = self.desks[i].drag else {
            return;
        };
        if !drag.moved {
            let (dx, dy) = (lx - drag.from.0, ly - drag.from.1);
            if dx * dx + dy * dy < 25.0 {
                return;
            }
            drag.moved = true;
            self.desks[i].drag = Some(drag);
        }
        let bounds = self.desks[i].bounds();
        let Some(widget) = self.config.desktop.widgets.get_mut(drag.widget) else {
            return;
        };
        let (dx, dy) = (lx - drag.from.0, ly - drag.from.1);
        let snap = |v: f32| (v / GRID).round() * GRID;
        match drag.grab {
            Grab::Move => {
                let x = snap(drag.start.x + dx).clamp(0.0, (bounds.w - drag.start.w).max(0.0));
                let y = snap(drag.start.y + dy).clamp(0.0, (bounds.h - drag.start.h).max(0.0));
                widget.x = x / bounds.w;
                widget.y = y / bounds.h;
            }
            Grab::Resize => {
                let (min_w, min_h) = widget_min_size(&widget.kind);
                widget.width = snap(drag.start.w + dx).clamp(min_w, bounds.w - drag.start.x);
                widget.height = snap(drag.start.h + dy).clamp(min_h, bounds.h - drag.start.y);
            }
        }
        self.desks[i].dirty = true;
    }

    pub(super) fn desk_mouse_down(&mut self, i: usize, x: i32, y: i32, right: bool) {
        let (lx, ly) = self.desks[i].to_logical(x, y);
        self.desks[i].pointer = Some((lx, ly));
        if right {
            return;
        }
        if let Some(action) = self.desk_action_at(i, lx, ly) {
            self.desks[i].pressed = Some(action);
            self.desks[i].dirty = true;
            return;
        }
        if !self.desk_editing {
            // A widget moves by dragging it, without editing the desktop.
            if let Some((widget, r)) = self.desks[i]
                .placed
                .iter()
                .rev()
                .find(|(_, r)| r.contains(lx, ly))
                .copied()
            {
                self.desks[i].drag = Some(Drag {
                    widget,
                    grab: Grab::Move,
                    from: (lx, ly),
                    start: r,
                    moved: false,
                });
                return;
            }
            let on_widget = false;
            let icon = if on_widget {
                None
            } else {
                self.desks[i]
                    .icons
                    .iter()
                    .find(|(_, r)| r.contains(lx, ly))
                    .map(|(id, _)| id.clone())
            };
            if icon != self.desk_selected && !on_widget {
                self.desk_selected.clone_from(&icon);
                self.desks[i].dirty = true;
            }
            if let Some(id) = icon {
                self.desk_icon_drag = Some(IconDrag {
                    id,
                    layer: i,
                    from: (lx, ly),
                    moved: false,
                });
            }
            return;
        }
        let under = self.desks[i]
            .placed
            .iter()
            .rev()
            .find(|(_, r)| r.contains(lx, ly))
            .copied();
        if let Some((widget, r)) = under {
            let grab = if widgets::grip(r).contains(lx, ly) {
                Grab::Resize
            } else {
                Grab::Move
            };
            self.desks[i].drag = Some(Drag {
                widget,
                grab,
                from: (lx, ly),
                start: r,
                moved: false,
            });
        }
    }

    pub(super) fn desk_mouse_up(&mut self, i: usize, x: i32, y: i32, right: bool) {
        let (lx, ly) = self.desks[i].to_logical(x, y);
        let pressed = self.desks[i].pressed.take();
        self.desks[i].dirty = true;
        if let Some(drag) = self.desks[i].drag.take() {
            if drag.moved {
                self.settle_widget(i, drag);
                self.save_desktop();
            } else if self.desk_note.is_some() {
                self.finish_note();
            }
            return;
        }
        if let Some(drag) = self.desk_icon_drag.take() {
            if drag.moved {
                self.drop_icon(i, &drag.id, lx, ly);
            } else {
                self.click_icon(&drag.id);
            }
            return;
        }
        if right {
            self.desk_menu(i, lx, ly, x, y);
            return;
        }
        let released = self.desk_action_at(i, lx, ly);
        if let (Some(pressed), Some(released)) = (pressed, released)
            && pressed == released
        {
            self.perform(pressed);
        } else if self.desk_note.is_some() {
            // A click elsewhere ends writing.
            self.finish_note();
        }
    }

    /// A right-click on the desktop: the menu of the widget or item under
    /// the pointer, or the desktop's own.
    fn desk_menu(&mut self, i: usize, lx: f32, ly: f32, x: i32, y: i32) {
        let at = (self.desks[i].rect.left + x, self.desks[i].rect.top + y);
        let widget = self.desks[i]
            .placed
            .iter()
            .rev()
            .find(|(_, r)| r.contains(lx, ly))
            .map(|(w, _)| *w);
        if let Some(widget) = widget {
            return self.widget_menu(i, widget, at);
        }
        let icon = self.desks[i]
            .icons
            .iter()
            .find(|(_, r)| r.contains(lx, ly))
            .map(|(id, _)| id.clone());
        if let Some(id) = icon {
            self.desk_selected = Some(id.clone());
            self.mark_desks_dirty();
            return self.icon_menu(i, &id, at);
        }
        self.desktop_menu(i, at);
    }

    fn show_menu(&self, i: usize, at: (i32, i32), entries: &[Entry]) -> Option<u32> {
        crate::menu::show_entries(self.menu_ctx(), self.desks[i].hwnd, at.0, at.1, entries)
    }

    /// A widget's menu: its style, the pieces it shows, its colour,
    /// background and tilt; editing the desktop; removing it.
    fn widget_menu(&mut self, i: usize, index: usize, at: (i32, i32)) {
        let Some(widget) = self.config.desktop.widgets.get(index).cloned() else {
            return;
        };
        let s = strings::text();
        let styles: &[&str] = WIDGET_STYLES
            .iter()
            .find(|(k, _)| *k == widget.kind)
            .map_or(&[], |(_, styles)| styles);
        let parts: &[(&str, bool)] = WIDGET_PARTS
            .iter()
            .find(|(k, _)| *k == widget.kind)
            .map_or(&[], |(_, parts)| parts);
        let mut entries = Vec::new();
        if styles.len() > 1 {
            entries.push(Entry::SubIcon(
                word("menu_style").into(),
                crate::icons::BRUSH,
                styles
                    .iter()
                    .enumerate()
                    .map(|(n, style)| {
                        Entry::Check(100 + n as u32, word(style).into(), widget.style == *style)
                    })
                    .collect(),
            ));
        }
        if !parts.is_empty() {
            entries.push(Entry::SubIcon(
                word("menu_show").into(),
                crate::icons::APPS,
                parts
                    .iter()
                    .enumerate()
                    .map(|(n, (part, _))| {
                        Entry::Check(200 + n as u32, word(part).into(), widget.shows(part))
                    })
                    .collect(),
            ));
        }
        entries.push(Entry::SubIcon(
            word("menu_color").into(),
            crate::icons::PALETTE,
            COLORS
                .iter()
                .enumerate()
                .map(|(n, c)| Entry::Check(300 + n as u32, word(c).into(), widget.color == *c))
                .collect(),
        ));
        entries.push(Entry::SubIcon(
            word("menu_background").into(),
            crate::icons::WALLPAPER,
            BACKGROUNDS
                .iter()
                .enumerate()
                .map(|(n, b)| Entry::Check(400 + n as u32, word(b).into(), widget.background == *b))
                .collect(),
        ));
        entries.push(Entry::SubIcon(
            word("menu_tilt").into(),
            crate::icons::DEPLOYED_CODE,
            TILTS
                .iter()
                .enumerate()
                .map(|(n, (deg, key))| {
                    Entry::Check(
                        500 + n as u32,
                        word(key).into(),
                        (widget.tilt - deg).abs() < 0.5,
                    )
                })
                .collect(),
        ));
        entries.push(Entry::Separator);
        entries.push(Entry::Icon(
            1,
            (if self.desk_editing {
                s.desk_done
            } else {
                s.desk_edit
            })
            .into(),
            crate::icons::BRUSH,
        ));
        entries.push(Entry::Icon(2, s.desk_remove.into(), crate::icons::CLOSE));
        let Some(chosen) = self.show_menu(i, at, &entries) else {
            return;
        };
        match chosen {
            1 => self.perform(Action::Desk(Desk::Edit(!self.desk_editing))),
            2 => self.perform(Action::Desk(Desk::Remove(index))),
            n => {
                let Some(w) = self.config.desktop.widgets.get_mut(index) else {
                    return;
                };
                let k = (n % 100) as usize;
                match n / 100 {
                    1 => {
                        if let Some(style) = styles.get(k) {
                            w.style = (*style).to_string();
                        }
                    }
                    2 => {
                        if let Some((part, _)) = parts.get(k) {
                            let on = w.shows(part);
                            w.set_part(part, !on);
                        }
                    }
                    3 => {
                        if let Some(c) = COLORS.get(k) {
                            w.color = (*c).to_string();
                        }
                    }
                    4 => {
                        if let Some(b) = BACKGROUNDS.get(k) {
                            w.background = (*b).to_string();
                        }
                    }
                    5 => {
                        if let Some((deg, _)) = TILTS.get(k) {
                            w.tilt = *deg;
                        }
                    }
                    _ => return,
                }
                self.save_desktop();
                // Lyrics may have just been asked for.
                self.sync_lyrics();
                self.mark_desks_dirty();
            }
        }
    }

    /// A desktop item's menu: Windows' own (Open with, Send to, Copy,
    /// Delete, Properties…), as Explorer shows it.
    fn icon_menu(&mut self, i: usize, id: &str, at: (i32, i32)) {
        let choice = crate::menu::show_shell(
            self.menu_ctx(),
            self.desks[i].hwnd,
            at.0,
            at.1,
            &crate::menu::ShellTarget::Item(id),
            &[],
        );
        if choice == crate::menu::ShellChoice::Rename {
            // The name is changed in the item's Properties window.
            desktop_items::properties(id);
        }
        // A copy, delete or rename shows in the folder within a moment.
        self.request_desk_items();
    }

    /// The desktop's own menu: widgets, icons, the wallpaper and settings
    /// first, then Windows' (New, Paste, Display settings, Personalize…).
    fn desktop_menu(&mut self, i: usize, at: (i32, i32)) {
        let s = strings::text();
        let names = [
            s.w_clock,
            s.w_music,
            word("lyrics"),
            s.w_calendar,
            s.w_notes,
            s.w_system,
            "Claude",
        ];
        let entries = vec![
            Entry::SubIcon(
                word("add_widget").into(),
                crate::icons::APPS,
                names
                    .iter()
                    .zip(WIDGET_GLYPHS)
                    .enumerate()
                    .map(|(n, (name, glyph))| Entry::Icon(600 + n as u32, (*name).into(), glyph))
                    .collect(),
            ),
            Entry::Icon(
                1,
                (if self.desk_editing {
                    s.desk_done
                } else {
                    s.desk_edit
                })
                .into(),
                crate::icons::BRUSH,
            ),
            Entry::Check(5, word("show_icons").into(), self.config.desktop.icons),
            Entry::Separator,
            Entry::Icon(3, word("refresh").into(), crate::icons::CACHED),
            Entry::Icon(4, word("open_desktop_folder").into(), crate::icons::FOLDER),
            Entry::Icon(6, word("wallpapers").into(), crate::icons::WALLPAPER),
            Entry::Icon(8, word("norbanner_settings").into(), crate::icons::SETTINGS),
        ];
        let number = self.desk_number(i);
        let choice = crate::menu::show_shell(
            self.menu_ctx(),
            self.desks[i].hwnd,
            at.0,
            at.1,
            &crate::menu::ShellTarget::Background,
            &entries,
        );
        let crate::menu::ShellChoice::Ours(chosen) = choice else {
            // A new file or a paste shows in the folder within a moment.
            self.request_desk_items();
            return;
        };
        match chosen {
            n if (600..607).contains(&n) => {
                let kind = widgets::KINDS[(n - 600) as usize].to_string();
                self.perform(Action::Desk(Desk::Add(kind, number)));
            }
            1 => self.perform(Action::Desk(Desk::Edit(!self.desk_editing))),
            3 => {
                self.request_desk_items();
                self.wallpaper_changed(true);
            }
            4 => {
                if let Some(folder) = desktop_items::folders().into_iter().next() {
                    open_item(folder.to_string_lossy().to_string());
                }
            }
            5 => {
                let on = !self.config.desktop.icons;
                self.config.desktop.icons = on;
                self.save_config(|c| c.desktop.icons = on);
                self.request_desk_items();
                self.mark_desks_dirty();
            }
            6 => {
                self.perform(Action::ToggleLauncher);
                self.launcher.query = format!("{}wallpaper ", self.config.launcher.action_prefix);
                self.launcher.refresh(&self.state.apps, &self.config);
                self.mark_all_dirty();
            }
            8 => self.perform(Action::OpenSettings),
            _ => {}
        }
    }

    /// After a move or resize: a widget that ended up on another moves to
    /// the nearest free place (or, resized, goes back to its size).
    fn settle_widget(&mut self, i: usize, drag: Drag) {
        let bounds = self.desks[i].bounds();
        let number = self.desk_number(i);
        let others: Vec<Rect> = self
            .config
            .desktop
            .widgets
            .iter()
            .enumerate()
            .filter(|(n, w)| *n != drag.widget && w.screen == number)
            .map(|(_, w)| widgets::rect_of(w, bounds))
            .collect();
        let Some(widget) = self.config.desktop.widgets.get_mut(drag.widget) else {
            return;
        };
        let r = widgets::rect_of(widget, bounds);
        if !widgets::overlaps(r, &others) {
            return;
        }
        match drag.grab {
            Grab::Move => {
                let spot = widgets::free_spot(r, bounds, &others).unwrap_or(drag.start);
                widget.x = spot.x / bounds.w;
                widget.y = spot.y / bounds.h;
            }
            Grab::Resize => {
                widget.width = drag.start.w;
                widget.height = drag.start.h;
            }
        }
        self.desks[i].dirty = true;
    }

    /// A click on a desktop item: a second one soon after opens it.
    fn click_icon(&mut self, id: &str) {
        let now = Instant::now();
        // SAFETY: Reads a system setting.
        let window = std::time::Duration::from_millis(u64::from(unsafe { GetDoubleClickTime() }));
        let double = self
            .desk_click
            .as_ref()
            .is_some_and(|(at, last)| last == id && now.duration_since(*at) <= window);
        if double {
            self.desk_click = None;
            open_item(id.to_string());
        } else {
            self.desk_click = Some((now, id.to_string()));
        }
    }

    /// Drops a dragged item on the cell under the pointer, trading places
    /// with an item already there.
    fn drop_icon(&mut self, i: usize, id: &str, lx: f32, ly: f32) {
        let work = self.desks[i].work_area();
        let cols = (work.w / CELL.0).floor().max(1.0) as u32;
        let rows = (work.h / CELL.1).floor().max(1.0) as u32;
        let col = (((lx - work.x) / CELL.0).floor().max(0.0) as u32).min(cols - 1);
        let row = (((ly - work.y) / CELL.1).floor().max(0.0) as u32).min(rows - 1);
        // Never behind a widget: the nearest cell beside it instead.
        let open: Vec<bool> = self
            .widget_cells(&self.desks[i], work, cols, rows)
            .iter()
            .map(|b| !b)
            .collect();
        let Some((col, row)) = widgets::nearest_free((col, row), rows, &open) else {
            return;
        };
        // Every item keeps the cell it shows in now, so nothing else moves.
        let current: Vec<(String, Rect)> = self.desks[i].icons.clone();
        let cell_of = |r: &Rect| {
            [
                ((r.x - work.x) / CELL.0).round().max(0.0) as u32,
                ((r.y - work.y) / CELL.1).round().max(0.0) as u32,
            ]
        };
        let from = current
            .iter()
            .find(|(other, _)| other == id)
            .map(|(_, r)| cell_of(r));
        for (other, r) in &current {
            let cell = cell_of(r);
            let cell = if other == id {
                [col, row]
            } else if cell == [col, row] {
                from.unwrap_or(cell)
            } else {
                cell
            };
            self.config
                .desktop
                .icon_cells
                .insert(other.to_lowercase(), cell);
        }
        self.save_icon_cells();
        self.mark_desks_dirty();
    }

    pub(super) fn desk_perform(&mut self, action: Desk) {
        match action {
            Desk::Edit(on) => {
                if !self.config.desktop.enabled {
                    return;
                }
                self.finish_note();
                self.desk_editing = on;
                let ids = self.desk_ids();
                for desk in &mut self.desks {
                    desk.set_raised(on, &ids);
                }
                if on {
                    self.close_keyboard_drawers();
                } else {
                    self.save_desktop();
                }
            }
            Desk::Add(kind, screen) => {
                let (min_w, min_h) = widget_min_size(&kind);
                let style = WIDGET_STYLES
                    .iter()
                    .find(|(k, _)| *k == kind)
                    .and_then(|(_, styles)| styles.first())
                    .copied()
                    .unwrap_or_default();
                // New widgets cascade from the middle, so they never stack.
                let n = self
                    .config
                    .desktop
                    .widgets
                    .iter()
                    .filter(|w| w.screen == screen)
                    .count() as f32;
                let offset = (n % 6.0) * 0.03;
                let mut widget = Widget {
                    kind,
                    style: style.to_string(),
                    screen,
                    x: 0.35 + offset,
                    y: 0.25 + offset,
                    width: (min_w * 1.3).round(),
                    height: (min_h * 1.3).round(),
                    ..Widget::default()
                };
                // Never on top of another widget.
                if let Some(i) = (0..self.desks.len()).find(|&i| self.desk_number(i) == screen) {
                    let bounds = self.desks[i].bounds();
                    let others: Vec<Rect> = self
                        .config
                        .desktop
                        .widgets
                        .iter()
                        .filter(|w| w.screen == screen)
                        .map(|w| widgets::rect_of(w, bounds))
                        .collect();
                    if let Some(spot) =
                        widgets::free_spot(widgets::rect_of(&widget, bounds), bounds, &others)
                    {
                        widget.x = spot.x / bounds.w;
                        widget.y = spot.y / bounds.h;
                    }
                }
                self.config.desktop.widgets.push(widget);
                self.save_desktop();
            }
            Desk::Remove(index) => {
                if index < self.config.desktop.widgets.len() {
                    self.config.desktop.widgets.remove(index);
                    self.desk_note = None;
                    self.save_desktop();
                }
            }
            Desk::CycleStyle(index) => {
                if let Some(w) = self.config.desktop.widgets.get_mut(index) {
                    w.style = widgets::next_style(&w.kind, &w.style);
                    self.save_desktop();
                }
            }
            Desk::CycleColor(index) => {
                if let Some(w) = self.config.desktop.widgets.get_mut(index) {
                    w.color = widgets::next_of(&COLORS, &w.color);
                    self.save_desktop();
                }
            }
            Desk::CycleBackground(index) => {
                if let Some(w) = self.config.desktop.widgets.get_mut(index) {
                    w.background = widgets::next_of(&BACKGROUNDS, &w.background);
                    self.save_desktop();
                }
            }
            Desk::WriteNote(index) => {
                if self.desk_note == Some(index) {
                    return;
                }
                self.finish_note();
                let Some(widget) = self.config.desktop.widgets.get(index) else {
                    return;
                };
                let screen = widget.screen;
                let Some(i) = (0..self.desks.len()).find(|&i| self.desk_number(i) == screen) else {
                    return;
                };
                self.desk_note = Some(index);
                let desk = &mut self.desks[i];
                desk.set_activatable(true);
                // SAFETY: Takes the keyboard for our own window.
                unsafe {
                    let _ = SetForegroundWindow(desk.hwnd);
                }
            }
        }
        self.mark_desks_dirty();
    }

    /// Ends writing a note and keeps what was written.
    pub(super) fn finish_note(&mut self) {
        if self.desk_note.take().is_none() {
            return;
        }
        for desk in &mut self.desks {
            desk.set_activatable(false);
        }
        self.save_desktop();
        self.mark_desks_dirty();
    }

    /// A key while a note is being written; `true` if the note took it.
    pub(super) fn note_key(&mut self, vk: u16, ctrl: bool) -> bool {
        let Some(index) = self.desk_note else {
            return false;
        };
        let vk = VIRTUAL_KEY(vk);
        let Some(widget) = self.config.desktop.widgets.get_mut(index) else {
            self.desk_note = None;
            return false;
        };
        match vk {
            VK_ESCAPE => {
                self.finish_note();
                return true;
            }
            VK_BACK => {
                if ctrl {
                    // A whole word, as text boxes do.
                    let trimmed = widget.text.trim_end().len();
                    let cut = widget.text[..trimmed]
                        .rfind(char::is_whitespace)
                        .map_or(0, |at| at + 1);
                    widget.text.truncate(cut);
                } else {
                    widget.text.pop();
                }
            }
            VK_RETURN => widget.text.push('\n'),
            VK_V if ctrl => {
                if let Some(pasted) = super::clipboard_text(self.control) {
                    widget.text.push_str(&pasted.replace("\r\n", "\n"));
                }
            }
            _ => return true,
        }
        self.mark_desks_dirty();
        true
    }

    /// A typed character while a note is being written.
    pub(super) fn note_char(&mut self, c: char) -> bool {
        let Some(index) = self.desk_note else {
            return false;
        };
        if c.is_control() {
            return true;
        }
        if let Some(widget) = self.config.desktop.widgets.get_mut(index)
            && widget.text.chars().count() < 4000
        {
            widget.text.push(c);
        }
        self.mark_desks_dirty();
        true
    }

    /// Writes the widgets to `shell.json`.
    pub(super) fn save_desktop(&mut self) {
        let widgets = self.config.desktop.widgets.clone();
        self.save_config(|c| c.desktop.widgets = widgets);
    }
}

/// Opens a desktop item (or a folder, or a settings page) as Explorer
/// would, off the UI thread: some take a moment to start.
fn open_item(id: String) {
    let _ = thread::Builder::new().name("open".into()).spawn(move || {
        // SAFETY: COM for this worker thread only.
        let _ = unsafe {
            windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
            )
        };
        desktop_items::open(&id);
    });
}
