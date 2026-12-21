//! What is on the desktop. One wallpaper shows at a time: Wallpaper
//! Engine's while it has one, else the animated one (a GIF or a video the
//! shell plays), else the picture set in Windows. Setting one takes the
//! other off, and a notice says what was replaced or why it could not be.

use std::{
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

use norbanner_shell::wallpaper::{self, Media, media};
use windows::Win32::{
    Foundation::HWND,
    System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx},
};

use super::{App, Work, wake};
use crate::{
    live_wallpaper::Live,
    modules::{
        launcher::Status,
        notice::{Kind, Notice},
    },
    strings::word,
};

/// How long the animated wallpaper waits for the picture that replaces it
/// to be read, so nothing else shows in between.
const HANDOVER: Duration = Duration::from_secs(3);

impl App {
    /// Says what happened: in the launcher while it is open, and in a notice
    /// when it is not or there is more to say.
    pub(super) fn tell(&mut self, kind: Kind, title: &str, body: &str) {
        let open = self.screens.iter().any(|s| s.launcher.wanted);
        if open {
            self.launcher.set_status(match kind {
                Kind::Failed => Status::Failed(title.into()),
                Kind::Done | Kind::Info => Status::Done(title.into()),
            });
        } else {
            // What was being done is over: the launcher must not open on it.
            self.launcher.status = None;
        }
        if !open || !body.is_empty() {
            self.state.notice = Some(Notice {
                kind,
                title: title.into(),
                body: body.into(),
                at: Instant::now(),
            });
        }
        self.mark_all_dirty();
    }

    /// Opens the launcher with `command` typed after its prefix.
    pub(super) fn open_launcher_at(&mut self, command: &str) {
        if !self.config.launcher.enabled {
            return;
        }
        if !self.screens.iter().any(|s| s.launcher.wanted)
            && let Some(i) = self.pointer_screen()
        {
            self.open_keyboard_drawer(i, true);
        }
        self.launcher.clear();
        self.launcher.query = format!("{}{command}", self.config.launcher.action_prefix);
        self.refresh_launcher();
    }

    /// The launcher's rows again, and the pictures they need.
    pub(super) fn refresh_launcher(&mut self) {
        self.launcher.refresh(&self.state.apps, &self.config);
        if let Some(gallery) = &mut self.launcher.gallery {
            let target = if !gallery.apply_all && self.screens.len() > 1 {
                self.screens
                    .iter()
                    .find(|s| s.launcher.wanted)
                    .and_then(|s| self.state.monitor_id(s.monitor))
            } else {
                None
            };
            gallery.sync_target(&self.config, target);
        }
        self.request_wall_thumbs();
        self.request_visible_icons();
        self.mark_all_dirty();
    }

    /// Reads the pictures of the wallpapers near the ones shown, on a
    /// worker, a few at a time.
    pub(super) fn request_wall_thumbs(&mut self) {
        let Some(gallery) = &mut self.launcher.gallery else {
            return;
        };
        let wanted = gallery.wanted(&self.launcher.items, self.launcher.first);
        if wanted.is_empty() {
            return;
        }
        let tx = self.work_tx.clone();
        let control = self.control.0 as isize;
        let _ = thread::Builder::new()
            .name("wallpaper-thumbs".into())
            .spawn(move || {
                // SAFETY: COM for this worker thread only.
                let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
                for path in wanted {
                    let image = wallpaper::preview(&path, 320);
                    let _ = tx.send(Work::WallThumb(path, image));
                    wake(control);
                }
            });
    }

    /// Whether the colours and the glass come from a picture of the screen:
    /// a wallpaper program draws what no file has.
    pub(super) fn samples_screen(&self) -> bool {
        self.config.desktop.sample_screen
            && !self.config.desktop.wallpaper
            && self.wall_setting.is_none()
            && !self.config.desktop.has_any_live_wallpaper()
    }

    /// The global animated wallpaper, if one can show: it needs Norbanner's
    /// desktop.
    pub(super) fn live_path(&self) -> &str {
        if self.config.desktop.enabled {
            &self.config.desktop.live_wallpaper
        } else {
            ""
        }
    }

