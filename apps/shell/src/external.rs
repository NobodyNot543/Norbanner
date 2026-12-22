//! External widgets: programs of the user's that say what a widget shows.
//! Each is a folder of `widgets`, beside `shell.json`, with a `widget.json`
//! and its program. The program prints cards, one line of JSON each, and the
//! shell draws them (see `docs/WIDGETS.es.md`).
//!
//! A program runs in its own process, only while the desktop is in sight, and
//! ends with the shell. Between runs an external widget costs nothing: there
//! is no thread, no timer and no frame.

use std::{
    collections::HashMap,
    fs,
    io::{self, BufRead, BufReader, Read},
    os::windows::{
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use norbanner_config::Widget;
use serde::Deserialize;
use windows::{
    Win32::{
        Foundation::HANDLE,
        System::{
            JobObjects::{
                AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
                JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
                SetInformationJobObject, TerminateJobObject,
            },
            Threading::{BELOW_NORMAL_PRIORITY_CLASS, CREATE_NO_WINDOW},
        },
    },
    core::PCWSTR,
};

/// The kind of these widgets in `shell.json`.
pub const KIND: &str = "external";

/// The longest card, in bytes, and the most rows of it.
const LONGEST: usize = 64 * 1024;
const MOST_ROWS: usize = 32;
/// Cards are read no faster than this: a program that prints without pause
/// must not make the desktop draw without pause.
const PAUSE: Duration = Duration::from_millis(200);
/// A program that does not stay open has this long to answer.
const PATIENCE: Duration = Duration::from_mins(1);
/// How long the desktop is out of sight before those that stay open are
/// closed: opening them costs more than leaving them for a moment.
const LINGER: Duration = Duration::from_secs(30);
/// When to try again one that failed.
const RETRY: Duration = Duration::from_mins(10);

/// `widget.json`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Manifest {
    pub name: String,
    /// A program of the widget's folder, or one Windows finds by its name.
    pub program: String,
    pub args: Vec<String>,
    /// It stays open and prints a card each time something changes.
    pub stay: bool,
    /// Its size when added, in logical pixels.
    pub size: Option<(f32, f32)>,
    /// Ways it can look, the first being its default.
    pub styles: Vec<Choice>,
    /// What the user can turn on and off.
    pub options: Vec<Choice>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Choice {
    pub id: String,
    pub name: String,
    /// An option that is on when the widget is added.
    pub on: bool,
    /// A style's own size.
    pub size: Option<(f32, f32)>,
}

impl Manifest {
    /// The size `style` is designed at.
    pub fn size(&self, style: &str) -> (f32, f32) {
        let own = self.styles.iter().find(|s| s.id == style);
        own.and_then(|s| s.size)
            .or(self.size)
            .unwrap_or_else(|| norbanner_config::widget_size(KIND, style))
    }

    /// A new widget of this program, with its defaults.
    pub fn widget(&self, program: &str) -> Widget {
        let style = self.styles.first().map_or("", |s| s.id.as_str());
        let (width, height) = self.size(style);
        let mut parts: Vec<String> = self
            .options
            .iter()
            .filter(|o| o.on)
            .map(|o| o.id.clone())
            .collect();
        // As `Widget::set_part` leaves it: "all off", not "the defaults".
        if parts.is_empty() {
            parts.push("none".into());
        }
        Widget {
            kind: KIND.into(),
            program: program.into(),
            style: style.into(),
            parts,
            width,
            height,
            ..Widget::default()
        }
    }
}

/// What a widget shows: rows from top to bottom.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Card {
    pub rows: Vec<Row>,
    /// Minutes until the program should run again; none, only when the user
    /// presses something or the shell starts.
    pub again: Option<u32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Size {
    /// One line of small letters.
    Small,
    /// A paragraph; these three share the room the rest leaves.
    #[default]
    Normal,
    /// A paragraph of large letters.
    Big,
    /// One line, as large as it fits.
    Huge,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Ink {
    #[default]
    Normal,
    Soft,
    /// The widget's colour, as the user chose it.
    Accent,
    Error,
}

/// A row: text, an item of a list (with `detail`, `on` or `action`) or
/// buttons.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Row {
    pub text: String,
    pub size: Size,
    pub color: Ink,
    pub center: bool,
    pub bold: bool,
    /// The language of `text` (`ja`, `ko`, `zh`, `zh-Hans`), for its shapes.
    pub lang: String,
    /// An item's text on the right.
    pub detail: String,
    /// An item's dot: lit or not.
    pub on: Option<bool>,
    /// What the program is told when the row is pressed.
    pub action: String,
    pub buttons: Vec<Button>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Button {
    pub text: String,
    pub action: String,
    /// Filled with the widget's colour.
    pub main: bool,
}

impl Row {
    pub fn is_item(&self) -> bool {
        self.on.is_some() || !self.detail.is_empty() || !self.action.is_empty()
    }
}

impl Card {
    fn parse(line: &[u8]) -> Result<Self, String> {
        let mut card: Self = serde_json::from_slice(line).map_err(|e| e.to_string())?;
        card.rows.truncate(MOST_ROWS);
        Ok(card)
    }
}

/// The folder the widgets' folders are in.
pub fn folder() -> PathBuf {
    let mut folder = norbanner_config::default_path();
    folder.pop();
    folder.join("widgets")
}

/// A widget's folder; none when `program` is not a plain name, which would
/// lead out of [`folder`].
pub fn home(folder: &Path, program: &str) -> Option<PathBuf> {
    let plain =
        !program.is_empty() && !program.starts_with('.') && !program.contains(['/', '\\', ':']);
    plain.then(|| folder.join(program))
}

/// Reads a widget's `widget.json`.
pub fn manifest(folder: &Path, program: &str) -> Result<Manifest, String> {
    let wrong = |why: &dyn std::fmt::Display| format!("{program}\\widget.json: {why}");
    let home = home(folder, program).ok_or_else(|| wrong(&"?"))?;
    let text = fs::read_to_string(home.join("widget.json")).map_err(|e| wrong(&e))?;
    let mut manifest: Manifest =
        serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| wrong(&e))?;
    if manifest.program.is_empty() {
        return Err(wrong(&"program?"));
    }
    if manifest.name.is_empty() {
        manifest.name = program.into();
    }
    Ok(manifest)
}

/// The widgets there are to add: each folder's name and its `widget.json`.
pub fn installed(folder: &Path) -> Vec<(String, Manifest)> {
    let mut found: Vec<_> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter_map(|name| {
            let manifest = manifest(folder, &name).ok()?;
            Some((name, manifest))
        })
        .collect();
    found.sort_by_key(|(_, manifest)| manifest.name.to_lowercase());
    found
}

/// What tells apart what programs were asked: two widgets alike share one.
pub fn key(widget: &Widget) -> String {
    let parts = widget.parts.join(",");
    format!("{}|{}|{parts}", widget.program, widget.style)
}

/// A program and all it starts: they end together, and with the shell.
struct Job {
    handle: OwnedHandle,
    stopped: AtomicBool,
}

impl Job {
    fn new() -> io::Result<Self> {
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // SAFETY: A new job, owned from here on; `limits` is what this class
        // of information takes.
        unsafe {
            let handle = OwnedHandle::from_raw_handle(CreateJobObjectW(None, PCWSTR::null())?.0);
            SetInformationJobObject(
                HANDLE(handle.as_raw_handle()),
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                size_of_val(&limits) as u32,
            )?;
            Ok(Self {
                handle,
                stopped: AtomicBool::new(false),
            })
        }
    }

    fn take(&self, process: &impl AsRawHandle) -> io::Result<()> {
        // SAFETY: Both handles are open.
        unsafe {
            AssignProcessToJobObject(
                HANDLE(self.handle.as_raw_handle()),
                HANDLE(process.as_raw_handle()),
            )?;
        }
        // Stopped while the program was starting.
        if self.stopped.load(Ordering::Acquire) {
            self.stop();
        }
        Ok(())
    }

    fn stop(&self) {
        self.stopped.store(true, Ordering::Release);
        // SAFETY: The handle is open.
        let _ = unsafe { TerminateJobObject(HANDLE(self.handle.as_raw_handle()), 1) };
    }
}

/// What a program did.
#[derive(Debug, PartialEq)]
pub enum News {
    Card(Card),
    /// Why it could not be started or understood.
    Problem(String),
    Ended,
}

/// Tells the shell what happened in a run, from the run's thread.
pub type Tell = Box<dyn Fn(u64, News) + Send>;

/// A program that is open.
struct Run {
    id: u64,
    job: Arc<Job>,
    since: Instant,
    stay: bool,
    answered: bool,
}

impl Drop for Run {
    fn drop(&mut self) {
        self.job.stop();
    }
}

impl Run {
    fn start(
        folder: &Path,
        widget: &Widget,
        action: Option<&str>,
        tell: Tell,
    ) -> Result<Self, String> {
        static RUNS: AtomicU64 = AtomicU64::new(1);
        let manifest = manifest(folder, &widget.program)?;
        let home = home(folder, &widget.program).unwrap_or_default();
        let own = home.join(&manifest.program);
        let mut command = if own.is_file() {
            Command::new(own)
        } else {
            Command::new(&manifest.program)
        };
        command
            .args(&manifest.args)
            .current_dir(home)
            .env("NORBANNER_STYLE", &widget.style)
            .env("NORBANNER_OPTIONS", widget.parts.join(","))
            .env("NORBANNER_ACTION", action.unwrap_or_default())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW.0 | BELOW_NORMAL_PRIORITY_CLASS.0);
        let id = RUNS.fetch_add(1, Ordering::Relaxed);
        let job = Arc::new(Job::new().map_err(|e| e.to_string())?);
        let run = Self {
            id,
            job: job.clone(),
            since: Instant::now(),
            // One that answers a press ends, whatever the widget's does.
            stay: manifest.stay && action.is_none(),
            answered: false,
        };
        // Opening a program can take a while (the antivirus looks at it):
        // never on the thread that draws.
        std::thread::Builder::new()
            .name("widget".into())
            .spawn(move || {
                crate::pace::in_background();
                if let Err(problem) = listen(command, &job, |card| tell(id, News::Card(card))) {
                    tell(id, News::Problem(problem));
                }
                tell(id, News::Ended);
            })
            .map_err(|e| e.to_string())?;
        Ok(run)
    }
}

/// Opens a program and tells each different card it prints, until it ends.
fn listen(mut command: Command, job: &Job, tell: impl Fn(Card)) -> Result<(), String> {
    let mut child = command
        .spawn()
        .map_err(|e| format!("{}: {e}", command.get_program().display()))?;
    if let Err(error) = job.take(&child) {
        let _ = child.kill();
        return Err(error.to_string());
    }
    let mut lines = BufReader::new(child.stdout.take().ok_or("stdout?")?);
    let mut last = Vec::new();
    loop {
        let mut line = Vec::new();
        let read = (&mut lines)
            .take(LONGEST as u64 + 1)
            .read_until(b'\n', &mut line)
            .map_err(|e| e.to_string())?;
        if read == 0 {
            return Ok(());
        }
        if read > LONGEST {
            job.stop();
            return Err(format!("> {LONGEST} bytes"));
        }
        // PowerShell starts what it prints with a byte-order mark.
        let text = line
            .strip_prefix(b"\xef\xbb\xbf")
            .unwrap_or(&line)
            .trim_ascii();
        if text.is_empty() || text == last {
            continue;
        }
        tell(Card::parse(text)?);
        last = text.to_vec();
        std::thread::sleep(PAUSE);
    }
}

/// What one widget (or several alike) shows, and its program.
#[derive(Default)]
pub struct Slot {
    pub card: Card,
    pub problem: Option<String>,
    run: Option<Run>,
    /// The answer to a press, on its way beside `run`.
    acting: Option<Run>,
    /// When to run it next; `None` when nothing is due.
    next: Option<Instant>,
}

#[derive(Default)]
pub struct External {
    slots: HashMap<String, Slot>,
    /// Since when the desktop is out of sight.
    hidden: Option<Instant>,
}

impl External {
    pub fn slot(&self, widget: &Widget) -> Option<&Slot> {
        self.slots.get(&key(widget))
    }

    /// Opens the programs that are due and ends those not needed: called once
    /// a second. Whether something shows differently now.
    pub fn keep(
        &mut self,
        folder: &Path,
        widgets: &[Widget],
        in_sight: bool,
        tell: impl Fn() -> Tell,
    ) -> bool {
        let shown: Vec<(String, &Widget)> = widgets
            .iter()
            .filter(|w| w.kind == KIND)
            .map(|w| (key(w), w))
            .collect();
        self.slots
            .retain(|k, _| shown.iter().any(|(key, _)| key == k));
        let now = Instant::now();
        self.hidden = if in_sight {
            None
        } else {
            self.hidden.or(Some(now))
        };
        let gone = self
            .hidden
            .is_some_and(|since| now.duration_since(since) >= LINGER);
        let mut changed = false;
        for (key, widget) in shown {
            let slot = self.slots.entry(key).or_insert_with(|| Slot {
                next: Some(now),
                ..Slot::default()
            });
            for run in [&mut slot.run, &mut slot.acting] {
                if run
                    .as_ref()
                    .is_some_and(|r| !r.stay && now.duration_since(r.since) > PATIENCE)
                {
                    // Its thread tells the rest.
                    if let Some(run) = run {
                        run.job.stop();
                    }
                }
            }
            if !in_sight {
                // Nobody sees it: it starts again with the desktop.
                if gone && slot.run.as_ref().is_some_and(|r| r.stay) {
                    slot.run = None;
                    slot.next = Some(now);
                }
                continue;
            }
            if slot.run.is_none() && slot.next.is_some_and(|next| next <= now) {
                slot.next = None;
                match Run::start(folder, widget, None, tell()) {
                    Ok(run) => slot.run = Some(run),
                    Err(problem) => {
                        slot.problem = Some(problem);
                        slot.next = Some(now + RETRY);
                        changed = true;
                    }
                }
            }
        }
        changed
    }

    /// Shows `card` in `widget`, as if its program had printed it.
    #[cfg(test)]
    pub fn show(&mut self, widget: &Widget, card: &str) -> Result<(), String> {
        let card = Card::parse(card.as_bytes())?;
        let slot = Slot {
            card,
            ..Slot::default()
        };
        self.slots.insert(key(widget), slot);
        Ok(())
    }

    /// Runs the widget's program again as soon as it can.
    pub fn refresh(&mut self, widget: &Widget) {
        self.slots.remove(&key(widget));
    }

    /// Tells the widget's program that something of its card was pressed.
    /// One press at a time: those before it is answered are left out.
    pub fn act(&mut self, folder: &Path, widget: &Widget, action: &str, tell: Tell) {
        let Some(slot) = self.slots.get_mut(&key(widget)) else {
            return;
        };
        if slot.acting.is_none() {
            match Run::start(folder, widget, Some(action), tell) {
                Ok(run) => slot.acting = Some(run),
                Err(problem) => slot.problem = Some(problem),
            }
        }
    }

    /// Takes what a run told. Whether something shows differently now.
    pub fn arrived(&mut self, id: u64, news: News, slowest: bool) -> bool {
        let is = |run: &Option<Run>| run.as_ref().is_some_and(|r| r.id == id);
        // Of a program ended since: too late.
        let Some(slot) = self
            .slots
            .values_mut()
            .find(|s| is(&s.run) || is(&s.acting))
        else {
            return false;
        };
        let acting = is(&slot.acting);
        let run = if acting {
            &mut slot.acting
        } else {
            &mut slot.run
        };
        let now = Instant::now();
        match news {
            News::Card(card) => {
                if let Some(run) = run {
                    run.answered = true;
                }
                // In the performance profile programs run less often.
                let least = if slowest { 5 } else { 1 };
                slot.next = card
                    .again
                    .map(|minutes| now + Duration::from_mins(u64::from(minutes.max(least))));
                let changed = slot.problem.is_some() || slot.card.rows != card.rows;
                slot.problem = None;
                slot.card = card;
                changed
            }
            News::Problem(problem) => {
                slot.problem = Some(problem);
                true
            }
            News::Ended => {
                let failed = run.take().is_none_or(|r| !r.answered || r.stay);
                if !failed || acting {
                    return false;
                }
                slot.next = Some(now + RETRY);
                let silent = slot.problem.is_none() && slot.card.rows.is_empty();
                if silent {
                    slot.problem = Some("The program ended without printing a card".into());
                }
                silent
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    /// A `widgets` folder with one widget, `test`, whose program is these
    /// lines of a batch file.
    fn widgets(name: &str, stay: bool, lines: &str) -> io::Result<PathBuf> {
        let folder =
            std::env::temp_dir().join(format!("norbanner-external-{name}-{}", std::process::id()));
        fs::create_dir_all(folder.join("test"))?;
        let manifest = serde_json::json!({
            "program": "cmd.exe", "args": ["/d", "/c", ".\\card.cmd"], "stay": stay,
            "styles": [{"id": "a", "size": [300.0, 200.0]}, {"id": "b"}],
            "options": [{"id": "x", "on": true}, {"id": "y"}],
        });
        fs::write(folder.join("test/widget.json"), manifest.to_string())?;
        fs::write(
            folder.join("test/card.cmd"),
            format!("@echo off\r\n{lines}\r\n"),
        )?;
        Ok(folder)
    }

    /// Removes it once its programs, which were in it, are gone.
    fn clean(folder: &Path) -> io::Result<()> {
        for _ in 0..50 {
            if fs::remove_dir_all(folder).is_ok() {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        fs::remove_dir_all(folder)
    }

    /// Lets the runs of `external` tell it what happens until `done`.
    fn until(
        external: &mut External,
        rx: &mpsc::Receiver<(u64, News)>,
        done: impl Fn(&Slot) -> bool,
    ) -> bool {
        let end = Instant::now() + Duration::from_secs(10);
        while !external.slots.values().all(&done) {
            let left = end.saturating_duration_since(Instant::now());
            let Ok((id, news)) = rx.recv_timeout(left) else {
                return false;
            };
            external.arrived(id, news, false);
        }
        true
    }

    fn teller() -> (impl Fn() -> Tell, mpsc::Receiver<(u64, News)>) {
        let (tx, rx) = mpsc::channel();
        let tell = move || -> Tell {
            let tx = tx.clone();
            Box::new(move |id, news| {
                let _ = tx.send((id, news));
            })
        };
        (tell, rx)
    }

    #[test]
    fn a_program_runs_answers_and_is_told_of_a_press() -> Result<(), Box<dyn std::error::Error>> {
        let lines =
            r#"echo {"again":15,"rows":[{"text":"%NORBANNER_OPTIONS%%NORBANNER_ACTION%"}]}"#;
        let folder = widgets("press", false, lines)?;
        let widget = manifest(&folder, "test")?.widget("test");
        assert_eq!((widget.style.as_str(), widget.width), ("a", 300.0));
        let (tell, rx) = teller();
        let mut external = External::default();
        let all = [widget.clone()];
        let text = |e: &External| e.slot(&all[0]).map(|s| s.card.rows[0].text.clone());

        external.keep(&folder, &all, false, &tell);
        assert!(
            external.slots.values().all(|s| s.run.is_none()),
            "out of sight"
        );
        external.keep(&folder, &all, true, &tell);
        assert!(until(&mut external, &rx, |s| s.run.is_none()));
        assert_eq!(text(&external).as_deref(), Some("x"));
        // Nothing runs until it is due.
        external.keep(&folder, &all, true, &tell);
        assert!(external.slots.values().all(|s| s.run.is_none()));

        external.act(&folder, &widget, "+pressed", tell());
        assert!(until(&mut external, &rx, |s| s.acting.is_none()));
        assert_eq!(text(&external).as_deref(), Some("x+pressed"));
        clean(&folder)?;
        Ok(())
    }

    #[test]
    fn one_that_stays_is_closed_out_of_sight() -> Result<(), Box<dyn std::error::Error>> {
        let lines = r#"echo {"rows":[{"text":"hi"}]}
ping -n 60 127.0.0.1 >nul"#;
        let folder = widgets("stay", true, lines)?;
        let all = [manifest(&folder, "test")?.widget("test")];
        let (tell, rx) = teller();
        let mut external = External::default();
        external.keep(&folder, &all, true, &tell);
        assert!(until(&mut external, &rx, |s| !s.card.rows.is_empty()));
        assert!(external.slots.values().all(|s| s.run.is_some()));

        external.keep(&folder, &all, false, &tell);
        assert!(external.slots.values().all(|s| s.run.is_some()), "not yet");
        external.hidden = Instant::now().checked_sub(LINGER);
        external.keep(&folder, &all, false, &tell);
        assert!(external.slots.values().all(|s| s.run.is_none()));
        // Its thread ends at once: the program and what it opened are gone.
        assert!(matches!(
            rx.recv_timeout(Duration::from_secs(5)),
            Ok((_, News::Ended))
        ));
        assert_eq!(external.slot(&all[0]).map(|s| s.card.rows.len()), Some(1));
        clean(&folder)?;
        Ok(())
    }

    #[test]
    fn what_goes_wrong_is_said_and_tried_again_later() -> Result<(), Box<dyn std::error::Error>> {
        let (tell, rx) = teller();
        for (name, lines) in [("json", "echo oops"), ("silent", "exit 1")] {
            let folder = widgets(name, false, lines)?;
            let all = [manifest(&folder, "test")?.widget("test")];
            let mut external = External::default();
            external.keep(&folder, &all, true, &tell);
            assert!(until(&mut external, &rx, |s| s.run.is_none()));
            let slot = external.slot(&all[0]);
            assert!(slot.is_some_and(|s| s.problem.is_some()), "{name}");
            assert!(slot.is_some_and(|s| s.next > Some(Instant::now())));
            clean(&folder)?;
        }
        let gone = Widget {
            kind: KIND.into(),
            program: "gone".into(),
            ..Widget::default()
        };
        let mut external = External::default();
        assert!(external.keep(&std::env::temp_dir(), &[gone], true, &tell));
        Ok(())
    }

    #[test]
    fn widgets_stay_in_their_folder() {
        let folder = Path::new("w");
        assert_eq!(home(folder, "water"), Some(folder.join("water")));
        for name in ["", ".", "..", "../x", "a\\b", "c:", ".git"] {
            assert_eq!(home(folder, name), None, "{name}");
        }
    }

    #[test]
    fn a_card_is_read_with_its_defaults() -> Result<(), String> {
        let card = Card::parse(
            r#"{"rows":[{"text":"日","size":"huge","lang":"ja"},{"text":"Headset","on":false},
                {"buttons":[{"text":"Sí","action":"yes","main":true}]}]}"#
                .as_bytes(),
        )?;
        assert_eq!(card.again, None);
        assert_eq!(
            (card.rows[0].size, card.rows[0].color),
            (Size::Huge, Ink::Normal)
        );
        assert!(!card.rows[0].is_item() && card.rows[1].is_item());
        assert!(card.rows[2].buttons[0].main);
        assert!(Card::parse(br#"{"rows":[{"size":"giant"}]}"#).is_err());
        let many = format!(r#"{{"rows":[{}{{}}]}}"#, "{},".repeat(99));
        assert_eq!(Card::parse(many.as_bytes())?.rows.len(), MOST_ROWS);
        Ok(())
    }
}
