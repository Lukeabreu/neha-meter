//! Finished fights, kept in a database file for the logs window: every boss fight a
//! counted player dealt damage in, kill or not, every dummy run that finished, and what
//! the user asked to save by hand. Nothing is deleted on its own; the logs window has the
//! tools for that.

use std::{
    fmt,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, mpsc},
    thread,
};

use rusqlite::{Connection, OptionalExtension, params, params_from_iter, types::Value};
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;

use crate::{MeterUpdate, dummy::RunState};

// One statement list per version of the schema; a later round adds its own at the end.
const MIGRATIONS: [&str; 1] = ["
    CREATE TABLE fights (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        saved_at_ms INTEGER NOT NULL,
        fight_start_ms INTEGER NOT NULL,
        duration_ms INTEGER NOT NULL,
        boss_name TEXT NOT NULL,
        dungeon TEXT,
        difficulty TEXT,
        cleared INTEGER NOT NULL,
        dummy INTEGER NOT NULL,
        boss_hp INTEGER,
        boss_max_hp INTEGER,
        boss_hp_pct REAL,
        boss_only_damage INTEGER NOT NULL,
        local_player TEXT NOT NULL,
        my_dps REAL NOT NULL,
        players TEXT NOT NULL,
        search TEXT NOT NULL,
        favorite INTEGER NOT NULL DEFAULT 0,
        snapshot TEXT NOT NULL
    );
    CREATE INDEX fights_by_start ON fights (fight_start_ms);
"];
const PREVIEW_COLUMNS: &str = "id, fight_start_ms, duration_ms, boss_name, dungeon, difficulty, \
     cleared, dummy, boss_hp_pct, boss_only_damage, local_player, my_dps, players, favorite";
// A shorter search is no filter, as in the list this one is modelled on.
const SEARCH_MIN_CHARS: usize = 3;
const DEFAULT_PAGE_SIZE: u32 = 10;

#[derive(Debug)]
pub enum Error {
    Database(rusqlite::Error),
    File(std::io::Error),
    /// The file was written by a later version of the app and is left alone.
    Newer(i64),
    Poisoned,
    NotFound(i64),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Database(error) => write!(f, "fights database: {error}"),
            Self::File(error) => write!(f, "fights database file: {error}"),
            Self::Newer(version) => write!(
                f,
                "fights database has schema {version}, newer than this version of the app reads"
            ),
            Self::Poisoned => write!(f, "fights database lock is poisoned"),
            Self::NotFound(id) => write!(f, "no saved fight with id {id}"),
        }
    }
}

impl From<rusqlite::Error> for Error {
    fn from(error: rusqlite::Error) -> Self {
        Self::Database(error)
    }
}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        Self::File(error)
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// A finished fight as it is stored: the columns the list needs and the last snapshot.
#[derive(Debug, Clone, PartialEq)]
pub struct Fight {
    pub fight_start_ms: u64,
    pub duration_ms: u64,
    /// Empty for a fight without a boss, which only a save by hand keeps.
    pub boss_name: String,
    pub dungeon: Option<String>,
    pub difficulty: Option<String>,
    pub cleared: bool,
    pub dummy: bool,
    /// What the boss had left and its maximum, for a boss that is no dummy.
    pub boss_hp: Option<(u64, u64)>,
    pub boss_only_damage: bool,
    /// Empty while the local character is not known.
    pub local_player: String,
    pub my_dps: f64,
    /// Name and class id, highest damage first.
    pub players: Vec<(String, u32)>,
    /// What `get_snapshot` returned when the fight ended, as JSON.
    pub snapshot: String,
}

impl Fight {
    /// The fight `update` ends, when it is one to keep. On its own the meter keeps a boss
    /// fight that started and in which a player dealt damage, and a dummy run that
    /// finished; `manual` keeps whatever is on the meter.
    pub fn of(update: &MeterUpdate, manual: bool, boss_only_damage: bool) -> Option<Self> {
        let started = update.snapshot.started_at_ms?;
        let boss = update.boss.as_ref();
        let dummy = boss.is_some_and(|boss| boss.dummy);
        let run = update
            .dummy_run
            .as_ref()
            .filter(|run| dummy && run.state == RunState::Finished);
        let mut players: Vec<_> = update.snapshot.players.iter().collect();
        players.sort_by_key(|player| std::cmp::Reverse(player.stats.damage));
        let kept = match boss {
            Some(_) if dummy => run.is_some(),
            Some(_) => players.iter().any(|player| player.stats.damage > 0),
            None => false,
        };
        if !(kept || manual) {
            return None;
        }
        let place = boss
            .filter(|_| !dummy)
            .and_then(|boss| neha_catalog::npc_dungeon(boss.npc_code));
        let local_player = update.local_player.clone().unwrap_or_default();
        let own_dps = players
            .iter()
            .find(|player| player.stats.player.name == local_player)
            .map_or(0.0, |player| player.stats.dps);
        Some(Self {
            fight_start_ms: started,
            // A run counts as long as it was timed for, not from its first to its last hit.
            duration_ms: run.map_or(update.snapshot.duration_ms, |run| {
                (run.elapsed_s * 1_000.0).round() as u64
            }),
            boss_name: boss.map(|boss| boss.name.clone()).unwrap_or_default(),
            dungeon: place.map(|place| place.dungeon.to_owned()),
            difficulty: place.and_then(|place| place.difficulty).map(str::to_owned),
            cleared: update.cleared,
            dummy,
            boss_hp: boss.filter(|_| !dummy).map(|boss| (boss.hp, boss.max_hp)),
            boss_only_damage,
            my_dps: run.map_or(own_dps, |run| run.dps),
            local_player,
            players: players
                .iter()
                .map(|player| {
                    let player = &player.stats.player;
                    (player.name.clone(), player.class_id.unwrap_or_default())
                })
                .collect(),
            snapshot: serde_json::to_string(update).ok()?,
        })
    }