    /// The animated wallpaper configured for `desk_index` (`""` for none).
    pub(super) fn live_path_for_desk(&self, desk_index: usize) -> &str {
        if !self.config.desktop.enabled {
            return "";
        }
        let monitor_id = self
            .desks
            .get(desk_index)
            .and_then(|d| self.state.monitor_id(d.monitor));
        self.config.desktop.live_wallpaper_for(monitor_id)
    }

    /// Normalized player key for `desk_index`, if an animated wallpaper is set.
    pub(super) fn live_key_for_desk(&self, desk_index: usize) -> Option<PathBuf> {
        let path = self.live_path_for_desk(desk_index);
        (!path.is_empty()).then(|| normalize_live_key(path))
    }

    /// Active live player for `desk_index`, if any.
    pub(super) fn live_for_desk(&self, desk_index: usize) -> Option<&Live> {
        let key = self.live_key_for_desk(desk_index)?;
        self.live_players.get(&key)
    }

    /// Puts `path` on `target` (`None` = every monitor): a picture through
    /// Windows, or a GIF/video played by the shell.
    pub(super) fn set_wallpaper_for(&mut self, target: Option<String>, path: PathBuf) {
        let failed = word("wall_failed");
        let Some(kind) = media(&path) else {
            return self.tell(Kind::Failed, failed, word("wall_unsupported_body"));
        };
        if !path.is_file() {
            return self.tell(Kind::Failed, failed, word("wall_missing_body"));
        }
        if wallpaper::engine_showing().is_some() {
            return self.tell(Kind::Failed, word("wall_engine"), word("wall_engine_body"));
        }
        if kind.moves() && self.config.desktop.enabled {
            return self.play_wallpaper_for(target.as_deref(), &path);
        }
        if kind == Media::Video {
            return self.tell(Kind::Failed, failed, word("wall_needs_desktop"));
        }
        self.launcher
            .set_status(Status::Working(word("wall_applying").into()));
        // Windows takes its time: the new picture is already being read for
        // the desktop meanwhile.
        self.wall_setting = Some((target.clone(), path.clone()));
        self.read_wallpaper();
        let tx = self.work_tx.clone();
        let control = self.control.0 as isize;
        let _ = thread::Builder::new()
            .name("set-wallpaper".into())
            .spawn(move || {
                // SAFETY: COM for this worker thread only.
                let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
                let result = wallpaper::set_for(target.as_deref(), &path);
                if let Err(error) = &result {
                    norbanner_shell::log::line(&format!("could not set the wallpaper: {error}"));
                }
                let _ = tx.send(Work::WallpaperSet(target, path, result.is_ok()));
                wake(control);
            });
    }

    /// Windows answered: the picture is set, and an animated wallpaper on
    /// `target` makes way for it.
    pub(super) fn wallpaper_set(&mut self, target: Option<&str>, path: &Path, ok: bool) {
        let matches = self
            .wall_setting
            .as_ref()
            .is_some_and(|(t, p)| t.as_deref() == target && p == path);
        if !matches {
            // Another one was chosen since.
            return;
        }
        self.wall_setting = None;
        if !ok {
            self.read_wallpaper();
            return self.tell(Kind::Failed, word("wall_failed"), "");
        }
        self.wallpaper_stamp = super::wallpaper_stamp();
        if let Some(gallery) = &mut self.launcher.gallery {
            gallery.applied(path);
        }
        let had_live = match target {
            Some(id) => !self.config.desktop.live_wallpaper_for(Some(id)).is_empty(),
            None => self.config.desktop.has_any_live_wallpaper(),
        };
        if had_live {
            self.save_live_for(target, String::new());
            self.sync_live();
        }
        self.tell(
            Kind::Done,
            word("wall_applied"),
            if had_live {
                word("wall_took_live_off")
            } else {
                ""
            },
        );
    }

