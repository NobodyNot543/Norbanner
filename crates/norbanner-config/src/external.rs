//! The external widgets there are: folders with a `widget.json` and a program
//! of the user's (see `docs/WIDGETS.md`). The shell runs them and Settings
//! lists them.

use std::{
    fs,
    path::{Path, PathBuf},
};

use serde::Deserialize;

use crate::{Paths, Widget};

/// The kind of these widgets in `shell.json`.
pub const KIND: &str = "external";

/// `widget.json`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Manifest {
    pub name: String,
    /// What it does, in a few words, for Settings.
    pub description: String,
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
    #[must_use]
    pub fn size(&self, style: &str) -> (f32, f32) {
        let own = self.styles.iter().find(|s| s.id == style);
        own.and_then(|s| s.size)
            .or(self.size)
            .unwrap_or_else(|| crate::widget_size(KIND, style))
    }

    /// A new widget of this program, with its defaults.
    #[must_use]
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

/// The folder the widgets' folders are in: the one chosen in Settings, or
/// `widgets` beside `shell.json`.
#[must_use]
pub fn folder(paths: &Paths) -> PathBuf {
    let chosen = Path::new(&paths.widgets_dir);
    if chosen.is_absolute() {
        return chosen.into();
    }
    crate::default_path().with_file_name("widgets")
}

/// A widget's folder; none when `program` is not a plain name, which would
/// lead out of [`folder`].
#[must_use]
pub fn home(folder: &Path, program: &str) -> Option<PathBuf> {
    let plain =
        !program.is_empty() && !program.starts_with('.') && !program.contains(['/', '\\', ':']);
    plain.then(|| folder.join(program))
}

/// Reads a widget's `widget.json`.
///
/// # Errors
/// What is wrong with it, for the user to read.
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
#[must_use]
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_chosen_folder_is_listed_by_name() -> Result<(), Box<dyn std::error::Error>> {
        let chosen = std::env::temp_dir().join(format!("norbanner-widgets-{}", std::process::id()));
        for (name, manifest) in [
            (
                "b",
                r#"{"name":"Water","description":"Counts","program":"a.exe"}"#,
            ),
            ("a", r#"{"program":"a.exe"}"#),
            ("broken", "{"),
        ] {
            fs::create_dir_all(chosen.join(name))?;
            fs::write(chosen.join(name).join("widget.json"), manifest)?;
        }
        let paths = Paths {
            widgets_dir: chosen.to_string_lossy().into(),
            ..Paths::default()
        };
        let found = installed(&folder(&paths));
        fs::remove_dir_all(&chosen)?;
        let found: Vec<_> = found
            .iter()
            .map(|(id, m)| (id.as_str(), m.name.as_str(), m.description.as_str()))
            .collect();
        assert_eq!(found, [("a", "a", ""), ("b", "Water", "Counts")]);
        assert!(folder(&Paths::default()).ends_with("widgets"));
        Ok(())
    }
}
