//! The Plugins page: programs from GitHub or the computer that the launcher
//! opens too (see `norbanner_shell::plugins`).

use std::path::{Path, PathBuf};

use norbanner_config::{Paths, external};
use norbanner_shell::{
    launcher,
    plugins::{self, Plugin},
    shell_link,
};

async fn work<R: Send + 'static>(
    f: impl FnOnce() -> Result<R, String> + Send + 'static,
) -> Result<R, String> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| e.to_string())?
}

/// The launcher lists what is installed: tell it that changed.
fn tell_shell() {
    let _ = shell_link::send("apps reload");
}

#[tauri::command]
pub async fn list_plugins() -> Result<Vec<Plugin>, String> {
    work(|| Ok(plugins::list())).await
}

#[tauri::command]
pub async fn refresh_plugins() -> Result<Vec<Plugin>, String> {
    work(plugins::refresh).await
}

#[tauri::command]
pub async fn add_plugin_repository(repository: String) -> Result<Plugin, String> {
    work(move || plugins::add_repository(&repository)).await
}

/// Windows' open dialog for a program; `None` when cancelled.
#[tauri::command]
pub async fn add_plugin_program(
    window: tauri::WebviewWindow,
    filter: String,
) -> Result<Option<Plugin>, String> {
    let owner = window.hwnd().map_err(|e| e.to_string())?.0 as isize;
    work(move || {
        let Some(path) = crate::pick_file(owner, &filter, "*.exe;*.lnk") else {
            return Ok(None);
        };
        let plugin = plugins::add_program(Path::new(&path))?;
        tell_shell();
        Ok(Some(plugin))
    })
    .await
}

#[tauri::command]
pub async fn install_plugin(id: String) -> Result<Plugin, String> {
    work(move || {
        let plugin = plugins::install(&id)?;
        tell_shell();
        Ok(plugin)
    })
    .await
}

#[tauri::command]
pub async fn remove_plugin(id: String) -> Result<(), String> {
    work(move || {
        plugins::remove(&id)?;
        tell_shell();
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn open_plugin(id: String) -> Result<(), String> {
    work(move || plugins::open(&id)).await
}

/// Only a repository's own page: never an address from the window.
#[tauri::command]
pub async fn open_plugin_page(repository: String) -> Result<(), String> {
    work(move || {
        let repository = plugins::parse_repository(&repository).ok_or("bad_repository")?;
        launcher::open(&format!("https://github.com/{repository}")).map_err(|e| e.to_string())
    })
    .await
}

/// The external widgets' folder and what it has.
#[derive(serde::Serialize)]
pub struct Widgets {
    folder: PathBuf,
    widgets: Vec<ExternalWidget>,
}

#[derive(serde::Serialize)]
struct ExternalWidget {
    /// Its folder's name.
    id: String,
    name: String,
    description: String,
}

/// The external widgets of `folder`, or of the usual one when it is empty.
#[tauri::command]
pub async fn external_widgets(folder: String) -> Result<Widgets, String> {
    work(move || {
        let folder = external::folder(&Paths {
            widgets_dir: folder,
            ..Paths::default()
        });
        let widgets = external::installed(&folder)
            .into_iter()
            .map(|(id, own)| ExternalWidget {
                id,
                name: own.name,
                description: own.description,
            })
            .collect();
        Ok(Widgets { folder, widgets })
    })
    .await
}