    /// What an attempt left of the boss, in percent of its maximum.
    fn boss_hp_pct(&self) -> Option<f64> {
        let (hp, max_hp) = self
            .boss_hp
            .filter(|(_, max_hp)| !self.cleared && *max_hp > 0)?;
        Some((hp as f64 * 100.0 / max_hp as f64).clamp(0.0, 100.0))
    }

    // Lower case, one line for the boss and one per player as `class:name`.
    fn search_text(&self) -> String {
        let mut text = format!("\n{}\n", self.boss_name.to_lowercase());
        for (name, class_id) in &self.players {
            text.push_str(&format!("{class_id}:{}\n", name.to_lowercase()));
        }
        text
    }
}

/// One row of the list of the logs window.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub id: i64,
    pub fight_start: u64,
    pub boss_name: String,
    pub duration: u64,
    pub classes: Vec<u32>,
    pub names: Vec<String>,
    pub local_player: String,
    pub my_dps: f64,
    pub favorite: bool,
    pub cleared: bool,
    pub boss_only_damage: bool,
    pub dummy: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dungeon: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub difficulty: Option<String>,
    /// Only for an attempt that did not kill the boss.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub boss_hp_pct: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Overview {
    pub encounters: Vec<Preview>,
    pub total_encounters: u64,
}

/// A saved fight with its snapshot, as it was stored.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Loaded {
    pub id: i64,
    pub favorite: bool,
    pub cleared: bool,
    pub fight_start: u64,
    pub duration: u64,
    pub boss_hp_pct: Option<f64>,
    pub dummy: bool,
    pub boss_only_damage: bool,
    pub snapshot: Box<RawValue>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DbInfo {
    pub size: String,
    pub total_encounters: u64,
    pub total_encounters_filtered: u64,
}

/// The filter of the list. A switch that is off, an empty text and an empty list filter
/// nothing; `min_duration` is in seconds.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Filter {
    pub min_duration: Option<f64>,
    pub bosses: Option<Vec<String>>,
    pub cleared: Option<bool>,
    pub favorite: Option<bool>,
    pub difficulty: Option<String>,
    pub sort: Option<String>,
    pub order: Option<String>,
    /// Every fight but the dummy runs, unless those are asked for. A boss is listed whether
    /// or not a difficulty is known for it.
    pub raids_only: Option<bool>,
    pub local_player: Option<String>,
    pub boss_only_damage: Option<bool>,
    pub dummy: Option<bool>,
}

/// Which fights a cleanup of the logs window deletes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Sweep {
    All,
    /// Boss fights that were not won; a dummy run is no failed attempt.
    Uncleared,
    ShorterThanMs(i64),
    StartedBeforeMs(i64),
}

pub struct Store {
    connection: Mutex<Connection>,
    path: PathBuf,
}

