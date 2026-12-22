//! The Notification Center: Windows' own notifications, newest first.

use std::time::{SystemTime, UNIX_EPOCH};

use norbanner_core::geom::Rect;

use super::{
    control::age,
    style::{BUTTON, GAP, INSET, Look, PAD, RADIUS},
};
use crate::{
    actions::Action,
    icons,
    notifications::{NotificationAccess, NotificationItem, NotificationState},
    render::paint::TextStyle,
    ui::Ui,
};

const HEADER: f32 = 36.0;
const ROW: f32 = 80.0;
/// Everything around the list.
const CHROME: f32 = 2.0 * (INSET + PAD) + HEADER;

/// How many whole rows a panel `height` high shows.
#[must_use]
pub fn visible_rows(height: f32) -> usize {
    (((height - CHROME + GAP) / (ROW + GAP)).floor() as usize).max(1)
}

/// Rows the panel keeps even with little to show: room for a message.
const LEAST: usize = 3;

/// The panel's height for `count` notifications: whole rows, no more than
/// there are (but a few), never above `room`.
#[must_use]
pub fn height_for(room: f32, count: usize) -> f32 {
    let rows = visible_rows(room).min(count.max(LEAST));
    (CHROME + rows as f32 * (ROW + GAP) - GAP).min(room)
}

pub fn draw(ui: &mut Ui<'_, '_>, look: &Look, drawer: Rect, state: &NotificationState) {
    let area = look.sheet(ui, drawer);
    let font = ui.t.font.small;
    header(ui, look, area, state);
    let list = Rect::new(area.x, area.y + HEADER, area.w, (area.h - HEADER).max(1.0));

    match state.access {
        NotificationAccess::Unspecified => prompt(
            ui,
            look,
            list,
            "Allow Norbanner to read Windows notifications to see them here.",
            &[("Allow access", Action::RequestNotificationAccess)],
        ),
        NotificationAccess::Requesting => {
            prompt(ui, look, list, "Waiting for your answer in Windows…", &[]);
        }
        NotificationAccess::Denied => prompt(
            ui,
            look,
            list,
            "Notification access is turned off in Windows privacy settings.",
            &[
                ("Open Windows settings", Action::OpenNotificationSettings),
                ("Check again", Action::RefreshNotifications),
            ],
        ),
        NotificationAccess::Unavailable => prompt(
            ui,
            look,
            list,
            state
                .error
                .as_deref()
                .unwrap_or("Windows notification access is unavailable."),
            &[("Try again", Action::RefreshNotifications)],
        ),
        NotificationAccess::Allowed => {
            let error = state.action_error.as_deref().or(state.error.as_deref());
            let mut list = list;
            if let Some(error) = error {
                list.h -= 20.0;
                ui.p.text(
                    error,
                    Rect::new(list.x, list.bottom() + 2.0, list.w, 18.0),
                    TextStyle::new(font * 0.78),
                    look.error,
                );
            }
            if state.items.is_empty() {
                let words = if state.refreshing {
                    "Loading notifications…"
                } else if state.error.is_some() {
                    "Notifications could not be read."
                } else {
                    "You're all caught up."
                };
                prompt(ui, look, list, words, &[]);
                return;
            }
            let rows = visible_rows(drawer.h);
            let start = state.scroll.min(state.items.len().saturating_sub(rows));
            let scrolls = state.items.len() > rows;
            let width = list.w - if scrolls { 8.0 } else { 0.0 };
            ui.p.clip(list);
            for (i, item) in state.items.iter().skip(start).take(rows).enumerate() {
                let rect = Rect::new(list.x, list.y + i as f32 * (ROW + GAP), width, ROW);
                row(ui, look, rect, item);
            }
            ui.p.unclip();
            if scrolls {
                let track = Rect::new(list.right() - 3.0, list.y, 3.0, list.h);
                let thumb = (track.h * rows as f32 / state.items.len() as f32).max(24.0);
                let at = start as f32 / (state.items.len() - rows) as f32;
                ui.p.rect(track, 1.5, look.tile);
                ui.p.rect(
                    Rect::new(track.x, track.y + (track.h - thumb) * at, track.w, thumb),
                    1.5,
                    look.dim.fade(0.6),
                );
            }
            ui.scroll(list, Action::NotificationScroll(1));
        }
    }
}

