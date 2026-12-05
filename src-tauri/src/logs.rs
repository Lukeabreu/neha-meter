//! What the logs window asks of the saved fights, and what the windows are told of them.

use std::{path::PathBuf, sync::Arc};

use serde::Deserialize;
use tauri::{AppHandle, Emitter, State};

use crate::{
    fights::{self, Sweep},
    logging,
};

/// The saved fights, when their database could be opened, and the folder it is in.
#[derive(Default)]
pub struct Logs {
    pub store: Option<Arc<fights::Store>>,
    pub dir: Option<PathBuf>,
}

impl Logs {
    fn store(&self) -> Result<&fights::Store, String> {
        self.store
            .as_deref()
            .ok_or_else(|| "the fights database is not available".to_owned())
    }
}

/// An id as the windows send it: a number in some calls and a text in others.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum IdArg {
    Number(i64),
    Text(String),
}

impl IdArg {
    fn id(&self) -> Result<i64, String> {
        match self {
            Self::Number(id) => Ok(*id),
            Self::Text(id) => id
                .trim()
                .parse()
                .map_err(|_| format!("{id:?} is not the id of a saved fight")),
        }
    }
}

fn done<T>(command: &str, result: fights::Result<T>) -> Result<T, String> {
    logging::command_result(command, result.map_err(|error| error.to_string()))
}

/// A kill that was saved is told with its id, as the window that uploads kills expects.
pub fn announce(app: &AppHandle, saved: &fights::Preview) {
    if saved.cleared {
        logging::warn_on_error("fights: emit", app.emit("clear-encounter", saved.id));
    }
}

fn deleted(app: &AppHandle, command: &str, result: fights::Result<usize>) -> Result<(), String> {
    let count = done(command, result)?;
    log::info!("{command}: deleted {count} fights");
    logging::warn_on_error(command, app.emit("encounters-deleted", ()));
    Ok(())
}

#[tauri::command(async)]
pub fn load_encounters_preview(
    logs: State<'_, Logs>,
    page: Option<u32>,
    page_size: Option<u32>,
    search: Option<String>,
    filter: Option<fights::Filter>,
) -> Result<fights::Overview, String> {
    done(
        "load_encounters_preview",
        logs.store()?.previews(
            page.unwrap_or(1),
            page_size.unwrap_or_default(),
            search.as_deref().unwrap_or_default(),
            &filter.unwrap_or_default(),
        ),
    )
}

#[tauri::command(async)]
pub fn load_encounter(logs: State<'_, Logs>, id: IdArg) -> Result<fights::Loaded, String> {
    done("load_encounter", logs.store()?.load(id.id()?))
}

#[tauri::command(async)]
pub fn toggle_encounter_favorite(logs: State<'_, Logs>, id: IdArg) -> Result<bool, String> {
    done(
        "toggle_encounter_favorite",
        logs.store()?.toggle_favorite(id.id()?),
    )
}

#[tauri::command(async)]
pub fn delete_encounter(app: AppHandle, logs: State<'_, Logs>, id: IdArg) -> Result<(), String> {
    let result = logs.store()?.delete(&[id.id()?]);
    deleted(&app, "delete_encounter", result)
}

#[tauri::command(async)]
pub fn delete_encounters(
    app: AppHandle,
    logs: State<'_, Logs>,
    ids: Vec<IdArg>,
) -> Result<(), String> {
    let ids = ids.iter().map(IdArg::id).collect::<Result<Vec<_>, _>>()?;
    let result = logs.store()?.delete(&ids);
    deleted(&app, "delete_encounters", result)
}

fn sweep(
    app: &AppHandle,
    logs: &Logs,
    command: &str,
    sweep: Sweep,
    keep_favorites: Option<bool>,
) -> Result<(), String> {
    // Without a word on the favourites they are kept.
    let result = logs.store()?.sweep(sweep, keep_favorites.unwrap_or(true));
    deleted(app, command, result)
}

#[tauri::command(async)]
pub fn delete_all_encounters(
    app: AppHandle,
    logs: State<'_, Logs>,
    keep_favorites: Option<bool>,
) -> Result<(), String> {
    sweep(
        &app,
        &logs,
        "delete_all_encounters",
        Sweep::All,
        keep_favorites,
    )
}

#[tauri::command(async)]
pub fn delete_all_uncleared_encounters(
    app: AppHandle,
    logs: State<'_, Logs>,
    keep_favorites: Option<bool>,
) -> Result<(), String> {
    let command = "delete_all_uncleared_encounters";
    sweep(&app, &logs, command, Sweep::Uncleared, keep_favorites)
}

/// `min_duration` is in seconds.
#[tauri::command(async)]
pub fn delete_encounters_below_min_duration(
    app: AppHandle,
    logs: State<'_, Logs>,
    keep_favorites: Option<bool>,
    min_duration: f64,
) -> Result<(), String> {
    let command = "delete_encounters_below_min_duration";
    let shorter = Sweep::ShorterThanMs((min_duration * 1_000.0) as i64);
    sweep(&app, &logs, command, shorter, keep_favorites)
}

/// `before` is a time in milliseconds since the epoch.
#[tauri::command(async)]
pub fn delete_encounters_before(
    app: AppHandle,
    logs: State<'_, Logs>,
    keep_favorites: Option<bool>,
    before: f64,
) -> Result<(), String> {
    let command = "delete_encounters_before";
    let earlier = Sweep::StartedBeforeMs(before as i64);
    sweep(&app, &logs, command, earlier, keep_favorites)
}

#[tauri::command(async)]
pub fn get_db_info(
    logs: State<'_, Logs>,
    min_duration: Option<f64>,
) -> Result<fights::DbInfo, String> {
    done(
        "get_db_info",
        logs.store()?.info(min_duration.unwrap_or_default()),
    )
}

#[tauri::command(async)]
pub fn open_db_path(logs: State<'_, Logs>) -> Result<(), String> {
    let dir = logs
        .dir
        .as_deref()
        .ok_or_else(|| "the data folder is not available".to_owned())?;
    logging::open_dir(dir);
    Ok(())
}

#[tauri::command(async)]
pub fn optimize_database(logs: State<'_, Logs>) -> Result<(), String> {
    done("optimize_database", logs.store()?.optimize())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn id_is_taken_as_a_number_or_as_a_text() {
        let id = |json: &str| serde_json::from_str::<IdArg>(json).unwrap().id();
        assert_eq!(id("12"), Ok(12));
        assert_eq!(id("\"12\""), Ok(12));
        assert!(id("\"twelve\"").is_err());
    }
}