    /// Plays a GIF or a video as the wallpaper on `target` (`None` = all).
    fn play_wallpaper_for(&mut self, target: Option<&str>, path: &Path) {
        // A picture on its way to Windows loses to what was chosen last.
        self.wall_setting = None;
        let first = !self.config.desktop.has_any_live_wallpaper();
        self.save_live_for(target, path.to_string_lossy().into_owned());
        if let Some(gallery) = &mut self.launcher.gallery {
            gallery.applied(path);
        }
        // Its still shows, and gives the colours, until the first frame.
        self.read_wallpaper();
        self.sync_live();
        if !self.config.desktop.live_wallpaper_for(target).is_empty() {
            self.tell(
                Kind::Done,
                word("wall_live_on"),
                if first { word("wall_live_on_body") } else { "" },
            );
        }
    }

    /// Takes the animated wallpaper off on `target` (`None` = all): Windows'
    /// shows again.
    pub(super) fn stop_live_wallpaper_for(&mut self, target: Option<&str>) {
        let active = match target {
            Some(id) => !self.config.desktop.live_wallpaper_for(Some(id)).is_empty(),
            None => self.config.desktop.has_any_live_wallpaper(),
        };
        if !active {
            return;
        }
        self.save_live_for(target, String::new());
        self.read_wallpaper();
        self.sync_live();
        self.tell(
            Kind::Done,
            word("wall_live_off"),
            word("wall_live_off_body"),
        );
    }

    /// The animated wallpaper on `affected_monitors` cannot go on: clears it
    /// only for those monitors (or globally if global), and notifies the user.
    fn live_failed_for(&mut self, failed_key: &Path, affected: &[Option<String>], why: &str) {
        self.live_players.remove(failed_key);
        if !self.config.desktop.live_wallpaper.is_empty()
            && normalize_live_key(&self.config.desktop.live_wallpaper) == failed_key
        {
            self.save_live_for(None, String::new());
        } else {
            for monitor_id in affected.iter().flatten() {
                self.save_live_for(Some(monitor_id), String::new());
            }
        }
        self.refresh_live_flags();
        self.read_wallpaper();
        self.tell(Kind::Failed, word("wall_live_failed"), word(why));
    }

    fn save_live_for(&mut self, target: Option<&str>, path: String) {
        self.config
            .desktop
            .set_live_wallpaper_for(target, path.clone());
        let owned_target = target.map(str::to_owned);
        self.save_config(move |c| {
            c.desktop
                .set_live_wallpaper_for(owned_target.as_deref(), path)
        });
    }

    /// Asks for a GIF or a video and plays it on `target` (`None` = all).
    pub(super) fn pick_live_wallpaper_for(&mut self, owner: HWND, target: Option<String>) {
        if let Some(path) = crate::picker::animation(owner, word("live_wallpaper")) {
            self.set_wallpaper_for(target, PathBuf::from(path));
        }
    }

    /// Asks for a GIF or a video and plays it on all monitors.
    pub(super) fn pick_live_wallpaper(&mut self, owner: HWND) {
        self.pick_live_wallpaper_for(owner, None);
    }

    /// Takes the animated wallpaper off on all monitors.
    pub(super) fn stop_live_wallpaper(&mut self) {
        self.stop_live_wallpaper_for(None);
    }

    /// Asks for the folder the gallery lists, and shows what is in it.
    pub(super) fn choose_wallpaper_folder(&mut self, owner: HWND) {
        let Some(path) = crate::picker::folder(owner, word("wall_choose_folder")) else {
            return;
        };
        self.config.paths.wallpaper_dir.clone_from(&path);
        self.save_config(|c| c.paths.wallpaper_dir.clone_from(&path));
        self.open_launcher_at("wallpaper ");
        self.launcher
            .set_status(Status::Done(word("wall_folder_set").into()));
    }