impl Store {
    /// Opens the database at `path`, creating it and bringing its schema up to date.
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut connection = Connection::open(path)?;
        let version: i64 = connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
        let known = MIGRATIONS.len() as i64;
        if version > known {
            return Err(Error::Newer(version));
        }
        for (index, migration) in MIGRATIONS.iter().enumerate().skip(version.max(0) as usize) {
            let transaction = connection.transaction()?;
            transaction.execute_batch(migration)?;
            transaction.pragma_update(None, "user_version", index as i64 + 1)?;
            transaction.commit()?;
        }
        Ok(Self {
            connection: Mutex::new(connection),
            path: path.to_owned(),
        })
    }

    fn connection(&self) -> Result<MutexGuard<'_, Connection>> {
        self.connection.lock().map_err(|_| Error::Poisoned)
    }

    /// Stores `fight` and returns its row, or `None` when the same fight is already there,
    /// as when the user saves by hand a fight the meter kept on its own.
    pub fn save(&self, fight: &Fight, saved_at_ms: u64) -> Result<Option<Preview>> {
        let connection = self.connection()?;
        let same: Option<i64> = connection
            .query_row(
                "SELECT id FROM fights WHERE fight_start_ms = ?1 AND duration_ms = ?2
                 AND boss_name = ?3 AND local_player = ?4",
                params![
                    int(fight.fight_start_ms),
                    int(fight.duration_ms),
                    fight.boss_name,
                    fight.local_player
                ],
                |row| row.get(0),
            )
            .optional()?;
        if same.is_some() {
            return Ok(None);
        }
        let players = serde_json::to_string(&fight.players).unwrap_or_else(|_| "[]".to_owned());
        connection.execute(
            "INSERT INTO fights (saved_at_ms, fight_start_ms, duration_ms, boss_name, dungeon,
                 difficulty, cleared, dummy, boss_hp, boss_max_hp, boss_hp_pct, boss_only_damage,
                 local_player, my_dps, players, search, snapshot)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)",
            params![
                int(saved_at_ms),
                int(fight.fight_start_ms),
                int(fight.duration_ms),
                fight.boss_name,
                fight.dungeon,
                fight.difficulty,
                fight.cleared,
                fight.dummy,
                fight.boss_hp.map(|(hp, _)| int(hp)),
                fight.boss_hp.map(|(_, max_hp)| int(max_hp)),
                fight.boss_hp_pct(),
                fight.boss_only_damage,
                fight.local_player,
                fight.my_dps,
                players,
                fight.search_text(),
                fight.snapshot,
            ],
        )?;
        let id = connection.last_insert_rowid();
        let preview = connection.query_row(
            &format!("SELECT {PREVIEW_COLUMNS} FROM fights WHERE id = ?1"),
            [id],
            preview,
        )?;
        Ok(Some(preview))
    }

    /// One page of the list, `page` counted from 1, and how many fights pass the filter.
    pub fn previews(
        &self,
        page: u32,
        page_size: u32,
        search: &str,
        filter: &Filter,
    ) -> Result<Overview> {
        let mut wheres = vec!["1 = 1".to_owned()];
        let mut values: Vec<Value> = Vec::new();
        let on = |switch: Option<bool>| switch.unwrap_or(false);
        let text = |text: &Option<String>| text.clone().filter(|text| !text.is_empty());
        if let Some(seconds) = filter.min_duration.filter(|seconds| *seconds > 0.0) {
            wheres.push("duration_ms >= ?".to_owned());
            values.push(Value::Integer((seconds * 1_000.0) as i64));
        }
        if let Some(bosses) = filter.bosses.as_ref().filter(|bosses| !bosses.is_empty()) {
            let marks = vec!["?"; bosses.len()].join(",");
            wheres.push(format!("boss_name IN ({marks})"));
            values.extend(bosses.iter().cloned().map(Value::Text));
        }
        for (switch, column) in [
            (filter.cleared, "cleared"),
            (filter.favorite, "favorite"),
            (filter.boss_only_damage, "boss_only_damage"),
            (filter.dummy, "dummy"),
        ] {
            if on(switch) {
                wheres.push(format!("{column} = 1"));
            }
        }
        if on(filter.raids_only) && !on(filter.dummy) {
            wheres.push("dummy = 0".to_owned());
        }
        for (wanted, column) in [
            (text(&filter.difficulty), "difficulty"),
            (text(&filter.local_player), "local_player"),
        ] {
            if let Some(wanted) = wanted {
                wheres.push(format!("{column} = ?"));
                values.push(Value::Text(wanted));
            }
        }
        if search.trim().chars().count() >= SEARCH_MIN_CHARS {
            for term in search.to_lowercase().split_whitespace() {
                wheres.push("instr(search, ?) > 0".to_owned());
                values.push(Value::Text(needle(term)));
            }
        }
        let wheres = wheres.join(" AND ");
        let column = match filter.sort.as_deref() {
            Some("my_dps") => "my_dps",
            Some("duration") => "duration_ms",
            _ => "id",
        };
        let order = match filter.order.as_deref() {
            Some("asc") => "ASC",
            _ => "DESC",
        };
        let page_size = if page_size == 0 {
            DEFAULT_PAGE_SIZE
        } else {
            page_size
        };

        let connection = self.connection()?;
        let total: i64 = connection.query_row(
            &format!("SELECT COUNT(*) FROM fights WHERE {wheres}"),
            params_from_iter(values.iter()),
            |row| row.get(0),
        )?;
        values.push(Value::Integer(i64::from(page_size)));
        values.push(Value::Integer(
            i64::from(page.saturating_sub(1)) * i64::from(page_size),
        ));
        let encounters = connection
            .prepare(&format!(
                "SELECT {PREVIEW_COLUMNS} FROM fights WHERE {wheres}
                 ORDER BY {column} {order}, id {order} LIMIT ? OFFSET ?"
            ))?
            .query_map(params_from_iter(values.iter()), preview)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(Overview {
            encounters,
            total_encounters: unsigned(total),
        })
    }

    pub fn load(&self, id: i64) -> Result<Loaded> {
        self.connection()?
            .query_row(
                "SELECT id, favorite, cleared, fight_start_ms, duration_ms, boss_hp_pct, dummy,
                     boss_only_damage, snapshot
                 FROM fights WHERE id = ?1",
                [id],
                |row| {
                    let snapshot: String = row.get(8)?;
                    Ok(Loaded {
                        id: row.get(0)?,
                        favorite: row.get(1)?,
                        cleared: row.get(2)?,
                        fight_start: unsigned(row.get(3)?),
                        duration: unsigned(row.get(4)?),
                        boss_hp_pct: row.get(5)?,
                        dummy: row.get(6)?,
                        boss_only_damage: row.get(7)?,
                        snapshot: RawValue::from_string(with_ledger(snapshot)).map_err(
                            |error| rusqlite::Error::ToSqlConversionFailure(Box::new(error)),
                        )?,
                    })
                },
            )
            .optional()?
            .ok_or(Error::NotFound(id))
    }

    /// Returns the new value.
    pub fn toggle_favorite(&self, id: i64) -> Result<bool> {
        self.connection()?
            .query_row(
                "UPDATE fights SET favorite = NOT favorite WHERE id = ?1 RETURNING favorite",
                [id],
                |row| row.get(0),
            )
            .optional()?
            .ok_or(Error::NotFound(id))
    }

    /// Deletes the fights with these ids, favourites included. Returns how many there were.
    pub fn delete(&self, ids: &[i64]) -> Result<usize> {
        let mut connection = self.connection()?;
        let transaction = connection.transaction()?;
        let mut deleted = 0;
        for id in ids {
            deleted += transaction.execute("DELETE FROM fights WHERE id = ?1", [id])?;
        }
        transaction.commit()?;
        Ok(deleted)
    }

    /// Deletes what `sweep` covers, sparing the favourites when asked. Returns how many.
    pub fn sweep(&self, sweep: Sweep, keep_favorites: bool) -> Result<usize> {
        let (covered, value) = match sweep {
            Sweep::All => ("1 = 1", None),
            Sweep::Uncleared => ("cleared = 0 AND dummy = 0", None),
            Sweep::ShorterThanMs(ms) => ("duration_ms < ?1", Some(ms)),
            Sweep::StartedBeforeMs(ms) => ("fight_start_ms < ?1", Some(ms)),
        };
        let spared = if keep_favorites {
            "favorite = 0"
        } else {
            "1 = 1"
        };
        let deleted = self.connection()?.execute(
            &format!("DELETE FROM fights WHERE {covered} AND {spared}"),
            params_from_iter(value),
        )?;
        Ok(deleted)
    }

    /// The size of the file, how many fights it holds and how many of them last at least
    /// `min_duration_s`.
    pub fn info(&self, min_duration_s: f64) -> Result<DbInfo> {
        let (total, filtered): (i64, i64) = self.connection()?.query_row(
            "SELECT COUNT(*), COALESCE(SUM(duration_ms >= ?1), 0) FROM fights",
            [(min_duration_s * 1_000.0) as i64],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        Ok(DbInfo {
            size: readable_size(std::fs::metadata(&self.path)?.len()),
            total_encounters: unsigned(total),
            total_encounters_filtered: unsigned(filtered),
        })
    }

    /// Gives back to the system the room deleted fights left in the file.
    pub fn optimize(&self) -> Result<()> {
        self.connection()?
            .execute_batch("VACUUM; PRAGMA optimize;")?;
        Ok(())
    }
}