fn header(ui: &mut Ui<'_, '_>, look: &Look, area: Rect, state: &NotificationState) {
    let style = TextStyle::new(ui.t.font.normal * 1.05).weight(700.0);
    let title = "Notifications";
    let (title_w, _) = ui.p.measure(title, style);
    ui.p.text(
        title,
        Rect::new(area.x + 2.0, area.y - 2.0, title_w + 2.0, BUTTON - 4.0),
        style,
        look.text,
    );
    if state.access != NotificationAccess::Allowed {
        return;
    }
    if !state.items.is_empty() {
        let count = state.items.len().to_string();
        let small = TextStyle::new(ui.t.font.small * 0.8).weight(700.0);
        let (width, _) = ui.p.measure(&count, small);
        let pill = Rect::new(
            area.x + title_w + 10.0,
            area.y + 4.0,
            (width + 12.0).max(20.0),
            20.0,
        );
        ui.p.rect(pill, 10.0, look.accent.with_alpha(0.18));
        ui.p.text(&count, pill, small.center(), look.accent);
    }
    let side = BUTTON - 6.0;
    let mut x = area.right() - side;
    if !state.items.is_empty() {
        look.icon_button(
            ui,
            Rect::new(x, area.y - 1.0, side, side),
            icons::DELETE,
            look.error,
            Action::ClearNotifications,
        );
        x -= side + GAP;
    }
    look.icon_button(
        ui,
        Rect::new(x, area.y - 1.0, side, side),
        icons::CACHED,
        look.dim,
        Action::RefreshNotifications,
    );
}

/// A message in the middle of the list, its buttons under it.
fn prompt(ui: &mut Ui<'_, '_>, look: &Look, list: Rect, words: &str, buttons: &[(&str, Action)]) {
    let height = 56.0 + buttons.len() as f32 * (BUTTON + GAP);
    let top = list.y + ((list.h - height) / 2.0).max(0.0);
    ui.p.text(
        words,
        Rect::new(list.x + 16.0, top, list.w - 32.0, 52.0),
        TextStyle::new(ui.t.font.small * 0.95).center().wrap(),
        look.dim,
    );
    for (i, (label, action)) in buttons.iter().enumerate() {
        let rect = Rect::new(
            list.x + 24.0,
            top + 60.0 + i as f32 * (BUTTON + GAP),
            list.w - 48.0,
            BUTTON,
        );
        look.button(ui, rect, None, label, look.text, action.clone());
    }
}

fn row(ui: &mut Ui<'_, '_>, look: &Look, rect: Rect, item: &NotificationItem) {
    let font = ui.t.font.small;
    ui.p.rect(rect, RADIUS, look.tile);
    ui.p.outline(rect.inset(0.5), RADIUS, 1.0, look.tile_line);
    let (x, inner) = (rect.x + 12.0, rect.w - 24.0);

    let close = Rect::new(rect.right() - 30.0, rect.y + 6.0, 24.0, 24.0);
    ui.icon_button(
        close,
        icons::CLOSE,
        14.0,
        0.0,
        None,
        look.dim,
        Action::DismissNotification(item.id),
    );

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let when = age(item.created_unix_seconds, now);
    let small = TextStyle::new(font * 0.76);
    let (when_w, _) = ui.p.measure(&when, small);
    let when_x = close.x - 6.0 - when_w;
    ui.p.text(
        &when,
        Rect::new(when_x, rect.y + 9.0, when_w + 1.0, 17.0),
        small,
        look.dim,
    );
    ui.p.text(
        &item.application,
        Rect::new(x, rect.y + 9.0, (when_x - x - 8.0).max(1.0), 17.0),
        TextStyle::new(font * 0.78).weight(600.0),
        look.accent,
    );
    ui.p.text(
        &item.title,
        Rect::new(x, rect.y + 29.0, inner, 19.0),
        TextStyle::new(font * 0.92).weight(700.0),
        look.text,
    );
    if !item.body.is_empty() {
        // Two lines of it at most.
        let body = item.body.replace('\n', " · ");
        let lines = Rect::new(x, rect.y + 47.0, inner, 31.0);
        ui.p.clip(lines);
        ui.p.text(&body, lines, TextStyle::new(font * 0.8).wrap(), look.dim);
        ui.p.unclip();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_fit_the_panel_and_there_is_always_one() {
        assert_eq!(visible_rows(0.0), 1);
        assert_eq!(visible_rows(520.0), 5);
        assert_eq!(visible_rows(320.0), 2);
        for room in [100.0, 320.0, 520.0] {
            let height = height_for(room, 50);
            assert!(height <= room);
            assert_eq!(visible_rows(height), visible_rows(room));
            assert!(height_for(room, 0) <= height);
        }
        assert_eq!(visible_rows(height_for(520.0, 4)), 4);
    }
}