    /// The next wallpaper of the folder, after the last one round again.
    pub(super) fn next_wallpaper(&mut self) {
        let target = if self.screens.len() > 1 {
            self.pointer_screen()
                .and_then(|i| self.screens.get(i))
                .and_then(|s| self.state.monitor_id(s.monitor))
                .map(str::to_owned)
        } else {
            None
        };
        let files = wallpaper::folder(&self.config.paths.wallpaper_dir)
            .path()
            .map(wallpaper::list)
            .unwrap_or_default();
        let now = self
            .wall_setting
            .as_ref()
            .filter(|(t, _)| t.as_deref() == target.as_deref())
            .map(|(_, p)| p.clone())
            .or_else(|| {
                let live = self.config.desktop.live_wallpaper_for(target.as_deref());
                if live.is_empty() {
                    target
                        .as_deref()
                        .and_then(wallpaper::current_for)
                        .or_else(wallpaper::current)
                } else {
                    Some(PathBuf::from(live))
                }
            });
        match next_after(&files, now.as_deref()) {
            Some(path) => self.set_wallpaper_for(target, path.to_path_buf()),
            // Nothing to go to: the gallery says what is missing.
            None => self.open_launcher_at("wallpaper "),
        }
    }

    fn refresh_live_flags(&mut self) {
        self.state.monitor_live.clear();
        for (i, desk) in self.desks.iter().enumerate() {
            if self.live_for_desk(i).is_some_and(Live::shown) {
                self.state.monitor_live.insert(desk.monitor);
            }
        }
        self.state.live = !self.state.monitor_live.is_empty();
    }