fn preview(row: &rusqlite::Row<'_>) -> rusqlite::Result<Preview> {
    let players: String = row.get(12)?;
    let players: Vec<(String, u32)> = serde_json::from_str(&players).unwrap_or_default();
    Ok(Preview {
        id: row.get(0)?,
        fight_start: unsigned(row.get(1)?),
        duration: unsigned(row.get(2)?),
        boss_name: row.get(3)?,
        dungeon: row.get(4)?,
        difficulty: row.get(5)?,
        cleared: row.get(6)?,
        dummy: row.get(7)?,
        boss_hp_pct: row.get(8)?,
        boss_only_damage: row.get(9)?,
        local_player: row.get(10)?,
        my_dps: row.get(11)?,
        classes: players.iter().map(|(_, class_id)| *class_id).collect(),
        names: players.into_iter().map(|(name, _)| name).collect(),
        favorite: row.get(13)?,
    })
}

// A number is a class id and `class:name` a player of that class; anything else is part
// of the name of the boss or of a player.
fn needle(term: &str) -> String {
    let class = term.split(':').next().unwrap_or_default();
    let classed = !class.is_empty() && class.bytes().all(|byte| byte.is_ascii_digit());
    match (classed, term.contains(':')) {
        (true, true) => format!("\n{term}"),
        (true, false) => format!("\n{term}:"),
        _ => term.to_owned(),
    }
}

fn int(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

fn unsigned(value: i64) -> u64 {
    u64::try_from(value).unwrap_or_default()
}

fn readable_size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];
    if bytes < 1_024 {
        return format!("{bytes} B");
    }
    let mut size = bytes as f64 / 1_024.0;
    let mut unit = 0;
    while size >= 1_024.0 && unit + 1 < UNITS.len() {
        size /= 1_024.0;
        unit += 1;
    }
    format!("{size:.1} {}", UNITS[unit])
}

enum Job {
    Ended {
        update: Box<MeterUpdate>,
        manual: bool,
        boss_only_damage: bool,
    },
    #[cfg(test)]
    Settle(mpsc::Sender<()>),
}

/// Takes the fights that end and stores them on a thread of its own, so that a slow or
/// failing write never holds the meter.
#[derive(Clone)]
pub struct Keeper {
    jobs: mpsc::Sender<Job>,
}

impl Keeper {
    /// `saved` is told of every fight that was stored.
    pub fn start(
        store: Arc<Store>,
        saved: impl Fn(&Preview) + Send + 'static,
    ) -> std::io::Result<Self> {
        let (jobs, incoming) = mpsc::channel();
        thread::Builder::new()
            .name("neha-fights".to_owned())
            .spawn(move || {
                for job in incoming {
                    match job {
                        Job::Ended {
                            update,
                            manual,
                            boss_only_damage,
                        } => keep(&store, &update, manual, boss_only_damage, &saved),
                        #[cfg(test)]
                        Job::Settle(done) => {
                            let _ = done.send(());
                        }
                    }
                }
            })?;
        Ok(Self { jobs })
    }

    /// Hands over what the meter showed when an encounter ended; `manual` when the user
    /// asked for it to be saved.
    pub fn offer(&self, update: MeterUpdate, manual: bool, boss_only_damage: bool) {
        let job = Job::Ended {
            update: Box::new(update),
            manual,
            boss_only_damage,
        };
        if self.jobs.send(job).is_err() {
            log::warn!("fights: the fight was not saved, the thread that saves is gone");
        }
    }

