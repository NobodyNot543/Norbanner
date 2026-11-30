//! The app's side of the desktop: one layer per screen, drawn only when
//! something on it changed and windows do not cover it; editing (drag,
//! resize, restyle, add, remove) and writing notes.

use std::time::Instant;

use norbanner_config::{WIDGET_STYLES, Widget, widget_min_size};
use windows::Win32::{
    Foundation::POINT,
    UI::{
        Input::KeyboardAndMouse::{VIRTUAL_KEY, VK_BACK, VK_ESCAPE, VK_RETURN, VK_V},
        WindowsAndMessaging::{GetCursorPos, SetForegroundWindow},
    },
};

use super::App;
use crate::{
    actions::{Action, Desk},
    desktop::{DesktopLayer, Drag, Grab},
    modules::widgets::{self, DeskView, GRID},
    strings,
    tokens::Tokens,
    ui::{HitKind, Ui},
};

const COLORS: [&str; 3] = ["primary", "secondary", "tertiary"];
const BACKGROUNDS: [&str; 3] = ["glass", "solid", "none"];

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
                    "clock" => widget.style == "analog" || clock_minute_changed,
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
        for (i, desk) in self.desks.iter_mut().enumerate() {
            if !desk.dirty || (desk.covered && !desk.raised()) {
                continue;
            }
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
                placed = widgets::draw(&mut ui, bounds, &config.desktop.widgets, view);
            });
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
        let Some(drag) = self.desks[i].drag else {
            return;
        };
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
            });
        }
    }

    pub(super) fn desk_mouse_up(&mut self, i: usize, x: i32, y: i32, right: bool) {
        let (lx, ly) = self.desks[i].to_logical(x, y);
        let pressed = self.desks[i].pressed.take();
        self.desks[i].dirty = true;
        if self.desks[i].drag.take().is_some() {
            self.save_desktop();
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

    /// Right-click on a widget: edit the desktop, or remove it.
    fn desk_menu(&mut self, i: usize, lx: f32, ly: f32, x: i32, y: i32) {
        let Some((widget, _)) = self.desks[i]
            .placed
            .iter()
            .rev()
            .find(|(_, r)| r.contains(lx, ly))
            .copied()
        else {
            return;
        };
        let s = strings::text();
        const EDIT: u32 = 1;
        const REMOVE: u32 = 2;
        let items: Vec<crate::menu::Item> = vec![
            Some((
                EDIT,
                if self.desk_editing {
                    s.desk_done
                } else {
                    s.desk_edit
                },
            )),
            None,
            Some((REMOVE, s.desk_remove)),
        ];
        let desk = &self.desks[i];
        let chosen = crate::menu::show(
            desk.hwnd,
            desk.rect.left + x,
            desk.rect.top + y,
            &items,
            self.is_dark(),
        );
        match chosen {
            Some(EDIT) => self.perform(Action::Desk(Desk::Edit(!self.desk_editing))),
            Some(REMOVE) => self.perform(Action::Desk(Desk::Remove(widget))),
            _ => {}
        }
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
                self.config.desktop.widgets.push(Widget {
                    kind,
                    style: style.to_string(),
                    screen,
                    x: 0.35 + offset,
                    y: 0.25 + offset,
                    width: (min_w * 1.3).round(),
                    height: (min_h * 1.3).round(),
                    ..Widget::default()
                });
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