    /// Starts, changes or stops animated wallpaper players per monitor:
    /// deduplicated by normalized file path, never while Wallpaper Engine
    /// shows one, and paused/slept independently per player when every monitor
    /// showing that player is covered.
    pub(super) fn sync_live(&mut self) {
        let want_any = !self.state.engine && !self.desks.is_empty() && self.config.desktop.enabled;
        if !want_any {
            if !self.live_players.is_empty() {
                self.live_players.clear();
                self.state.monitor_live.clear();
                self.state.live = false;
                self.rest_soon();
                self.mark_desks_dirty();
            }
            return;
        }

        // Collect unique wanted live paths across all desks.
        let mut wanted: std::collections::HashMap<PathBuf, (String, u32, Vec<usize>)> =
            std::collections::HashMap::new();
        for (i, desk) in self.desks.iter().enumerate() {
            let path = self.live_path_for_desk(i);
            if path.is_empty() {
                continue;
            }
            let key = normalize_live_key(path);
            let side = (desk.rect.right - desk.rect.left)
                .max(desk.rect.bottom - desk.rect.top)
                .max(0) as u32;
            let entry = wanted
                .entry(key)
                .or_insert_with(|| (path.to_owned(), side, Vec::new()));
            if side > entry.1 {
                entry.1 = side;
            }
            entry.2.push(i);
        }

        // Until a replacement static picture finishes reading, keep outgoing players.
        let waits = self
            .wall_reading
            .is_some_and(|since| since.elapsed() < HANDOVER)
            && self.config.desktop.wallpaper;
        if !waits {
            let before = self.live_players.len();
            self.live_players.retain(|key, _| wanted.contains_key(key));
            if self.live_players.len() != before {
                self.refresh_live_flags();
                self.rest_soon();
                self.mark_desks_dirty();
            }
        }

        let now = Instant::now();
        let mut failed: Option<(PathBuf, Vec<Option<String>>, &'static str)> = None;
        for (key, (raw_path, side, desk_indices)) in &wanted {
            if !self.live_players.contains_key(key) {
                match Live::open(raw_path, *side, &self.gpu) {
                    Some(player) => {
                        self.live_players.insert(key.clone(), player);
                    }
                    None => {
                        let affected: Vec<Option<String>> = desk_indices
                            .iter()
                            .map(|&idx| {
                                self.desks
                                    .get(idx)
                                    .and_then(|d| self.state.monitor_id(d.monitor))
                                    .map(str::to_owned)
                            })
                            .collect();
                        let why = if !Path::new(raw_path).is_file() {
                            "wall_live_gone_body"
                        } else {
                            "wall_live_failed_body"
                        };
                        failed = Some((key.clone(), affected, why));
                        break;
                    }
                }
            }
            if let Some(player) = self.live_players.get_mut(key) {
                if player.failed() {
                    let affected: Vec<Option<String>> = desk_indices
                        .iter()
                        .map(|&idx| {
                            self.desks
                                .get(idx)
                                .and_then(|d| self.state.monitor_id(d.monitor))
                                .map(str::to_owned)
                        })
                        .collect();
                    failed = Some((key.clone(), affected, "wall_live_failed_body"));
                    break;
                }
                let covered = should_pause_player(
                    desk_indices
                        .iter()
                        .filter_map(|&idx| self.desks.get(idx))
                        .map(|d| d.covered && !d.raised()),
                );
                player.set_paused(covered);
                if player.sleep(now) {
                    self.rest_soon();
                }
            }
        }
        if let Some((key, affected, why)) = failed {
            self.live_failed_for(&key, &affected, why);
            return;
        }
        self.refresh_live_flags();
    }

    /// Advances every active live player and returns the desk indices whose
    /// frame changed.
    pub(super) fn advance_live(&mut self, now: Instant) -> Vec<usize> {
        if self.live_players.is_empty() {
            return Vec::new();
        }
        let mut changed_keys = std::collections::HashSet::new();
        for (key, live) in &mut self.live_players {
            if live.advance(&self.gpu, now) {
                changed_keys.insert(key.clone());
            }
        }
        self.refresh_live_flags();
        if changed_keys.is_empty() {
            return Vec::new();
        }
        (0..self.desks.len())
            .filter(|&i| {
                self.live_key_for_desk(i)
                    .is_some_and(|key| changed_keys.contains(&key))
            })
            .collect()
    }
}

/// Lowercase-normalized key so identical paths with different casing share one
/// `Live` decoder and GPU texture.
fn normalize_live_key(path: &str) -> PathBuf {
    PathBuf::from(path.to_ascii_lowercase())
}

/// A live player pauses only when every monitor displaying it is covered.
fn should_pause_player(desks_covered: impl IntoIterator<Item = bool>) -> bool {
    let mut any = false;
    for covered in desks_covered {
        any = true;
        if !covered {
            return false;
        }
    }
    any
}

/// The file after `now` in `files`, round again after the last; the first
/// when `now` is not among them. `None` when there is no other.
fn next_after<'a>(files: &'a [PathBuf], now: Option<&Path>) -> Option<&'a Path> {
    let at = now.and_then(|now| {
        files
            .iter()
            .position(|f| f.as_os_str().eq_ignore_ascii_case(now.as_os_str()))
    });
    match at {
        Some(_) if files.len() < 2 => None,
        Some(at) => files.get((at + 1) % files.len()),
        None => files.first(),
    }
    .map(PathBuf::as_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_next_wallpaper_goes_round() {
        let files = ["C:/w/a.png", "C:/w/b.mp4", "C:/w/c.gif"].map(PathBuf::from);
        let next = |now: &str| next_after(&files, Some(Path::new(now)));
        assert_eq!(next("c:/W/A.png"), Some(files[1].as_path()));
        assert_eq!(next("C:/w/c.gif"), Some(files[0].as_path()));
        assert_eq!(next("C:/elsewhere.png"), Some(files[0].as_path()));
        assert_eq!(next_after(&files, None), Some(files[0].as_path()));
        assert_eq!(next_after(&files[..1], Some(&files[0])), None);
        assert_eq!(next_after(&[], None), None);
    }

    #[test]
    fn normalize_live_key_treats_case_insensitively() {
        assert_eq!(
            normalize_live_key(r"C:\Wallpapers\Ocean.MP4"),
            normalize_live_key(r"c:\wallpapers\ocean.mp4")
        );
    }

    #[test]
    fn player_is_paused_only_when_all_assigned_monitors_are_covered() {
        assert!(!should_pause_player([]));
        assert!(should_pause_player([true]));
        assert!(!should_pause_player([false]));
        assert!(!should_pause_player([true, false]));
        assert!(should_pause_player([true, true]));
    }
}