    /// Waits until everything offered so far was dealt with.
    #[cfg(test)]
    pub fn settle(&self) {
        let (done, settled) = mpsc::channel();
        self.jobs.send(Job::Settle(done)).unwrap();
        settled.recv().unwrap();
    }
}

fn keep(
    store: &Store,
    update: &MeterUpdate,
    manual: bool,
    boss_only_damage: bool,
    saved: &impl Fn(&Preview),
) {
    let Some(fight) = Fight::of(update, manual, boss_only_damage) else {
        return;
    };
    match store.save(&fight, crate::now_ms()) {
        Ok(Some(preview)) => {
            log::info!(
                "fights: saved #{} {:?} cleared={} dummy={} duration_ms={} manual={manual}",
                preview.id,
                preview.boss_name,
                preview.cleared,
                preview.dummy,
                preview.duration
            );
            saved(&preview);
        }
        Ok(None) => log::info!("fights: {:?} is already saved", fight.boss_name),
        Err(error) => log::error!("fights: {:?} was not saved: {error}", fight.boss_name),
    }
}

// What a fight did to the players besides damage, empty as the meter sends it when there
// was none: fights saved before the meter kept it have to read the same way.
const LEDGER_FIGHT_KEYS: [&str; 5] = [
    "enemy_skills",
    "boss_effects",
    "deaths",
    "interrupts",
    "local_casts",
];
const LEDGER_PLAYER_COUNTS: [&str; 11] = [
    "damage_taken",
    "hits_taken",
    "evaded_hits_taken",
    "parried_hits_taken",
    "absorbed_damage",
    "healing_received",
    "absorbed_given",
    "control_ms",
    "rdps_damage_given",
    "rdps_damage_received",
    "rdps_unvalued_damage",
];
const LEDGER_PLAYER_LISTS: [&str; 10] = [
    "taken_skills",
    "shields",
    "heal_skills",
    "effects",
    "shields_given",
    "controls",
    "rdps_given",
    "rdps_received",
    "rdps_unvalued",
    "rdps_skills",
];
// A barrier's caster was not kept before the meter could tell it.
const LEDGER_SHIELD_KEYS: [&str; 2] = ["caster", "by"];

/// A stored snapshot with the ledger's fields it lacks put in, empty. A snapshot that is
/// no JSON object is returned as it is.
fn with_ledger(snapshot: String) -> String {
    let Ok(serde_json::Value::Object(mut fight)) = serde_json::from_str(&snapshot) else {
        return snapshot;
    };
    let mut filled = false;
    let mut fill = |object: &mut serde_json::Map<String, serde_json::Value>,
                    key: &str,
                    empty: serde_json::Value| {
        if !object.contains_key(key) {
            object.insert(key.to_owned(), empty);
            filled = true;
        }
    };
    for key in LEDGER_FIGHT_KEYS {
        fill(&mut fight, key, serde_json::json!([]));
    }
    if let Some(serde_json::Value::Array(players)) = fight.get_mut("players") {
        for player in players
            .iter_mut()
            .filter_map(serde_json::Value::as_object_mut)
        {
            for key in LEDGER_PLAYER_COUNTS {
                fill(player, key, serde_json::json!(0));
            }
            for key in LEDGER_PLAYER_LISTS {
                fill(player, key, serde_json::json!([]));
            }
            if let Some(serde_json::Value::Array(shields)) = player.get_mut("shields") {
                for shield in shields
                    .iter_mut()
                    .filter_map(serde_json::Value::as_object_mut)
                {
                    for key in LEDGER_SHIELD_KEYS {
                        fill(shield, key, serde_json::Value::Null);
                    }
                }
            }
        }
    }
    if !filled {
        return snapshot;
    }
    serde_json::to_string(&fight).unwrap_or(snapshot)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A database file of its own in the temporary directory, removed when dropped.
    pub(crate) struct Scratch(pub PathBuf);

    impl Scratch {
        pub(crate) fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "neha-fights-{name}-{}-{:?}.db",
                std::process::id(),
                thread::current().id()
            ));
            let _ = std::fs::remove_file(&path);
            Self(path)
        }

        pub(crate) fn store(&self) -> Store {
            Store::open(&self.0).unwrap()
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    fn kill(start_s: u64, boss: &str, duration_s: u64) -> Fight {
        Fight {
            fight_start_ms: start_s * 1_000,
            duration_ms: duration_s * 1_000,
            boss_name: boss.to_owned(),
            dungeon: Some("Urugugu Canyon".to_owned()),
            difficulty: Some("Conquest (Hard)".to_owned()),
            cleared: true,
            dummy: false,
            boss_hp: Some((0, 1_000)),
            boss_only_damage: true,
            local_player: "Neha".to_owned(),
            my_dps: duration_s as f64 * 10.0,
            players: vec![("Kael".to_owned(), 11), ("Neha".to_owned(), 15)],
            snapshot: format!(
                r#"{{"duration_ms":{},"total_dps":1234.5,"enemy_skills":[],"boss_effects":[],"deaths":[],"interrupts":[],"local_casts":[]}}"#,
                duration_s * 1_000
            ),
        }
    }

    fn empty_player(damage: u64, shields: serde_json::Value) -> serde_json::Value {
        serde_json::json!({
            "damage": damage,
            "deaths": 1,
            "damage_taken": 0,
            "hits_taken": 0,
            "evaded_hits_taken": 0,
            "parried_hits_taken": 0,
            "absorbed_damage": 0,
            "healing_received": 0,
            "taken_skills": [],
            "shields": shields,
            "heal_skills": [],
            "effects": [],
            "absorbed_given": 0,
            "shields_given": [],
            "control_ms": 0,
            "controls": [],
            "rdps_damage_given": 0,
            "rdps_damage_received": 0,
            "rdps_unvalued_damage": 0,
            "rdps_given": [],
            "rdps_received": [],
            "rdps_unvalued": [],
            "rdps_skills": [],
        })
    }

    #[test]
    fn a_fight_saved_before_the_ledger_loads_with_it_empty() {
        let scratch = Scratch::new("ledger");
        let store = scratch.store();
        let old = Fight {
            snapshot: r#"{"duration_ms":1000,"players":[{"damage":5,"deaths":1}]}"#.to_owned(),
            ..kill(10, "Divine Auldor", 1)
        };
        let id = store.save(&old, 20_000).unwrap().unwrap().id;
        let loaded: serde_json::Value =
            serde_json::from_str(store.load(id).unwrap().snapshot.get()).unwrap();
        assert_eq!(
            loaded,
            serde_json::json!({
                "duration_ms": 1000,
                "enemy_skills": [],
                "boss_effects": [],
                "deaths": [],
                "interrupts": [],
                "local_casts": [],
                "players": [empty_player(5, serde_json::json!([]))],
            })
        );
        // A snapshot that has them all is returned as it was stored.
        let full = loaded.to_string();
        assert_eq!(with_ledger(full.clone()), full);
        assert_eq!(with_ledger("not json".to_owned()), "not json");
    }

    #[test]
    fn a_fight_saved_with_the_first_ledger_loads_with_rdps_casts_and_casters_empty() {
        let scratch = Scratch::new("ledger-first");
        let store = scratch.store();
        let shield = serde_json::json!({
            "skill": {"id": 17_420_000, "name": "Yustiel's Power"},
            "absorbed": 5_116,
            "hits": 2,
        });
        let mut player = empty_player(7, serde_json::json!([shield]));
        let player_object = player.as_object_mut().unwrap();
        for key in [
            "absorbed_given",
            "shields_given",
            "control_ms",
            "controls",
            "rdps_damage_given",
            "rdps_damage_received",
            "rdps_unvalued_damage",
            "rdps_given",
            "rdps_received",
            "rdps_unvalued",
            "rdps_skills",
        ] {
            player_object.remove(key);
        }
        let saved = serde_json::json!({
            "duration_ms": 1000,
            "enemy_skills": [],
            "boss_effects": [],
            "deaths": [],
            "players": [player],
        });
        let old = Fight {
            snapshot: saved.to_string(),
            ..kill(10, "Divine Auldor", 1)
        };
        let id = store.save(&old, 20_000).unwrap().unwrap().id;
        let loaded: serde_json::Value =
            serde_json::from_str(store.load(id).unwrap().snapshot.get()).unwrap();
        let mut shield = shield;
        shield["caster"] = serde_json::Value::Null;
        shield["by"] = serde_json::Value::Null;
        assert_eq!(
            loaded,
            serde_json::json!({
                "duration_ms": 1000,
                "enemy_skills": [],
                "boss_effects": [],
                "deaths": [],
                "interrupts": [],
                "local_casts": [],
                "players": [empty_player(7, serde_json::json!([shield]))],
            })
        );
    }

    fn attempt(start_s: u64, boss: &str, duration_s: u64, hp: u64) -> Fight {
        Fight {
            cleared: false,
            boss_hp: Some((hp, 1_000)),
            ..kill(start_s, boss, duration_s)
        }
    }

    fn dummy_run(start_s: u64) -> Fight {
        Fight {
            boss_name: "Training Scarecrow".to_owned(),
            dungeon: None,
            difficulty: None,
            cleared: false,
            dummy: true,
            boss_hp: None,
            players: vec![("Neha".to_owned(), 15)],
            ..kill(start_s, "", 60)
        }
    }

    /// Kills of 100, 40 and 20 s, an attempt of 50 s, a boss without a difficulty and a
    /// dummy run, with ids 1 to 6 in that order.
    fn filled(scratch: &Scratch) -> Store {
        let store = scratch.store();
        let fights = [
            kill(1, "Divine Auldor", 100),
            kill(2, "Judge Urahum", 40),
            Fight {
                local_player: "Mira".to_owned(),
                boss_only_damage: false,
                players: vec![("Mira".to_owned(), 14), ("Rin".to_owned(), 17)],
                ..kill(3, "Divine Auldor", 20)
            },
            attempt(4, "Judge Urahum", 50, 375),
            Fight {
                dungeon: None,
                difficulty: None,
                ..kill(5, "Wandering Guardian", 70)
            },
            dummy_run(6),
        ];
        for fight in &fights {
            assert!(store.save(fight, 9).unwrap().is_some());
        }
        store
    }

    fn ids(store: &Store, search: &str, filter: Filter) -> Vec<i64> {
        let overview = store.previews(1, 50, search, &filter).unwrap();
        assert_eq!(
            overview.total_encounters as usize,
            overview.encounters.len()
        );
        overview.encounters.iter().map(|row| row.id).collect()
    }

    fn on() -> Option<bool> {
        Some(true)
    }

    #[test]
    fn saved_fight_is_listed_with_what_the_list_shows_and_read_back_as_it_was() {
        let scratch = Scratch::new("round-trip");
        let store = scratch.store();
        let fight = attempt(1_700_000_000, "Divine Auldor", 20, 375);
        let saved = store.save(&fight, 5).unwrap().unwrap();

        assert_eq!(
            serde_json::to_value(&saved).unwrap(),
            serde_json::json!({
                "id": 1,
                "fightStart": 1_700_000_000_000u64,
                "bossName": "Divine Auldor",
                "duration": 20_000,
                "classes": [11, 15],
                "names": ["Kael", "Neha"],
                "localPlayer": "Neha",
                "myDps": 200.0,
                "favorite": false,
                "cleared": false,
                "bossOnlyDamage": true,
                "dummy": false,
                "dungeon": "Urugugu Canyon",
                "difficulty": "Conquest (Hard)",
                "bossHpPct": 37.5,
            })
        );
        let loaded = store.load(1).unwrap();
        assert_eq!(loaded.snapshot.get(), fight.snapshot);
        assert_eq!(
            (loaded.cleared, loaded.boss_hp_pct, loaded.duration),
            (false, Some(37.5), 20_000)
        );
        assert!(store.save(&fight, 6).unwrap().is_none(), "the same fight");
        assert!(matches!(store.load(2), Err(Error::NotFound(2))));

        let kill = store
            .save(&kill(2, "Divine Auldor", 30), 7)
            .unwrap()
            .unwrap();
        assert!(kill.cleared && kill.boss_hp_pct.is_none());
        let run = store.save(&dummy_run(3), 8).unwrap().unwrap();
        let run = serde_json::to_value(&run).unwrap();
        assert_eq!(
            (&run["dummy"], &run["cleared"]),
            (&true.into(), &false.into())
        );
        assert!(run.get("bossHpPct").is_none() && run.get("dungeon").is_none());
    }

    #[test]
    fn file_is_read_again_after_a_restart_and_a_newer_schema_is_left_alone() {
        let scratch = Scratch::new("restart");
        let first = scratch.store();
        first.save(&kill(1, "Divine Auldor", 100), 5).unwrap();
        assert!(first.toggle_favorite(1).unwrap());
        drop(first);

        let restarted = scratch.store();
        let overview = restarted.previews(1, 10, "", &Filter::default()).unwrap();
        assert_eq!(overview.total_encounters, 1);
        assert!(overview.encounters[0].favorite);
        let next = restarted.save(&kill(2, "Judge Urahum", 40), 6).unwrap();
        assert_eq!(next.unwrap().id, 2);
        drop(restarted);

        let connection = Connection::open(&scratch.0).unwrap();
        connection.pragma_update(None, "user_version", 99).unwrap();
        drop(connection);
        assert!(matches!(Store::open(&scratch.0), Err(Error::Newer(99))));
    }

    #[test]
    fn list_is_paged_and_sorted() {
        let scratch = Scratch::new("paging");
        let store = filled(&scratch);
        let page = |page, sort: &str, order: &str| {
            let filter = Filter {
                sort: Some(sort.to_owned()),
                order: Some(order.to_owned()),
                ..Filter::default()
            };
            let overview = store.previews(page, 4, "", &filter).unwrap();
            assert_eq!(overview.total_encounters, 6);
            overview
                .encounters
                .iter()
                .map(|row| row.id)
                .collect::<Vec<_>>()
        };

        assert_eq!(page(1, "id", "desc"), [6, 5, 4, 3]);
        assert_eq!(page(2, "id", "desc"), [2, 1]);
        assert_eq!(page(3, "id", "desc"), [0i64; 0]);
        assert_eq!(page(1, "id", "asc"), [1, 2, 3, 4]);
        assert_eq!(page(1, "duration", "desc"), [1, 5, 6, 4]);
        assert_eq!(page(1, "my_dps", "asc"), [3, 2, 4, 6]);
        assert_eq!(ids(&store, "", Filter::default()), [6, 5, 4, 3, 2, 1]);
    }

    #[test]
    fn search_matches_the_boss_the_players_and_their_classes() {
        let scratch = Scratch::new("search");
        let store = filled(&scratch);
        let found = |search: &str| ids(&store, search, Filter::default());

        assert_eq!(found("auldor"), [3, 1]);
        assert_eq!(found("DIVINE aul"), [3, 1]);
        assert_eq!(found("mira"), [3]);
        assert_eq!(found("kael urahum"), [4, 2]);
        assert_eq!(found("17:rin"), [3]);
        assert_eq!(found("15:mira"), [0i64; 0]);
        assert_eq!(found("scarecrow 15"), [6]);
        assert_eq!(found("nobody"), [0i64; 0]);
        assert_eq!(found("zz"), [6, 5, 4, 3, 2, 1], "too short to be a search");
    }

    #[test]
    fn each_filter_narrows_the_list() {
        let scratch = Scratch::new("filters");
        let store = filled(&scratch);
        store.toggle_favorite(2).unwrap();
        let only = |filter: Filter| ids(&store, "", filter);

        let min_duration = Filter {
            min_duration: Some(50.0),
            ..Filter::default()
        };
        assert_eq!(only(min_duration), [6, 5, 4, 1]);
        let off = Filter {
            min_duration: Some(-1.0),
            cleared: Some(false),
            favorite: Some(false),
            raids_only: Some(false),
            dummy: Some(false),
            difficulty: Some(String::new()),
            local_player: Some(String::new()),
            bosses: Some(Vec::new()),
            ..Filter::default()
        };
        assert_eq!(only(off), [6, 5, 4, 3, 2, 1]);
        let bosses = Filter {
            bosses: Some(vec![
                "Judge Urahum".to_owned(),
                "Wandering Guardian".to_owned(),
            ]),
            ..Filter::default()
        };
        assert_eq!(only(bosses), [5, 4, 2]);
        let cleared = Filter {
            cleared: on(),
            ..Filter::default()
        };
        assert_eq!(only(cleared), [5, 3, 2, 1]);
        let favorite = Filter {
            favorite: on(),
            ..Filter::default()
        };
        assert_eq!(only(favorite), [2]);
        let difficulty = Filter {
            difficulty: Some("Conquest (Hard)".to_owned()),
            ..Filter::default()
        };
        assert_eq!(only(difficulty), [4, 3, 2, 1]);
        let raids_only = Filter {
            raids_only: on(),
            ..Filter::default()
        };
        assert_eq!(
            only(raids_only),
            [5, 4, 3, 2, 1],
            "a boss without a difficulty stays, a dummy run goes"
        );
        let local_player = Filter {
            local_player: Some("Mira".to_owned()),
            ..Filter::default()
        };
        assert_eq!(only(local_player), [3]);
        let boss_only_damage = Filter {
            boss_only_damage: on(),
            ..Filter::default()
        };
        assert_eq!(only(boss_only_damage), [6, 5, 4, 2, 1]);
        let dummy = Filter {
            dummy: on(),
            raids_only: on(),
            ..Filter::default()
        };
        assert_eq!(only(dummy), [6], "asked for by name, raids only or not");

        let from_the_window: Filter = serde_json::from_value(serde_json::json!({
            "minDuration": 30, "bosses": [], "cleared": true, "favorite": false,
            "difficulty": "", "sort": "duration", "order": "asc", "raidsOnly": true,
            "localPlayer": "Neha",
        }))
        .unwrap();
        assert_eq!(only(from_the_window), [2, 5, 1]);
    }

    #[test]
    fn favourite_is_toggled_and_told() {
        let scratch = Scratch::new("favourite");
        let store = filled(&scratch);
        assert!(store.toggle_favorite(4).unwrap());
        assert!(store.load(4).unwrap().favorite);
        assert!(!store.toggle_favorite(4).unwrap());
        assert!(!store.load(4).unwrap().favorite);
        assert!(matches!(
            store.toggle_favorite(77),
            Err(Error::NotFound(77))
        ));
    }

    #[test]
    fn every_cleanup_deletes_what_it_covers_and_spares_favourites_when_asked() {
        let left = |sweep: Option<Sweep>, keep_favorites: bool| {
            let scratch = Scratch::new("cleanup");
            let store = filled(&scratch);
            // An attempt, a short kill and the dummy run.
            for id in [4, 3, 6] {
                store.toggle_favorite(id).unwrap();
            }
            let deleted = match sweep {
                Some(sweep) => store.sweep(sweep, keep_favorites).unwrap(),
                None => store.delete(&[1, 4, 77]).unwrap(),
            };
            let left = ids(&store, "", Filter::default());
            assert_eq!(deleted, 6 - left.len());
            left
        };

        assert_eq!(left(None, true), [6, 5, 3, 2], "by id, favourite or not");
        assert_eq!(left(Some(Sweep::All), true), [6, 4, 3]);
        assert_eq!(left(Some(Sweep::All), false), [0i64; 0]);
        assert_eq!(left(Some(Sweep::Uncleared), true), [6, 5, 4, 3, 2, 1]);
        assert_eq!(left(Some(Sweep::Uncleared), false), [6, 5, 3, 2, 1]);
        assert_eq!(
            left(Some(Sweep::ShorterThanMs(50_000)), true),
            [6, 5, 4, 3, 1]
        );
        assert_eq!(
            left(Some(Sweep::ShorterThanMs(50_000)), false),
            [6, 5, 4, 1]
        );
        assert_eq!(
            left(Some(Sweep::StartedBeforeMs(5_000)), true),
            [6, 5, 4, 3]
        );
        assert_eq!(left(Some(Sweep::StartedBeforeMs(5_000)), false), [6, 5]);
    }

    #[test]
    fn database_info_counts_the_fights_and_optimizing_keeps_them() {
        let scratch = Scratch::new("info");
        let store = filled(&scratch);
        let info = store.info(50.0).unwrap();
        assert_eq!(
            (info.total_encounters, info.total_encounters_filtered),
            (6, 4)
        );
        assert!(info.size.ends_with(" KB"), "{}", info.size);
        assert_eq!(store.info(-1.0).unwrap().total_encounters_filtered, 6);

        store.sweep(Sweep::All, true).unwrap();
        store.optimize().unwrap();
        let empty = store.info(50.0).unwrap();
        assert_eq!(
            (empty.total_encounters, empty.total_encounters_filtered),
            (0, 0)
        );
        assert_eq!(
            serde_json::to_value(&empty).unwrap()["totalEncountersFiltered"],
            0
        );
        assert_eq!(
            (
                readable_size(512),
                readable_size(1_258_291),
                readable_size(3 << 30)
            ),
            ("512 B".to_owned(), "1.2 MB".to_owned(), "3.0 GB".to_owned())
        );
    }
}
