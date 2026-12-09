mod combat;
mod dummy;
mod encounter;
mod fights;
mod fps;
mod ledger;
mod live;
mod logging;
mod logs;
mod rdps;

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use encounter::{Boss, Encounter, Enrage, MapView, Observed, StaggerGauge};
use neha_core::{
    BossPace, CombatEvent, EncounterOrigin, EncounterSnapshot, HitPosition, MeterStatus, Player,
    PlayerSnapshot, Skill, TargetKind,
};
use serde::Serialize;
use tauri::{
    AppHandle, Emitter, Listener, LogicalPosition, LogicalSize, Manager, WebviewWindow,
    WindowEvent,
    menu::{CheckMenuItem, Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};

const METER_WINDOW: &str = "main";
const LOGS_WINDOW: &str = "logs";
const MINI_METER_SIZE: (f64, f64) = (1280.0, 200.0);
const DEMO_TICK_MS: u64 = 200;
const DEMO_HEARTBEAT_TICKS: u64 = 150;
const DEMO_LOCAL_PLAYER: &str = "Neha";
const DEMO_BOSS_ID: u64 = 9_000;
// Divine Auldor, whose rage time the catalog knows.
const DEMO_BOSS_CODE: u32 = 2_320_218;
const DEMO_BOSS_HP: u64 = 4_500_000;
const DEMO_REST_TICKS: u64 = 50;
const DEMO_LOSSY_TICKS: std::ops::Range<u64> = 100..125;
// The dungeon the demo boss lives in.
const DEMO_MAP: (u32, &str) = (600_013, "Urugugu Canyon");
const DEMO_COMBAT_POWER: [u64; 4] = [257_757, 241_310, 236_902, 198_455];
const DEMO_STAGGER_MAX: u32 = 1_800;
const DEMO_STAGGERED_TICKS: u64 = 25;
const DEMO_LOCKED_TICKS: u64 = 40;
// Mira is down for these ticks of every pull, then raised.
const DEMO_DEAD_TICKS: std::ops::Range<u64> = 300..340;
const DEMO_DYING_PLAYER: usize = 2;
// Bursts of hits are folded into one snapshot per interval; the first hit after a quiet
// spell is still emitted at once.
const FEED_MIN_INTERVAL: Duration = Duration::from_millis(100);
// Without a hit the windows would show the rates of the last one until the next came.
const FEED_HEARTBEAT: Duration = Duration::from_secs(1);
const DUMMY_RUNS_FILE: &str = "dummy_runs.json";
const FIGHTS_FILE: &str = "fights.db";

#[derive(Debug, Default, Clone, Copy, Serialize)]
struct PlayerStatus {
    ping_ms: Option<u64>,
    energy: Option<u32>,
    energy_bonus: Option<u32>,
    fps: Option<u64>,
}

struct AppState {
    origin: EncounterOrigin,
    encounter: Mutex<Encounter>,
    local_player: Arc<Mutex<Option<String>>>,
    status: Arc<Mutex<PlayerStatus>>,
    fps: fps::FpsMonitor,
    // Told by the windows, and stored with the fights that end while it is so.
    boss_only_damage: Arc<AtomicBool>,
    // `None` when fights are not saved: no live session, or no database to save them in.
    keeper: Option<fights::Keeper>,
    paused: AtomicBool,
    generation: AtomicU64,
    // `None` without a capture to watch, as in the demo.
    capture: Option<live::CaptureHealth>,
}

impl AppState {
    fn new(origin: EncounterOrigin, capture: Option<live::CaptureHealth>) -> Self {
        Self {
            capture,
            ..Self::with_encounter(origin, Encounter::new(origin))
        }
    }

    #[cfg(test)]
    fn with_timing(origin: EncounterOrigin, timing: encounter::Timing) -> Self {
        Self::with_encounter(origin, Encounter::with_timing(origin, timing))
    }

    fn with_encounter(origin: EncounterOrigin, encounter: Encounter) -> Self {
        let local_player = (origin == EncounterOrigin::Demo).then(|| DEMO_LOCAL_PLAYER.to_owned());
        let status = Arc::new(Mutex::new(PlayerStatus::default()));
        Self {
            origin,
            encounter: Mutex::new(encounter),
            local_player: Arc::new(Mutex::new(local_player)),
            fps: fps::FpsMonitor::new(status.clone()),
            status,
            boss_only_damage: Arc::new(AtomicBool::new(true)),
            keeper: None,
            paused: AtomicBool::new(false),
            generation: AtomicU64::new(0),
            capture: None,
        }
    }

    fn update(&self, encounter: &Encounter) -> MeterUpdate {
        meter_update(
            encounter,
            &self.local_player,
            &self.status,
            self.capture.as_ref(),
            self.boss_only_damage.load(Ordering::Relaxed),
        )
    }

    /// Has the fights that end from now on saved by `keeper`. Only a live session has
    /// fights of the user's own: a replay and the demo save nothing.
    fn keep_fights(&mut self, keeper: fights::Keeper) {
        if self.origin == EncounterOrigin::Live {
            self.tell_endings(keeper);
        } else {
            log::info!("fights: {:?} session, nothing is saved", self.origin);
        }
    }

    fn tell_endings(&mut self, keeper: fights::Keeper) {
        let local_player = self.local_player.clone();
        let status = self.status.clone();
        let capture = self.capture.clone();
        let boss_only_damage = self.boss_only_damage.clone();
        let offered = keeper.clone();
        if let Ok(encounter) = self.encounter.get_mut() {
            encounter.on_end(Box::new(move |encounter| {
                // Without a boss only a save by hand keeps the fight.
                if encounter.boss().is_some() {
                    let boss_only = boss_only_damage.load(Ordering::Relaxed);
                    let update = meter_update(
                        encounter,
                        &local_player,
                        &status,
                        capture.as_ref(),
                        boss_only,
                    );
                    offered.offer(update, false, boss_only);
                }
            }));
        }
        self.keeper = Some(keeper);
    }
}

fn meter_update(
    encounter: &Encounter,
    local_player: &Mutex<Option<String>>,
    status: &Mutex<PlayerStatus>,
    capture: Option<&live::CaptureHealth>,
    boss_only_damage: bool,
) -> MeterUpdate {
    let now_ms = now_ms();
    let status = status
        .lock()
        .map_or_else(|_| PlayerStatus::default(), |status| *status);
    let snapshot = encounter.snapshot(now_ms);
    let (time_to_kill_ms, enrage) = encounter.outlook(&snapshot, now_ms);
    let capture = capture.map(|capture| capture.totals().state(encounter.started_at_ms(&snapshot)));
    MeterUpdate {
        snapshot: EncounterView::new(snapshot, encounter, boss_only_damage),
        local_player: local_player
            .lock()
            .map_or(None, |local_player| local_player.clone()),
        ping_ms: status.ping_ms,
        energy: status.energy,
        energy_bonus: status.energy_bonus,
        fps: status.fps,
        ended: encounter.ended(),
        boss: encounter.boss().cloned(),
        cleared: encounter.cleared(),
        time_to_kill_ms,
        enrage,
        dummy: encounter.dummy(),
        dummy_run: encounter.dummy_run(now_ms),
        capture,
        map: encounter.map().cloned(),
    }
}

/// Saves what is on the meter because the user asked, whatever it is, and starts the
/// meter over. Returns the cleared meter, or `None` when nothing was saved: the meter was
/// empty or this session saves nothing.
fn save_now(state: &AppState) -> Option<MeterUpdate> {
    let keeper = state.keeper.as_ref()?;
    let mut encounter = state.encounter.lock().ok()?;
    let update = state.update(&encounter);
    update.snapshot.started_at_ms?;
    log::info!("fights: saving the meter by hand");
    let boss_only_damage = state.boss_only_damage.load(Ordering::Relaxed);
    keeper.offer(update, true, boss_only_damage);
    encounter.reset();
    state.generation.fetch_add(1, Ordering::Relaxed);
    Some(state.update(&encounter))
}

fn listen_to_windows(app: &AppHandle) {
    let handle = app.clone();
    app.listen_any("save-request", move |_| {
        let Some(cleared) = save_now(&handle.state::<AppState>()) else {
            log::info!("save-request: nothing to save");
            return;
        };
        logging::warn_on_error("save-request: emit", handle.emit("save-encounter", ""));
        logging::warn_on_error(
            "save-request: emit",
            handle.emit("encounter-update", cleared),
        );
    });
    let handle = app.clone();
    app.listen_any("boss-only-damage-request", move |event| {
        let enabled = event.payload() == "true";
        log::info!("boss only damage: {enabled}");
        handle
            .state::<AppState>()
            .boss_only_damage
            .store(enabled, Ordering::Relaxed);
    });
}

/// The encounter's snapshot, with what the meter knows of each player besides damage.
#[derive(Debug, Clone, Serialize)]
struct EncounterView {
    origin: EncounterOrigin,
    status: MeterStatus,
    started_at_ms: Option<u64>,
    duration_ms: u64,
    total_damage: u64,
    total_boss_damage: u64,
    total_dps: f64,
    boss_pace: Option<BossPace>,
    players: Vec<PlayerView>,
    /// What enemies hit the players with, by enemy and skill.
    enemy_skills: Vec<ledger::EnemySkill>,
    /// Timed effects on the boss: the players' debuffs and its own.
    boss_effects: Vec<ledger::EffectUptime>,
    deaths: Vec<ledger::DeathView>,
    /// Enemy casts that ended interrupted; the game never says by whom.
    interrupts: Vec<ledger::Interrupt>,
    /// The local player's casts by how they ended; other players' ends are never sent.
    local_casts: Vec<ledger::CastEnds>,
}

impl EncounterView {
    fn new(mut snapshot: EncounterSnapshot, encounter: &Encounter, boss_only_damage: bool) -> Self {
        if boss_only_damage && encounter.boss().is_some() {
            let seconds = encounter.boss_activity_ms(&snapshot, None).max(1_000) as f64 / 1_000.0;
            snapshot.total_dps = snapshot.total_boss_damage as f64 / seconds;
            let activity: std::collections::HashMap<u64, u64> = snapshot
                .players
                .iter()
                .map(|player| {
                    (
                        player.player.id,
                        encounter.boss_activity_ms(&snapshot, Some(player.player.id)),
                    )
                })
                .collect();
            for player in &mut snapshot.players {
                let seconds = activity
                    .get(&player.player.id)
                    .copied()
                    .unwrap_or_default()
                    .max(1_000) as f64
                    / 1_000.0;
                player.dps = player.boss_damage as f64 / seconds;
            }
        }
        let started_at_ms = snapshot.started_at_ms;
        let ledger::LedgerView {
            players: mut ledgers,
            enemy_skills,
            boss_effects,
            deaths,
            interrupts,
            local_casts,
        } = encounter.ledger(&snapshot);
        let mut rdps = encounter.rdps();
        Self {
            origin: snapshot.origin,
            status: snapshot.status,
            started_at_ms,
            duration_ms: snapshot.duration_ms,
            total_damage: snapshot.total_damage,
            total_boss_damage: snapshot.total_boss_damage,
            total_dps: snapshot.total_dps,
            boss_pace: snapshot.boss_pace,
            players: snapshot
                .players
                .into_iter()
                .map(|stats| {
                    let state = encounter.player_state(stats.player.id, started_at_ms);
                    let ledger = ledgers.remove(&stats.player.id).unwrap_or_default();
                    let rdps = rdps.remove(&stats.player.id).unwrap_or_default();
                    PlayerView {
                        stats,
                        deaths: state.deaths,
                        dead: state.dead_since_ms.is_some(),
                        dead_since_ms: state.dead_since_ms,
                        stagger: state.stagger,
                        combat_power: state.combat_power,
                        ledger,
                        rdps,
                    }
                })
                .collect(),
            enemy_skills,
            boss_effects,
            deaths,
            interrupts,
            local_casts,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
struct PlayerView {
    #[serde(flatten)]
    stats: PlayerSnapshot,
    deaths: u32,
    dead: bool,
    /// When the current death happened, on the clock of `duration_ms`.
    dead_since_ms: Option<u64>,
    /// What this player's hits took off the boss's stagger gauge.
    stagger: u64,
    combat_power: Option<u64>,
    #[serde(flatten)]
    ledger: ledger::PlayerLedger,
    #[serde(flatten)]
    rdps: rdps::PlayerRdps,
}

/// What the frontend receives: the encounter, the name its "you" row is matched by,
/// whether the fight is over, which is what stops the windows' clocks, and the boss it
/// is about, killed or not, or the training dummy in its place.
#[derive(Debug, Clone, Serialize)]
struct MeterUpdate {
    #[serde(flatten)]
    snapshot: EncounterView,
    local_player: Option<String>,
    ping_ms: Option<u64>,
    energy: Option<u32>,
    energy_bonus: Option<u32>,
    fps: Option<u64>,
    ended: bool,
    boss: Option<Boss>,
    cleared: bool,
    time_to_kill_ms: Option<u64>,
    enrage: Option<Enrage>,
    dummy: bool,
    /// The dummy run on screen: running, or the result of the one that ended.
    dummy_run: Option<dummy::RunView>,
    capture: Option<live::CaptureState>,
    map: Option<MapView>,
}

/// A boss fight on a loop: a pull, the kill, a short rest, the next pull.
#[derive(Debug, Default)]
struct DemoEncounter {
    tick: u64,
    pulls: u64,
    fight_tick: u64,
    boss_hp: u64,
    rest: u64,
    hits: [u32; 4],
    stagger_left: u32,
    // The tick the gauge broke or locked at.
    staggered_at: Option<u64>,
    locked_at: Option<u64>,
}

impl DemoEncounter {
    /// Plays one tick into `encounter` and returns the capture state to show with it.
    fn step(&mut self, encounter: &mut Encounter, now: u64) -> live::CaptureState {
        self.tick += 1;
        if self.tick == 1 {
            encounter.change_map(DEMO_MAP.0, Some(DEMO_MAP.1.to_owned()));
            for (player, combat_power) in demo_players().iter().zip(DEMO_COMBAT_POWER) {
                encounter.set_combat_power(player.id, Some(combat_power));
            }
        }
        if self.boss_hp == 0 {
            if self.rest > 0 {
                self.rest -= 1;
                return self.capture(now);
            }
            self.pulls += 1;
            self.boss_hp = DEMO_BOSS_HP;
            self.fight_tick = 0;
            self.stagger_left = DEMO_STAGGER_MAX;
            self.staggered_at = None;
            self.locked_at = None;
        }
        self.fight_tick += 1;
        let boss = Boss {
            id: DEMO_BOSS_ID + self.pulls,
            name: "Divine Auldor".to_owned(),
            hp: self.boss_hp,
            max_hp: DEMO_BOSS_HP,
            npc_code: DEMO_BOSS_CODE,
            dummy: false,
            stagger: Some(self.gauge()),
        };
        if self.fight_tick == 1 {
            encounter.combat(&boss, true, now);
        }
        let dying = demo_players()[DEMO_DYING_PLAYER].id;
        if self.fight_tick == DEMO_DEAD_TICKS.start {
            encounter.death(dying, now);
        } else if self.fight_tick == DEMO_DEAD_TICKS.end {
            encounter.revive(dying);
        }
        self.recover_gauge(encounter, boss.id);
        for event in self.next_events(now) {
            if event.evaded {
                if encounter.under_way(now) {
                    encounter.apply(event);
                }
                continue;
            }
            encounter.observe(now, Some(&boss));
            self.boss_hp = self.boss_hp.saturating_sub(event.damage);
            self.take_stagger(encounter, boss.id, &event);
            encounter.apply(event);
        }
        for (healer, amount) in self.next_heals() {
            let mend = ledger::Mend {
                healer: healer.id,
                target: healer.id,
                skill: Skill {
                    id: 0,
                    name: "Heal".to_owned(),
                },
                amount,
                critical: false,
                over_time: false,
            };
            encounter.heal(&healer, &mend, healer.name == DEMO_LOCAL_PLAYER, now);
        }
        encounter.health(boss.id, self.boss_hp, now);
        if self.boss_hp == 0 {
            self.rest = DEMO_REST_TICKS;
        }
        self.capture(now)
    }

    fn gauge(&self) -> StaggerGauge {
        StaggerGauge {
            left: self.stagger_left,
            max: DEMO_STAGGER_MAX,
            locked: self.locked_at.is_some(),
            broken: self.staggered_at.is_some(),
        }
    }

    // Staggered for a while, then the gauge comes back full and locked for a while.
    fn recover_gauge(&mut self, encounter: &mut Encounter, boss_id: u64) {
        let since = |at: Option<u64>| at.map(|at| self.fight_tick - at);
        if since(self.staggered_at).is_some_and(|ticks| ticks >= DEMO_STAGGERED_TICKS) {
            self.staggered_at = None;
            self.locked_at = Some(self.fight_tick);
            self.stagger_left = DEMO_STAGGER_MAX;
        } else if since(self.locked_at).is_some_and(|ticks| ticks >= DEMO_LOCKED_TICKS) {
            self.locked_at = None;
        } else {
            return;
        }
        encounter.stagger(boss_id, self.gauge(), 0, None);
    }

    fn take_stagger(&mut self, encounter: &mut Encounter, boss_id: u64, event: &CombatEvent) {
        if event.over_time || self.staggered_at.is_some() || self.locked_at.is_some() {
            return;
        }
        let drop = (5 * event.source.id).min(u64::from(self.stagger_left));
        self.stagger_left -= u32::try_from(drop).unwrap_or(self.stagger_left);
        if self.stagger_left == 0 {
            self.staggered_at = Some(self.fight_tick);
        }
        encounter.stagger(boss_id, self.gauge(), drop, Some(event.source.id));
    }

    fn next_events(&mut self, now: u64) -> Vec<CombatEvent> {
        let players = demo_players();
        let dead = DEMO_DEAD_TICKS.contains(&self.fight_tick);
        let up = |index: usize| !(dead && index == DEMO_DYING_PLAYER);
        let first = (self.tick as usize - 1) % players.len();
        let mut events = Vec::new();
        if up(first) {
            events.push(self.hit(now, first, self.tick));
        }
        let second = (first + 1) % players.len();
        if self.tick.is_multiple_of(3) && up(second) {
            events.push(self.hit(now, second, self.tick + 5));
        }
        if self.tick.is_multiple_of(5) && up(DEMO_DYING_PLAYER) {
            let [_, _, ranger, _] = players;
            events.push(CombatEvent {
                damage: 300 + (self.tick % 7) * 40,
                critical: false,
                position: None,
                over_time: true,
                ..demo_damage(now, ranger, demo_tick_skill(), self.tick)
            });
        }
        events
    }

    // The cleric heals all the time, the local player now and then.
    fn next_heals(&self) -> Vec<(Player, u64)> {
        let [local, _, _, cleric] = demo_players();
        let mut heals = Vec::new();
        if self.tick.is_multiple_of(4) {
            heals.push((cleric, 900 + (self.tick % 5) * 180));
        }
        if self.tick.is_multiple_of(25) {
            heals.push((local, 400));
        }
        heals
    }

    // Two hits per use, so a use is not the same count as a hit.
    fn hit(&mut self, now: u64, index: usize, tick: u64) -> CombatEvent {
        let players = demo_players();
        let skills = demo_skills();
        self.hits[index] += 1;
        let mut event = demo_damage(now, players[index].clone(), skills[index].clone(), tick);
        event.cast_id = Some((self.hits[index] / 2) % 256);
        if index == 1 && tick.is_multiple_of(3) {
            event.critical = true;
            event.guaranteed_critical = true;
        }
        demo_outcome(&mut event, u64::from(self.hits[index]));
        event
    }

    // Demo only: a few seconds of every pull are shown as having lost capture data.
    fn capture(&self, now: u64) -> live::CaptureState {
        let lossy = self.boss_hp > 0 && DEMO_LOSSY_TICKS.contains(&self.fight_tick);
        live::CaptureState {
            lossy,
            gaps: u64::from(lossy),
            gap_bytes: if lossy { 1_460 } else { 0 },
            resyncs: u64::from(lossy),
            discarded_bytes: if lossy { 212 } else { 0 },
            last_loss_ms: lossy.then_some(now),
        }
    }
}

fn demo_players() -> [Player; 4] {
    [
        Player {
            id: 1,
            name: DEMO_LOCAL_PLAYER.to_owned(),
            class_id: Some(15),
            class_name: "Sorcerer".to_owned(),
        },
        Player {
            id: 2,
            name: "Kael".to_owned(),
            class_id: Some(11),
            class_name: "Gladiator".to_owned(),
        },
        Player {
            id: 3,
            name: "Mira".to_owned(),
            class_id: Some(14),
            class_name: "Ranger".to_owned(),
        },
        Player {
            id: 4,
            name: "Rin".to_owned(),
            class_id: Some(17),
            class_name: "Cleric".to_owned(),
        },
    ]
}

fn demo_skills() -> [Skill; 4] {
    [
        Skill {
            id: 101,
            name: "Explosão Arcana".to_owned(),
        },
        Skill {
            id: 102,
            name: "Golpe Rápido".to_owned(),
        },
        Skill {
            id: 103,
            name: "Flecha Perfurante".to_owned(),
        },
        Skill {
            id: 104,
            name: "Julgamento".to_owned(),
        },
    ]
}

fn demo_tick_skill() -> Skill {
    Skill {
        id: 105,
        name: "Veneno".to_owned(),
    }
}

fn demo_damage(timestamp_ms: u64, source: Player, skill: Skill, tick: u64) -> CombatEvent {
    // Distinct per-player weights keep the demo ranking stable instead of reordering every tick.
    let weight = 6 - source.id.min(4);
    let critical = (tick * 7 + source.id) % 10 < 3;
    CombatEvent {
        timestamp_ms,
        source,
        skill,
        target_id: 9_000,
        target_kind: TargetKind::Boss,
        damage: (400 + (tick % 11) * 120) * weight * if critical { 2 } else { 1 },
        critical,
        position: match tick % 5 {
            0 | 1 => Some(HitPosition::Back),
            2 => Some(HitPosition::Front),
            _ => None,
        },
        guaranteed_critical: false,
        cast_id: None,
        over_time: false,
        perfect: false,
        double: false,
        parried: false,
        evaded: false,
        extra_hits: 0,
        extra_damage: 0,
    }
}

// How a direct hit of the demo landed, spread so that every column has something to show.
// By the player's own count of hits: each player hits on the same ticks of every round, so
// by the tick it would land all its hits one way.
fn demo_outcome(event: &mut CombatEvent, nth_hit: u64) {
    let roll = nth_hit * 7 + event.source.id * 3;
    if roll.is_multiple_of(29) {
        *event = CombatEvent {
            damage: 0,
            critical: false,
            position: None,
            guaranteed_critical: false,
            evaded: true,
            ..event.clone()
        };
        return;
    }
    event.perfect = roll.is_multiple_of(4);
    event.double = roll.is_multiple_of(9);
    event.parried = roll.is_multiple_of(13);
    if roll.is_multiple_of(6) {
        event.extra_hits = 2;
        event.extra_damage = event.damage / 3;
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| {
            duration.as_millis().try_into().unwrap_or(u64::MAX)
        })
}

#[tauri::command]
fn get_snapshot(state: tauri::State<'_, AppState>) -> Result<MeterUpdate, String> {
    logging::command_result(
        "get_snapshot",
        state
            .encounter
            .lock()
            .map(|encounter| state.update(&encounter))
            .map_err(|error| error.to_string()),
    )
}

#[tauri::command]
fn reset_meter(state: tauri::State<'_, AppState>) -> Result<MeterUpdate, String> {
    let snapshot = logging::command_result(
        "reset_meter",
        state
            .encounter
            .lock()
            .map_err(|error| error.to_string())
            .map(|mut encounter| {
                encounter.reset();
                state.update(&encounter)
            }),
    )?;
    let generation = state.generation.fetch_add(1, Ordering::Relaxed) + 1;
    log::info!("reset_meter: generation={generation}");
    Ok(snapshot)
}

#[tauri::command]
fn get_capture_diagnostics(state: tauri::State<'_, AppState>) -> Option<live::CaptureDiagnostics> {
    state.capture.as_ref().map(live::CaptureHealth::diagnostics)
}

#[tauri::command]
fn toggle_pause(state: tauri::State<'_, AppState>) -> bool {
    let paused = !state.paused.fetch_xor(true, Ordering::Relaxed);
    log::info!("toggle_pause: paused={paused}");
    paused
}

#[tauri::command]
fn set_fps_enabled(state: tauri::State<'_, AppState>, enabled: bool) {
    log::info!("set_fps_enabled: enabled={enabled}");
    state.fps.set_enabled(enabled);
}

#[tauri::command]
fn get_status(state: tauri::State<'_, AppState>) -> PlayerStatus {
    state
        .status
        .lock()
        .map_or_else(|_| PlayerStatus::default(), |status| *status)
}

fn with_encounter<T>(
    state: &AppState,
    command: &str,
    run: impl FnOnce(&mut Encounter) -> Result<T, String>,
) -> Result<T, String> {
    logging::command_result(
        command,
        state
            .encounter
            .lock()
            .map_err(|error| error.to_string())
            .and_then(|mut encounter| run(&mut encounter)),
    )
}

#[tauri::command]
fn get_dummy_settings(state: tauri::State<'_, AppState>) -> Result<dummy::Settings, String> {
    with_encounter(&state, "get_dummy_settings", |encounter| {
        Ok(encounter.runs().settings().clone())
    })
}

/// The best and the last run of the local character at the chosen length.
#[tauri::command]
fn get_dummy_records(state: tauri::State<'_, AppState>) -> Result<dummy::Records, String> {
    with_encounter(&state, "get_dummy_records", |encounter| {
        Ok(encounter.runs().records())
    })
}

#[tauri::command]
fn set_dummy_auto(
    app: AppHandle,
    state: tauri::State<'_, AppState>,
    enabled: bool,
) -> Result<dummy::Settings, String> {
    log::info!("set_dummy_auto: enabled={enabled}");
    let (settings, cancelled) = with_encounter(&state, "set_dummy_auto", |encounter| {
        let cancelled = encounter
            .set_dummy_auto(enabled)
            .then(|| state.update(encounter));
        Ok((encounter.runs().settings().clone(), cancelled))
    })?;
    if let Some(update) = cancelled {
        logging::warn_on_error("set_dummy_auto: emit", app.emit("encounter-update", update));
    }
    Ok(settings)
}

/// `seconds` is 60, 120, 180 or 300, or null for a run without a time limit. A run under
/// way keeps the length it started with.
#[tauri::command]
fn set_dummy_run_length(
    state: tauri::State<'_, AppState>,
    seconds: Option<u32>,
) -> Result<dummy::Settings, String> {
    log::info!("set_dummy_run_length: seconds={seconds:?}");
    with_encounter(&state, "set_dummy_run_length", |encounter| {
        encounter.runs_mut().set_length(seconds)?;
        Ok(encounter.runs().settings().clone())
    })
}

/// The label of the runs that start from now on.
#[tauri::command]
fn set_dummy_label(
    state: tauri::State<'_, AppState>,
    label: String,
) -> Result<dummy::Settings, String> {
    with_encounter(&state, "set_dummy_label", |encounter| {
        encounter.runs_mut().set_label(&label);
        Ok(encounter.runs().settings().clone())
    })
}

fn meter_window(app: &AppHandle) -> Result<WebviewWindow, String> {
    app.get_webview_window(METER_WINDOW)
        .ok_or_else(|| "meter window is not available".to_owned())
}

#[tauri::command]
fn set_clickthrough(app: AppHandle, set: bool) -> Result<(), String> {
    log::info!("set_clickthrough: set={set}");
    logging::command_result(
        "set_clickthrough",
        meter_window(&app).and_then(|window| {
            window
                .set_ignore_cursor_events(set)
                .map_err(|error| error.to_string())
        }),
    )
}

#[tauri::command]
fn enable_aot(app: AppHandle) -> Result<(), String> {
    set_always_on_top(&app, true)
}

#[tauri::command]
fn disable_aot(app: AppHandle) -> Result<(), String> {
    set_always_on_top(&app, false)
}

fn set_always_on_top(app: &AppHandle, enabled: bool) -> Result<(), String> {
    log::info!("set_always_on_top: enabled={enabled}");
    logging::command_result(
        "set_always_on_top",
        meter_window(app).and_then(|window| {
            window
                .set_always_on_top(enabled)
                .map_err(|error| error.to_string())
        }),
    )
}

fn logs_window(app: &AppHandle) -> Result<WebviewWindow, String> {
    app.get_webview_window(LOGS_WINDOW)
        .ok_or_else(|| "logs window is not available".to_owned())
}

fn meter_size(app: &AppHandle) -> Option<LogicalSize<f64>> {
    app.config()
        .app
        .windows
        .iter()
        .find(|config| config.label == METER_WINDOW)
        .map(|config| LogicalSize::new(config.width, config.height))
}

// The logs window owns navigation: it listens for this event, routes and shows itself.
#[tauri::command]
fn open_url(app: AppHandle, url: String) -> Result<(), String> {
    log::info!("open_url: url={url}");
    logging::command_result("open_url", redirect_logs_window(&app, &url))
}

fn redirect_logs_window(app: &AppHandle, url: &str) -> Result<(), String> {
    logs_window(app).and_then(|logs| {
        logs.emit("redirect-url", url)
            .map_err(|error| error.to_string())
    })
}

#[tauri::command]
fn toggle_logs_window(app: AppHandle) -> Result<(), String> {
    logging::command_result(
        "toggle_logs_window",
        logs_window(&app).and_then(|logs| {
            let visible = logs.is_visible().unwrap_or(false);
            log::info!("toggle_logs_window: visible={visible}");
            if visible {
                logs.hide().map_err(|error| error.to_string())
            } else {
                logs.emit("redirect-url", "logs")
                    .map_err(|error| error.to_string())
            }
        }),
    )
}

#[tauri::command]
fn toggle_meter_window(app: AppHandle) {
    let Ok(window) = meter_window(&app) else {
        return;
    };
    let visible = window.is_visible().unwrap_or(false);
    log::info!("toggle_meter_window: visible={visible}");
    // Bound to a global shortcut pressed in game, so it skips the tray path's
    // forced focus and clickthrough reset.
    let result = if visible {
        window.hide()
    } else {
        window.show()
    };
    logging::warn_on_error("toggle_meter_window", result);
}

#[tauri::command]
fn set_meter_mode(app: AppHandle, mini: bool) -> Result<(), String> {
    log::info!("set_meter_mode: mini={mini}");
    let result = apply_meter_mode(&app, mini);
    if let Ok(window) = meter_window(&app) {
        logging::log_window(&window);
    }
    logging::command_result("set_meter_mode", result)
}

fn apply_meter_mode(app: &AppHandle, mini: bool) -> Result<(), String> {
    let window = meter_window(app)?;
    let mut url = window.url().map_err(|error| error.to_string())?;
    url.set_path(if mini { "/mini" } else { "/live" });
    window.navigate(url).map_err(|error| error.to_string())?;

    let size = if mini {
        Some(LogicalSize::new(MINI_METER_SIZE.0, MINI_METER_SIZE.1))
    } else {
        meter_size(app)
    };
    if let Some(size) = size {
        window.set_size(size).map_err(|error| error.to_string())?;
    }
    Ok(())
}

// The overlay's "Clickthrough" action has no in-window way back, so restoring
// from the tray must always make the window interactive again.
fn restore_meter(app: &AppHandle) {
    let Ok(window) = meter_window(app) else {
        return;
    };
    logging::warn_on_error(
        "restore_meter: set_ignore_cursor_events",
        window.set_ignore_cursor_events(false),
    );
    logging::warn_on_error(
        "restore_meter: emit",
        app.emit("clickthrough-changed", false),
    );
    logging::warn_on_error("restore_meter: show", window.show());
    logging::warn_on_error("restore_meter: unminimize", window.unminimize());
    logging::warn_on_error("restore_meter: set_focus", window.set_focus());
}

fn toggle_meter(app: &AppHandle) {
    let Ok(window) = meter_window(app) else {
        return;
    };
    let visible = window.is_visible().unwrap_or(false);
    log::info!("toggle_meter: visible={visible}");
    if visible {
        logging::warn_on_error("toggle_meter: hide", window.hide());
    } else {
        restore_meter(app);
    }
}

fn reset_meter_window(app: &AppHandle) {
    let Ok(window) = meter_window(app) else {
        return;
    };
    if let Some(size) = meter_size(app) {
        logging::warn_on_error("reset_meter_window: set_size", window.set_size(size));
    }
    logging::warn_on_error(
        "reset_meter_window: set_position",
        window.set_position(LogicalPosition::new(100.0, 100.0)),
    );
    restore_meter(app);
    logging::log_window(&window);
}

fn build_tray(
    app: &tauri::App,
    mode: &live::Mode,
    record: Arc<AtomicBool>,
    show_others: Arc<AtomicBool>,
) -> tauri::Result<()> {
    let status = MenuItem::with_id(app, "mode", mode.label(), false, None::<&str>)?;
    let record_item = CheckMenuItem::with_id(
        app,
        "record-capture",
        "Record Capture",
        *mode == live::Mode::Live,
        false,
        None::<&str>,
    )?;
    let others_item = CheckMenuItem::with_id(
        app,
        "show-others",
        "Show Other Players",
        true,
        false,
        None::<&str>,
    )?;
    let toggle = MenuItem::with_id(app, "toggle-meter", "Show/Hide Meter", true, None::<&str>)?;
    let settings = MenuItem::with_id(app, "open-settings", "Settings", true, None::<&str>)?;
    let reset = MenuItem::with_id(app, "reset-window", "Reset Window", true, None::<&str>)?;
    let open_logs = MenuItem::with_id(app, "open-log-dir", "Open Log Folder", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(
        app,
        &[
            &status,
            &record_item,
            &others_item,
            &toggle,
            &settings,
            &reset,
            &open_logs,
            &quit,
        ],
    )?;

    let mut tray = TrayIconBuilder::with_id("neha-meter")
        .tooltip("Neha Meter")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(move |app, event| {
            log::info!("tray menu: {}", event.id().as_ref());
            match event.id().as_ref() {
                "record-capture" => {
                    let recording = !record.fetch_xor(true, Ordering::Relaxed);
                    log::info!("record capture: {recording}");
                    // The capture thread also clears the flag on write errors, so the
                    // check mark is set from the flag instead of trusting the native toggle.
                    logging::warn_on_error(
                        "record capture: set_checked",
                        record_item.set_checked(recording),
                    );
                }
                "show-others" => {
                    let shown = !show_others.fetch_xor(true, Ordering::Relaxed);
                    log::info!("show other players: {shown}");
                    logging::warn_on_error(
                        "show other players: set_checked",
                        others_item.set_checked(shown),
                    );
                }
                "toggle-meter" => toggle_meter(app),
                "open-settings" => {
                    // Reachable here too, so settings do not depend on the overlay's own menu.
                    let _ = logging::command_result(
                        "open settings",
                        redirect_logs_window(app, "settings"),
                    );
                }
                "reset-window" => reset_meter_window(app),
                "open-log-dir" => logging::open_log_dir(app),
                "quit" => app.exit(0),
                _ => {}
            }
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                log::info!("tray icon: left click");
                restore_meter(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

fn start_demo(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut demo = DemoEncounter::default();
        let mut generation = 0;
        let mut emit_failing = false;
        let mut lock_poisoned = false;
        let mut interval = tokio::time::interval(Duration::from_millis(DEMO_TICK_MS));
        log::info!("demo feed started: one tick every {DEMO_TICK_MS} ms");

        loop {
            interval.tick().await;
            let state = app.state::<AppState>();
            let current_generation = state.generation.load(Ordering::Relaxed);
            if current_generation != generation {
                generation = current_generation;
                demo = DemoEncounter::default();
            }
            if state.paused.load(Ordering::Relaxed) {
                continue;
            }

            let snapshot = {
                let Ok(mut encounter) = state.encounter.lock() else {
                    if !lock_poisoned {
                        log::error!("demo feed: meter lock is poisoned, feed stopped");
                    }
                    lock_poisoned = true;
                    continue;
                };
                let capture = demo.step(&mut encounter, now_ms());
                MeterUpdate {
                    capture: Some(capture),
                    ..state.update(&encounter)
                }
            };
            let emitted = app.emit("encounter-update", snapshot);
            // Emit failures repeat every tick, so only the transitions are logged.
            match (&emitted, emit_failing) {
                (Err(error), false) => log::warn!("demo feed: emit failed: {error}"),
                (Ok(()), true) => log::info!("demo feed: emit recovered"),
                _ => {}
            }
            emit_failing = emitted.is_err();
            if demo.tick.is_multiple_of(DEMO_HEARTBEAT_TICKS) {
                log::debug!("demo feed: tick={} generation={generation}", demo.tick);
            }
        }
    });
}

fn start_feed(app: AppHandle, incoming: mpsc::Receiver<combat::FeedMessage>) {
    let spawned = thread::Builder::new()
        .name("neha-feed".to_owned())
        .spawn(move || {
            let mut emit_failing = false;
            log::info!("combat feed started");
            let pace = Pace {
                min_interval: FEED_MIN_INTERVAL,
                heartbeat: FEED_HEARTBEAT,
            };
            let applied = run_feed(&app.state::<AppState>(), &incoming, pace, |update| {
                let emitted = app.emit("encounter-update", update);
                match (&emitted, emit_failing) {
                    (Err(error), false) => log::warn!("combat feed: emit failed: {error}"),
                    (Ok(()), true) => log::info!("combat feed: emit recovered"),
                    _ => {}
                }
                emit_failing = emitted.is_err();
            });
            log::info!("combat feed: capture ended, events applied={applied}");
        });
    if let Err(error) = spawned {
        log::error!("combat feed: thread did not start: {error}");
    }
}

#[derive(Debug, Clone, Copy)]
struct Pace {
    /// Bursts of hits are folded into one snapshot per interval.
    min_interval: Duration,
    /// A running encounter is shown again this often while no hit comes.
    heartbeat: Duration,
}

/// Applies what the capture decodes, in the order it was decoded, until the capture goes
/// away, handing `emit` every state the windows should show. Returns how many hits were
/// counted.
fn run_feed(
    state: &AppState,
    incoming: &mpsc::Receiver<combat::FeedMessage>,
    pace: Pace,
    mut emit: impl FnMut(MeterUpdate),
) -> u64 {
    let mut applied: u64 = 0;
    let mut quiet_at: Option<Instant> = None;
    let mut run_at: Option<Instant> = None;
    let mut beat_at: Option<Instant> = None;
    loop {
        let wake = [quiet_at, run_at, beat_at].into_iter().flatten().min();
        let received = match wake {
            Some(wake) => incoming.recv_timeout(wake.saturating_duration_since(Instant::now())),
            None => incoming
                .recv()
                .map_err(|_| mpsc::RecvTimeoutError::Disconnected),
        };
        let first = match received {
            Ok(first) => first,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                let now = Instant::now();
                let due = |at: &mut Option<Instant>| {
                    let due = at.is_some_and(|at| at <= now);
                    if due {
                        *at = None;
                    }
                    due
                };
                if due(&mut run_at)
                    && let Some(update) = expire_run(state)
                {
                    emit(update);
                }
                if due(&mut quiet_at)
                    && let Some(update) = end_encounter(state)
                {
                    emit(update);
                }
                if due(&mut beat_at)
                    && let Some(update) = beat(state)
                {
                    emit(update);
                    beat_at = Some(now + pace.heartbeat);
                }
                continue;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        };

        // Hits dropped by a pause still show the fight is going on, so they are observed
        // either way and only the counting is skipped.
        let paused = state.paused.load(Ordering::Relaxed);
        let mut updates = Vec::new();
        {
            let Ok(mut encounter) = state.encounter.lock() else {
                log::error!("combat feed: meter lock is poisoned, feed stopped");
                return applied;
            };
            let mut hit_seen = false;
            let mut changed = false;
            for message in std::iter::once(first).chain(incoming.try_iter()) {
                let seen = apply_message(state, &mut encounter, message, paused, &mut updates);
                hit_seen |= seen.hit;
                changed |= seen.changed;
                applied += seen.applied;
            }
            if hit_seen || (changed && encounter.cleared()) {
                quiet_at = Some(Instant::now() + encounter.idle_window());
            }
            if (hit_seen || changed) && !paused {
                updates.push(state.update(&encounter));
            }
            // The run's deadline is on the capture's clock, which the newest message is
            // taken to have just told.
            run_at = encounter.run_due_in().map(|due| Instant::now() + due);
            beat_at = encounter.ticking().then(|| Instant::now() + pace.heartbeat);
        }
        if updates.is_empty() {
            continue;
        }
        for update in updates {
            emit(update);
        }
        thread::sleep(pace.min_interval);
    }
    // No hit can follow a capture that is gone, so a running encounter ends now. A finished
    // result stays available to read and save; only its own quiet timer clears it.
    let running = state
        .encounter
        .lock()
        .is_ok_and(|encounter| !encounter.ended());
    if running && let Some(update) = end_encounter(state) {
        emit(update);
    }
    applied
}

#[derive(Debug, Default)]
struct Applied {
    /// Something showed the fight is going on.
    hit: bool,
    /// What the windows show changed.
    changed: bool,
    applied: u64,
}

/// Applies one message of the capture to the encounter. `updates` gets the states the
/// windows must see before the message's own, such as the cleared meter of a new fight.
fn apply_message(
    state: &AppState,
    encounter: &mut Encounter,
    message: combat::FeedMessage,
    paused: bool,
    updates: &mut Vec<MeterUpdate>,
) -> Applied {
    let mut seen = Applied::default();
    if let Some(timestamp_ms) = message.timestamp_ms() {
        seen.changed |= advance_run(state, encounter, timestamp_ms, updates);
    }
    match message {
        combat::FeedMessage::Hits(hits) => {
            for hit in hits {
                seen.changed |= advance_run(state, encounter, hit.timestamp_ms, updates);
                let counted = hit.event.is_some() && !paused;
                match encounter.observe_hit(&hit, counted) {
                    Observed::Held | Observed::LeftOut => continue,
                    // It is shown and leaves the clock that ends a quiet encounter alone.
                    Observed::Avoided => {
                        if let Some(event) = hit.event.filter(|_| !paused) {
                            encounter.apply(event);
                            seen.changed = true;
                        }
                        continue;
                    }
                    // The windows restart their clocks on the idle-to-active
                    // change, so they are shown the cleared meter before the
                    // first new hit.
                    Observed::Fresh => updates.push(state.update(encounter)),
                    Observed::Running => {}
                }
                seen.hit = true;
                if let Some(event) = hit.event
                    && !paused
                {
                    encounter.apply_boosted(event, &hit.boosts);
                    seen.applied += 1;
                }
            }
        }
        combat::FeedMessage::BossHealth {
            timestamp_ms,
            id,
            hp,
        } => seen.changed |= encounter.health(id, hp, timestamp_ms),
        combat::FeedMessage::BossDespawn {
            timestamp_ms,
            id,
            died,
        } => seen.changed |= encounter.despawn(id, died, timestamp_ms),
        combat::FeedMessage::Heal {
            timestamp_ms,
            player,
            own,
            mend,
            ..
        } => {
            if !paused {
                seen.changed |= encounter.heal(&player, &mend, own, timestamp_ms);
            }
        }
        combat::FeedMessage::Taken(taken) => {
            if !paused {
                seen.changed |= encounter.taken(&taken);
            }
        }
        combat::FeedMessage::Absorbed(absorbed) => {
            if !paused {
                seen.changed |= encounter.absorbed(&absorbed);
            }
        }
        combat::FeedMessage::Effect(effect) => seen.changed |= encounter.effect(&effect),
        combat::FeedMessage::CastEnd(cast) => {
            if !paused {
                seen.changed |= encounter.cast_end(&cast);
            }
        }
        combat::FeedMessage::EffectEnd {
            timestamp_ms,
            target,
            slot,
        } => seen.changed |= encounter.effect_end(target, slot, timestamp_ms),
        combat::FeedMessage::BossCombat {
            timestamp_ms,
            boss,
            in_combat,
        } => match encounter.combat(&boss, in_combat, timestamp_ms) {
            Some(Observed::Fresh) => {
                updates.push(state.update(encounter));
                seen.hit = true;
            }
            Some(_) => {
                seen.changed = true;
                seen.hit |= in_combat;
            }
            None => {}
        },
        combat::FeedMessage::Map { id, .. } => {
            let name = neha_catalog::map(id).map(|map| map.name.to_owned());
            encounter.change_map(id, name);
            seen.changed = true;
        }
        combat::FeedMessage::Death { timestamp_ms, id } => {
            seen.changed |= encounter.death(id, timestamp_ms);
        }
        combat::FeedMessage::Revive { id, .. } => seen.changed |= encounter.revive(id),
        combat::FeedMessage::Wipe { .. } => seen.changed |= encounter.wipe(),
        combat::FeedMessage::CombatPower { id, combat_power } => {
            seen.changed |= encounter.set_combat_power(id, combat_power);
        }
        combat::FeedMessage::Stagger {
            id,
            gauge,
            drop,
            by,
            ..
        } => seen.changed |= encounter.stagger(id, gauge, drop, by),
        combat::FeedMessage::OutsideBuff { on, .. } => {
            encounter.runs_mut().set_outside_buffed(on);
            seen.changed = encounter.runs().running();
        }
        combat::FeedMessage::Latency { ping_ms, .. } => {
            if let Ok(mut status) = state.status.lock()
                && status.ping_ms != Some(ping_ms)
            {
                status.ping_ms = Some(ping_ms);
                seen.changed = true;
            }
        }
        combat::FeedMessage::Energy {
            energy,
            energy_bonus,
            ..
        } => {
            if let Ok(mut status) = state.status.lock()
                && (status.energy != Some(energy) || status.energy_bonus != Some(energy_bonus))
            {
                status.energy = Some(energy);
                status.energy_bonus = Some(energy_bonus);
                seen.changed = true;
            }
        }
        combat::FeedMessage::LocalPlayer(name) => {
            encounter.runs_mut().set_character(name.clone());
            if let Ok(mut local_player) = state.local_player.lock() {
                *local_player = Some(name);
            }
        }
    }
    seen
}

/// Moves the dummy run's clock. A run that ended is shown as it ended, before what
/// follows makes something else of the meter.
fn advance_run(
    state: &AppState,
    encounter: &mut Encounter,
    timestamp_ms: u64,
    updates: &mut Vec<MeterUpdate>,
) -> bool {
    let ended = encounter.advance(timestamp_ms);
    if ended {
        updates.push(state.update(encounter));
    }
    ended
}

fn expire_run(state: &AppState) -> Option<MeterUpdate> {
    let mut encounter = state.encounter.lock().ok()?;
    encounter.expire_run().then(|| state.update(&encounter))
}

/// The encounter as the clock made it since its last hit, when its rates move with it.
fn beat(state: &AppState) -> Option<MeterUpdate> {
    let encounter = state.encounter.lock().ok()?;
    (encounter.ticking() && !state.paused.load(Ordering::Relaxed)).then(|| state.update(&encounter))
}

fn end_encounter(state: &AppState) -> Option<MeterUpdate> {
    let mut encounter = state.encounter.lock().ok()?;
    encounter.end().then(|| state.update(&encounter))
}

/// Opens the database of the saved fights and has the fights of `state` saved in it.
fn open_fights(
    app: &AppHandle,
    state: &mut AppState,
    path: &std::path::Path,
) -> Option<Arc<fights::Store>> {
    let store = match fights::Store::open(path) {
        Ok(store) => Arc::new(store),
        Err(error) => {
            log::error!("fights: {} is not usable: {error}", path.display());
            return None;
        }
    };
    log::info!("fights: kept in {}", path.display());
    let handle = app.clone();
    match fights::Keeper::start(store.clone(), move |saved| logs::announce(&handle, saved)) {
        Ok(keeper) => state.keep_fights(keeper),
        Err(error) => log::error!("fights: nothing is saved, no thread to save on: {error}"),
    }
    Some(store)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    logging::install_panic_hook();
    tauri::Builder::default()
        .plugin(logging::plugin())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            logging::log_startup(app);
            let record = Arc::new(AtomicBool::new(false));
            let show_others = Arc::new(AtomicBool::new(false));
            // The capture thread may decode events before the meter state exists, so
            // they wait in the channel until the feed thread starts.
            let (events, incoming) = mpsc::channel();
            let capture = live::CaptureHealth::default();
            let mode = live::start(
                app.path().app_log_dir()?,
                record.clone(),
                show_others.clone(),
                events,
                capture.clone(),
            );
            let origin = match &mode {
                live::Mode::Live => {
                    log::info!("data source: live capture");
                    EncounterOrigin::Live
                }
                live::Mode::Replay(path) => {
                    log::info!("data source: trace replay from {}", path.display());
                    EncounterOrigin::Replay
                }
                live::Mode::Demo(reason) => {
                    log::info!("data source: demo ({reason})");
                    EncounterOrigin::Demo
                }
            };
            let capture = (origin != EncounterOrigin::Demo).then_some(capture);
            let mut state = AppState::new(origin, capture);
            let mut logs = logs::Logs::default();
            match app.path().app_data_dir() {
                Ok(dir) => {
                    if let Ok(mut encounter) = state.encounter.lock() {
                        encounter.runs_mut().open(dir.join(DUMMY_RUNS_FILE));
                    }
                    logs.store = open_fights(app.handle(), &mut state, &dir.join(FIGHTS_FILE));
                    logs.dir = Some(dir);
                }
                Err(error) => log::warn!(
                    "no data directory, dummy runs are kept until the app closes and fights are not saved: {error}"
                ),
            }
            app.manage(state);
            app.manage(logs);
            listen_to_windows(app.handle());
            build_tray(app, &mode, record, show_others)?;
            if matches!(mode, live::Mode::Demo(_)) {
                start_demo(app.handle().clone());
            } else {
                start_feed(app.handle().clone(), incoming);
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_snapshot,
            get_capture_diagnostics,
            reset_meter,
            toggle_pause,
            set_fps_enabled,
            get_status,
            get_dummy_settings,
            get_dummy_records,
            set_dummy_auto,
            set_dummy_run_length,
            set_dummy_label,
            logs::load_encounters_preview,
            logs::load_encounter,
            logs::toggle_encounter_favorite,
            logs::delete_encounter,
            logs::delete_encounters,
            logs::delete_all_encounters,
            logs::delete_all_uncleared_encounters,
            logs::delete_encounters_below_min_duration,
            logs::delete_encounters_before,
            logs::get_db_info,
            logs::open_db_path,
            logs::optimize_database,
            set_clickthrough,
            enable_aot,
            disable_aot,
            open_url,
            toggle_logs_window,
            toggle_meter_window,
            set_meter_mode
        ])
        .on_window_event(|window, event| match event {
            WindowEvent::CloseRequested { api, .. } => {
                log::info!("window {}: close requested", window.label());
                if window.label() == LOGS_WINDOW {
                    api.prevent_close();
                    logging::warn_on_error("logs window: hide", window.hide());
                } else {
                    window.app_handle().exit(0);
                }
            }
            WindowEvent::Focused(focused) => {
                log::debug!("window {}: focused={focused}", window.label());
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                log::info!("window {}: scale factor={scale_factor}", window.label());
            }
            WindowEvent::Destroyed => log::info!("window {}: destroyed", window.label()),
            _ => {}
        })
        .run(tauri::generate_context!())
        .expect("error while running neha-meter");
}

#[cfg(test)]
mod tests {
    use encounter::{Hit, Timing};
    use neha_core::MeterStatus;
    use neha_protocol::{CombatRecord, DamageRecord, HealthRecord, IdentityRecord, SpawnRecord};

    use super::*;

    const NEVER: Duration = Duration::from_secs(3_600);
    const SOON: Duration = Duration::from_millis(30);
    const UNPACED: Pace = Pace {
        min_interval: Duration::ZERO,
        heartbeat: NEVER,
    };
    const AULDOR: u64 = 17_953;

    fn timing(quiet: Duration, wipe: Duration) -> Timing {
        Timing {
            quiet,
            wipe,
            result_hold: Duration::from_secs(60),
        }
    }

    fn state(origin: EncounterOrigin, quiet: Duration) -> AppState {
        AppState::with_timing(origin, timing(quiet, quiet))
    }

    fn boss(id: u64) -> Boss {
        Boss {
            id,
            name: "Divine Auldor".to_owned(),
            hp: 1_000,
            max_hp: 1_000,
            npc_code: 2_320_218,
            dummy: false,
            stagger: None,
        }
    }

    fn event(timestamp_ms: u64, damage: u64) -> CombatEvent {
        let [player, ..] = demo_players();
        let [skill, ..] = demo_skills();
        CombatEvent {
            damage,
            target_kind: TargetKind::Normal,
            ..demo_damage(timestamp_ms, player, skill, 1)
        }
    }

    fn hit(timestamp_ms: u64, damage: u64) -> combat::FeedMessage {
        combat::FeedMessage::Hits(vec![Hit {
            boosts: Vec::new(),
            timestamp_ms,
            boss: None,
            own: true,
            event: Some(event(timestamp_ms, damage)),
        }])
    }

    fn boss_hit(timestamp_ms: u64, damage: u64, id: u64) -> combat::FeedMessage {
        combat::FeedMessage::Hits(vec![Hit {
            boosts: Vec::new(),
            timestamp_ms,
            boss: Some(boss(id)),
            own: true,
            event: Some(CombatEvent {
                target_id: id,
                target_kind: TargetKind::Boss,
                ..event(timestamp_ms, damage)
            }),
        }])
    }

    fn boss_health(timestamp_ms: u64, hp: u64) -> combat::FeedMessage {
        combat::FeedMessage::BossHealth {
            timestamp_ms,
            id: AULDOR,
            hp,
        }
    }

    /// A hit of the local player on a common target, landed the way `change` says.
    fn landed(timestamp_ms: u64, change: impl FnOnce(&mut CombatEvent)) -> Hit {
        let mut event = event(timestamp_ms, 400);
        change(&mut event);
        Hit {
            boosts: Vec::new(),
            timestamp_ms,
            boss: None,
            own: true,
            event: Some(event),
        }
    }

    fn avoided_hit(timestamp_ms: u64) -> combat::FeedMessage {
        combat::FeedMessage::Hits(vec![landed(timestamp_ms, |event| {
            event.evaded = true;
            event.damage = 0;
        })])
    }

    fn heal(timestamp_ms: u64, player: usize, amount: u64) -> combat::FeedMessage {
        combat::FeedMessage::Heal {
            timestamp_ms,
            player: demo_players()[player].clone(),
            amount,
            own: player == 0,
            mend: ledger::Mend {
                healer: demo_players()[player].id,
                target: demo_players()[0].id,
                skill: demo_skills()[0].clone(),
                amount,
                critical: false,
                over_time: false,
            },
        }
    }

    /// (status, total damage, ended) of each update, in the order the windows get them.
    fn feed(
        state: &AppState,
        send: impl FnOnce(mpsc::Sender<combat::FeedMessage>, mpsc::Receiver<bool>) + Send,
    ) -> Vec<(MeterStatus, u64, bool)> {
        let (sender, incoming) = mpsc::channel();
        let (ended, seen_ended) = mpsc::channel();
        let mut updates = Vec::new();
        thread::scope(|scope| {
            scope.spawn(move || send(sender, seen_ended));
            run_feed(state, &incoming, UNPACED, |update| {
                let _ = ended.send(update.ended);
                updates.push((
                    update.snapshot.status,
                    update.snapshot.total_damage,
                    update.ended,
                ));
            });
        });
        updates
    }

    /// Every update a burst of messages produces once the capture is gone.
    fn burst(state: &AppState, messages: Vec<combat::FeedMessage>) -> Vec<MeterUpdate> {
        let (sender, incoming) = mpsc::channel();
        for message in messages {
            sender.send(message).unwrap();
        }
        drop(sender);
        let mut updates = Vec::new();
        run_feed(state, &incoming, UNPACED, |update| updates.push(update));
        updates
    }

    const PATIENCE: Duration = Duration::from_secs(10);

    fn wait_for_end(seen_ended: &mpsc::Receiver<bool>) {
        while !seen_ended
            .recv_timeout(PATIENCE)
            .expect("the feed ended the encounter")
        {}
    }

    #[test]
    fn quiet_spell_ends_the_encounter_and_the_next_hit_starts_another() {
        let state = state(EncounterOrigin::Live, SOON);
        let updates = feed(&state, |sender, seen_ended| {
            sender.send(hit(1_000, 100)).unwrap();
            wait_for_end(&seen_ended);
            sender.send(hit(2_000, 7)).unwrap();
            wait_for_end(&seen_ended);
        });

        assert_eq!(
            updates,
            [
                (MeterStatus::Active, 100, false),
                (MeterStatus::Active, 100, true),
                (MeterStatus::Idle, 0, false),
                (MeterStatus::Active, 7, false),
                (MeterStatus::Active, 7, true),
            ]
        );
    }

    #[test]
    fn capture_that_goes_away_ends_the_encounter_without_waiting() {
        let state = state(EncounterOrigin::Replay, NEVER);
        let updates = feed(&state, |sender, _| {
            sender.send(hit(1_000, 100)).unwrap();
        });

        assert_eq!(
            updates,
            [
                (MeterStatus::Active, 100, false),
                (MeterStatus::Active, 100, true)
            ]
        );
    }

    #[test]
    fn timestamps_split_encounters_that_arrive_in_one_burst() {
        let state = state(EncounterOrigin::Replay, NEVER);
        let updates = burst(
            &state,
            vec![
                hit(1_000, 100),
                hit(1_000 + 3_600_000, 7),
                hit(1_500 + 3_600_000, 8),
            ],
        );

        let seen: Vec<_> = updates
            .iter()
            .map(|update| (update.snapshot.total_damage, update.ended))
            .collect();
        assert_eq!(seen, [(0, false), (15, false), (15, true)]);
        assert_eq!(updates[2].snapshot.duration_ms, 500);
    }

    #[test]
    fn paused_meter_counts_nothing_and_has_nothing_to_end() {
        let state = state(EncounterOrigin::Live, NEVER);
        state.paused.store(true, Ordering::Relaxed);
        let (sender, incoming) = mpsc::channel();
        sender.send(hit(1_000, 100)).unwrap();
        drop(sender);

        let mut updates = Vec::new();
        let applied = run_feed(&state, &incoming, UNPACED, |update| updates.push(update));

        assert_eq!(applied, 0);
        assert!(updates.is_empty());
    }

    #[test]
    fn manual_reset_reopens_an_ended_encounter() {
        let state = state(EncounterOrigin::Live, NEVER);
        burst(&state, vec![hit(1_000, 100)]);
        assert!(state.encounter.lock().unwrap().ended());

        state.encounter.lock().unwrap().reset();
        let update = state.update(&state.encounter.lock().unwrap());
        assert_eq!(update.snapshot.status, MeterStatus::Idle);
        assert!(!update.ended);
    }

    #[test]
    fn boss_death_closes_the_fight_as_a_clear_and_a_new_boss_reopens_it() {
        let state = state(EncounterOrigin::Replay, NEVER);
        let updates = burst(
            &state,
            vec![
                hit(1_000, 50),
                boss_hit(2_000, 100, AULDOR),
                boss_health(2_000, 0),
                hit(2_500, 7),
                boss_hit(3_000, 9, AULDOR + 1),
            ],
        );

        let seen: Vec<_> = updates
            .iter()
            .map(|update| {
                (
                    update.snapshot.total_damage,
                    update.boss.as_ref().map(|boss| (boss.id, boss.hp)),
                    update.ended,
                    update.cleared,
                )
            })
            .collect();
        assert_eq!(
            seen,
            [
                (0, Some((AULDOR, 1_000)), false, false),
                (0, Some((AULDOR + 1, 1_000)), false, false),
                (9, Some((AULDOR + 1, 1_000)), false, false),
                (9, Some((AULDOR + 1, 1_000)), true, false),
            ]
        );
    }

    #[test]
    fn live_kill_result_clears_after_quiet_timeout() {
        let state = state(EncounterOrigin::Live, SOON);
        let (sender, incoming) = mpsc::channel();
        let (shown, seen_shown) = mpsc::channel();
        let updates = thread::scope(|scope| {
            scope.spawn(move || {
                sender.send(boss_hit(1_000, 100, AULDOR)).unwrap();
                sender.send(boss_health(1_000, 0)).unwrap();
                while let Ok(status) = seen_shown.recv_timeout(Duration::from_millis(500)) {
                    if status == MeterStatus::Idle {
                        break;
                    }
                }
            });
            let mut updates = Vec::new();
            run_feed(&state, &incoming, UNPACED, |update| {
                let _ = shown.send(update.snapshot.status);
                updates.push((update.snapshot.status, update.ended, update.cleared));
            });
            updates
        });

        assert_eq!(
            updates.last(),
            Some(&(MeterStatus::Idle, false, false)),
            "updates: {updates:?}"
        );
    }

    #[test]
    fn boss_that_despawns_dead_keeps_its_result_on_the_meter() {
        let state = state(EncounterOrigin::Replay, NEVER);
        let updates = burst(
            &state,
            vec![
                boss_hit(2_000, 100, AULDOR),
                combat::FeedMessage::BossDespawn {
                    timestamp_ms: 2_500,
                    id: AULDOR,
                    died: true,
                },
            ],
        );

        let last = updates.last().unwrap();
        assert_eq!(last.snapshot.status, MeterStatus::Active);
        assert_eq!(last.snapshot.total_damage, 100);
        assert!(last.ended && last.cleared);
        assert_eq!(last.boss.as_ref().map(|boss| boss.hp), Some(0));
    }

    #[test]
    fn boss_only_dps_excludes_add_damage_and_add_only_activity() {
        let state = state(EncounterOrigin::Replay, NEVER);
        let updates = burst(
            &state,
            vec![
                boss_hit(1_000, 100, AULDOR),
                hit(2_000, 900),
                boss_hit(5_000, 100, AULDOR),
            ],
        );

        let last = updates.last().unwrap();
        assert_eq!(last.boss.as_ref().map(|boss| boss.id), Some(AULDOR));
        assert_eq!(last.snapshot.started_at_ms, Some(1_000));
        assert_eq!(last.snapshot.duration_ms, 4_000);
        assert_eq!(last.snapshot.total_damage, 1_100);
        assert_eq!(last.snapshot.total_boss_damage, 200);
        assert_eq!(last.snapshot.total_dps, 200.0);
        let player = &last.snapshot.players[0].stats;
        assert_eq!((player.damage, player.boss_damage), (1_100, 200));
        assert_eq!(player.dps, 200.0);
    }

    #[test]
    fn update_carries_the_time_to_kill_and_the_enrage_countdown_until_the_fight_ends() {
        let state = state(EncounterOrigin::Replay, NEVER);
        let boss_event = |timestamp_ms| CombatEvent {
            target_kind: TargetKind::Boss,
            ..event(timestamp_ms, 1_000)
        };
        let updates = burst(
            &state,
            vec![
                combat::FeedMessage::Hits(vec![
                    Hit {
                        boosts: Vec::new(),
                        timestamp_ms: 1_000,
                        boss: Some(boss(AULDOR)),
                        own: true,
                        event: Some(boss_event(1_000)),
                    },
                    Hit {
                        boosts: Vec::new(),
                        timestamp_ms: 11_000,
                        boss: Some(boss(AULDOR)),
                        own: true,
                        event: Some(boss_event(11_000)),
                    },
                ]),
                boss_health(11_000, 500),
            ],
        );

        let [fighting, over] = updates.as_slice() else {
            panic!("unexpected updates: {updates:?}");
        };
        assert!(!fighting.dummy);
        assert_eq!(fighting.time_to_kill_ms, Some(2_500));
        assert_eq!(
            fighting.enrage,
            Some(encounter::Enrage {
                total_ms: 240_000,
                remaining_ms: 230_000,
                kills_before_enrage: Some(true),
                disputed: false,
            })
        );
        assert!(fighting.snapshot.boss_pace.is_some());
        assert!(over.ended);
        assert_eq!((over.time_to_kill_ms, over.enrage), (None, None));
    }

    #[test]
    fn training_dummy_sets_the_dummy_flag() {
        let state = state(EncounterOrigin::Replay, NEVER);
        let scarecrow = Boss {
            name: "Training Scarecrow".to_owned(),
            npc_code: 2_500_075,
            dummy: true,
            ..boss(4_242)
        };
        let updates = burst(
            &state,
            vec![combat::FeedMessage::Hits(vec![Hit {
                boosts: Vec::new(),
                timestamp_ms: 1_000,
                boss: Some(scarecrow),
                own: true,
                event: Some(event(1_000, 100)),
            }])],
        );

        assert!(updates[0].dummy);
        assert_eq!(
            updates[0].boss.as_ref().map(|boss| boss.name.as_str()),
            Some("Training Scarecrow")
        );
        assert_eq!(updates[0].enrage, None);
    }

    const NEHA: u32 = 300;
    const KAEL: u32 = 301;
    const SCARECROW_CODE: u32 = 2_500_075;
    const FIRST_DUMMY: u32 = 501;
    const SECOND_DUMMY: u32 = 502;

    fn identity(actor_id: u32, name: &str, local: bool) -> (u64, CombatRecord) {
        (
            1,
            CombatRecord::Identity(IdentityRecord {
                actor_id,
                name: name.to_owned(),
                job: Some(20),
                local,
            }),
        )
    }

    fn dummy_spawn(actor_id: u32) -> (u64, CombatRecord) {
        (
            1,
            CombatRecord::Spawn(SpawnRecord {
                actor_id,
                npc_code: SCARECROW_CODE,
                boss: false,
                hp: 1_000,
                max_hp: 1_000,
                owner: None,
                owner_id: None,
            }),
        )
    }

    fn damage(
        timestamp_ms: u64,
        actor_id: u32,
        target_id: u32,
        damage: u32,
    ) -> (u64, CombatRecord) {
        (
            timestamp_ms,
            CombatRecord::Damage(DamageRecord {
                target_id,
                actor_id,
                skill_id: 13_010_000,
                raw_skill_id: 13_010_000,
                damage,
                critical: false,
                side: None,
                over_time: false,
                extra_hits: 0,
                extra_hit_damage: 0,
                cast_id: None,
                actor_heal: 0,
                blocked: false,
                parried: false,
                perfect: false,
                double: false,
                perfect_block: false,
                evaded: false,
                effect_id: None,
                buff_instance: None,
                absorbed_by: Vec::new(),
            }),
        )
    }

    fn avoided(timestamp_ms: u64, actor_id: u32, target_id: u32) -> (u64, CombatRecord) {
        let (_, CombatRecord::Damage(record)) = damage(timestamp_ms, actor_id, target_id, 0) else {
            unreachable!()
        };
        (
            timestamp_ms,
            CombatRecord::Damage(DamageRecord {
                evaded: true,
                ..record
            }),
        )
    }

    fn health(timestamp_ms: u64, actor_id: u32, hp: u32) -> (u64, CombatRecord) {
        (
            timestamp_ms,
            CombatRecord::Health(HealthRecord { actor_id, hp }),
        )
    }

    /// Two scarecrows side by side, the local player and another one in sight.
    fn training_ground() -> Vec<(u64, CombatRecord)> {
        vec![
            identity(NEHA, "Neha", true),
            identity(KAEL, "Kael", false),
            dummy_spawn(FIRST_DUMMY),
            dummy_spawn(SECOND_DUMMY),
        ]
    }

    /// Every update the windows get from decoded records once the capture is gone.
    fn decoded(
        state: &AppState,
        show_others: bool,
        records: Vec<(u64, CombatRecord)>,
    ) -> Vec<MeterUpdate> {
        let (sink, incoming) = mpsc::channel();
        let mut feed = combat::CombatFeed::new(sink, Arc::new(AtomicBool::new(show_others)));
        feed.apply(records);
        drop(feed);
        let mut updates = Vec::new();
        run_feed(state, &incoming, UNPACED, |update| updates.push(update));
        updates
    }

    #[test]
    fn decoded_normal_npc_death_clears_the_live_meter() {
        let state = state(EncounterOrigin::Live, NEVER);
        let updates = decoded(
            &state,
            false,
            vec![
                identity(NEHA, "Neha", true),
                (
                    1,
                    CombatRecord::Spawn(SpawnRecord {
                        actor_id: 9_001,
                        npc_code: 1,
                        boss: false,
                        hp: 100,
                        max_hp: 100,
                        owner: None,
                        owner_id: None,
                    }),
                ),
                damage(1_000, NEHA, 9_001, 100),
                (
                    1_001,
                    CombatRecord::Despawn(neha_protocol::DespawnRecord {
                        actor_id: 9_001,
                        died: true,
                    }),
                ),
            ],
        );

        let last = updates.last().unwrap();
        assert_eq!(last.snapshot.status, MeterStatus::Idle);
        assert_eq!(last.snapshot.total_damage, 0);
        assert!(!last.ended);
    }

    fn shown_dummy(update: &MeterUpdate) -> Option<(u64, u64)> {
        assert!(update.dummy);
        update.boss.as_ref().map(|boss| (boss.id, boss.hp))
    }

    #[test]
    fn header_shows_the_dummy_the_local_player_hits_with_its_health() {
        let state = state(EncounterOrigin::Replay, NEVER);
        let mut records = training_ground();
        records.extend([
            damage(1_000, KAEL, FIRST_DUMMY, 600),
            health(1_000, FIRST_DUMMY, 400),
            damage(1_100, NEHA, SECOND_DUMMY, 300),
            health(1_100, SECOND_DUMMY, 700),
            damage(1_200, KAEL, FIRST_DUMMY, 100),
            health(1_200, FIRST_DUMMY, 300),
        ]);
        let updates = decoded(&state, true, records);

        assert_eq!(
            shown_dummy(updates.last().unwrap()),
            Some((u64::from(SECOND_DUMMY), 700))
        );
    }

    #[test]
    fn header_follows_the_local_player_to_another_dummy() {
        let state = state(EncounterOrigin::Replay, NEVER);
        let mut records = training_ground();
        records.extend([
            damage(1_000, NEHA, SECOND_DUMMY, 300),
            health(1_000, SECOND_DUMMY, 700),
            damage(2_000, NEHA, FIRST_DUMMY, 200),
            health(2_000, FIRST_DUMMY, 800),
            health(2_100, SECOND_DUMMY, 1_000),
        ]);
        let updates = decoded(&state, false, records);

        let last = updates.last().unwrap();
        assert_eq!(shown_dummy(last), Some((u64::from(FIRST_DUMMY), 800)));
        assert_eq!(last.snapshot.total_damage, 500);
    }

    fn run_of(update: &MeterUpdate) -> Option<(dummy::RunState, bool)> {
        update
            .dummy_run
            .as_ref()
            .map(|run| (run.state, update.ended))
    }

    #[test]
    fn dummy_run_starts_at_the_first_own_hit_and_keeps_other_players_out() {
        let state = state(EncounterOrigin::Replay, NEVER);
        let mut records = training_ground();
        records.extend([
            damage(1_000, KAEL, FIRST_DUMMY, 600),
            damage(1_500, KAEL, 9_001, 50),
            damage(2_000, NEHA, SECOND_DUMMY, 300),
            damage(2_100, KAEL, FIRST_DUMMY, 600),
            damage(2_200, KAEL, 9_001, 50),
            damage(4_000, NEHA, SECOND_DUMMY, 500),
        ]);
        let updates = decoded(&state, true, records);

        let running = updates
            .iter()
            .rfind(|update| run_of(update) == Some((dummy::RunState::Running, false)))
            .expect("a running run was shown");
        assert_eq!(running.snapshot.total_damage, 800);
        assert_eq!(running.snapshot.started_at_ms, Some(2_000));
        let rows: Vec<&str> = running
            .snapshot
            .players
            .iter()
            .map(|player| player.stats.player.name.as_str())
            .collect();
        assert_eq!(rows, ["Neha"]);
        let run = running.dummy_run.as_ref().unwrap();
        assert_eq!(
            (run.length_s, run.elapsed_s, run.dps),
            (Some(60), 2.0, 400.0)
        );
        assert!(run.clean);

        // The capture went away with most of the minute left.
        let last = updates.last().unwrap();
        assert_eq!(run_of(last), Some((dummy::RunState::Cancelled, true)));
        assert_eq!(last.snapshot.total_damage, 800);
    }

    #[test]
    fn finished_run_is_kept_and_stays_up_while_others_go_on_hitting() {
        let state = state(EncounterOrigin::Live, NEVER);
        let mut records = training_ground();
        records
            .extend((0..60).map(|second| damage(1_000 + second * 1_000, NEHA, SECOND_DUMMY, 500)));
        records.extend([
            damage(61_000, NEHA, SECOND_DUMMY, 500),
            damage(62_000, KAEL, 9_001, 9_000),
            damage(63_000, NEHA, SECOND_DUMMY, 500),
        ]);
        let updates = decoded(&state, true, records);

        let last = updates.last().unwrap();
        assert_eq!(run_of(last), Some((dummy::RunState::Finished, true)));
        assert_eq!(last.snapshot.total_damage, 30_000);
        assert_eq!(
            shown_dummy(last).map(|(id, _)| id),
            Some(u64::from(SECOND_DUMMY))
        );
        let json = serde_json::to_value(last).unwrap();
        assert_eq!(
            json["dummy_run"],
            serde_json::json!({
                "state": "finished",
                "run_id": "3e8-1",
                "length_s": 60,
                "elapsed_s": 60.0,
                "left_s": 0.0,
                "label": "",
                "clean": true,
                "dps": 500.0,
                "pace_pct": null,
                "vs_best_pct": null,
                "vs_last_pct": null,
                "new_best": true,
                "best_dps": null,
                "last_dps": null,
                "cancel_reason": null,
                "stored": true,
            })
        );
        let records = state.encounter.lock().unwrap().runs().records();
        assert_eq!(records.character.as_deref(), Some("Neha"));
        assert_eq!(records.best_dps, Some(500.0));
    }

    #[test]
    fn effect_of_another_player_reaches_the_run_as_not_clean() {
        let state = state(EncounterOrigin::Replay, NEVER);
        let mut records = training_ground();
        records.extend([
            damage(1_000, NEHA, SECOND_DUMMY, 300),
            (
                1_500,
                CombatRecord::Buff(neha_protocol::BuffRecord {
                    target_id: NEHA,
                    instance: 4,
                    buff_id: 77,
                    caster_id: KAEL,
                    skill_id: None,
                    duration_ms: 30_000,
                    ends_at_ms: 0,
                    change: neha_protocol::BuffChange::Applied,
                }),
            ),
        ]);
        let updates = decoded(&state, false, records);

        assert!(!updates.last().unwrap().dummy_run.as_ref().unwrap().clean);
    }

    #[test]
    fn avoided_hit_opens_no_encounter_and_starts_no_dummy_run() {
        let state = state(EncounterOrigin::Replay, NEVER);
        let mut records = training_ground();
        records.extend([
            avoided(1_000, NEHA, SECOND_DUMMY),
            avoided(1_100, NEHA, 9_001),
        ]);
        let updates = decoded(&state, false, records);

        assert!(updates.is_empty(), "nothing to show: {updates:?}");
        let update = state.update(&state.encounter.lock().unwrap());
        assert_eq!(update.snapshot.status, MeterStatus::Idle);
        assert!(update.snapshot.players.is_empty());
        assert!(update.boss.is_none() && update.dummy_run.is_none() && !update.ended);
    }

    #[test]
    fn avoided_hit_is_shown_in_the_run_under_way_and_does_not_keep_it_going() {
        let state = state(EncounterOrigin::Replay, NEVER);
        let mut records = training_ground();
        records.extend([
            damage(2_000, NEHA, SECOND_DUMMY, 150),
            damage(5_000, NEHA, SECOND_DUMMY, 150),
            avoided(9_000, NEHA, SECOND_DUMMY),
            // Ten seconds after the last hit that landed.
            health(15_000, SECOND_DUMMY, 700),
        ]);
        let updates = decoded(&state, false, records);

        let last = updates.last().unwrap();
        assert_eq!(run_of(last), Some((dummy::RunState::Cancelled, true)));
        let run = last.dummy_run.as_ref().unwrap();
        assert_eq!((run.elapsed_s, run.dps), (3.0, 100.0));
        let player = &last.snapshot.players[0].stats;
        assert_eq!(
            (player.damage, player.hits, player.evaded_hits),
            (300, 2, 1)
        );
        assert_eq!(last.snapshot.duration_ms, 3_000);
    }

    #[test]
    fn avoided_hit_and_heal_are_shown_and_leave_the_quiet_clock_alone() {
        let state = state(EncounterOrigin::Live, NEVER);
        let mut encounter = state.encounter.lock().unwrap();
        let mut updates = Vec::new();
        let mut apply = |encounter: &mut Encounter, message, paused| {
            apply_message(&state, encounter, message, paused, &mut updates)
        };

        let before = apply(&mut encounter, avoided_hit(500), false);
        assert!(
            !before.hit && !before.changed,
            "no encounter to count it in"
        );
        assert!(apply(&mut encounter, hit(1_000, 100), false).hit);

        let avoided = apply(&mut encounter, avoided_hit(1_500), false);
        assert!(avoided.changed && !avoided.hit);
        assert_eq!(avoided.applied, 0);
        let healed = apply(&mut encounter, heal(2_000, 3, 600), false);
        assert!(healed.changed && !healed.hit);

        let paused = apply(&mut encounter, avoided_hit(2_500), true);
        assert!(!paused.changed && !paused.hit);
        let paused = apply(&mut encounter, heal(2_600, 3, 600), true);
        assert!(!paused.changed && !paused.hit);

        let snapshot = encounter.snapshot(0);
        let rows: Vec<(u64, u64, u64)> = snapshot
            .players
            .iter()
            .map(|row| (row.hits, row.evaded_hits, row.healing))
            .collect();
        assert_eq!(rows, [(1, 1, 0), (0, 0, 600)]);
        assert_eq!(snapshot.duration_ms, 0);
    }

    #[test]
    fn healer_without_damage_reaches_the_windows() {
        let state = state(EncounterOrigin::Replay, NEVER);
        let records = vec![
            identity(NEHA, "Neha", true),
            identity(KAEL, "Kael", false),
            // Before the first hit: no encounter to count it in.
            damage(500, KAEL, NEHA, 900),
            damage(1_000, NEHA, 9_001, 100),
            damage(1_500, KAEL, NEHA, 400),
            damage(3_000, NEHA, 9_001, 100),
            damage(3_000, KAEL, KAEL, 200),
        ];
        let updates = decoded(&state, true, records);

        let json = serde_json::to_value(updates.last().unwrap()).unwrap();
        let rows = json["players"].as_array().unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["player"]["name"], "Neha");
        assert_eq!(
            (&rows[0]["damage"], &rows[0]["healing"]),
            (&200.into(), &0.into())
        );
        let healer = &rows[1];
        assert_eq!(healer["player"]["name"], "Kael");
        assert_eq!((&healer["damage"], &healer["hits"]), (&0.into(), &0.into()));
        assert_eq!(healer["healing"], 600);
        assert_eq!(healer["hps"], 300.0);
        assert_eq!(healer["skills"], serde_json::json!([]));
        assert_eq!(json["total_damage"], 200);
        assert_eq!(json["duration_ms"], 2_000);
    }

    #[test]
    fn update_carries_how_the_hits_landed_under_the_names_the_windows_read() {
        let state = state(EncounterOrigin::Replay, NEVER);
        let updates = burst(
            &state,
            vec![
                combat::FeedMessage::Hits(vec![
                    landed(1_000, |event| {
                        event.perfect = true;
                        event.double = true;
                    }),
                    landed(1_500, |event| {
                        event.parried = true;
                        event.extra_hits = 2;
                        event.extra_damage = 100;
                    }),
                    landed(2_000, |event| {
                        event.over_time = true;
                        event.damage = 300;
                    }),
                ]),
                avoided_hit(2_500),
                heal(3_000, 0, 250),
            ],
        );

        let json = serde_json::to_value(updates.last().unwrap()).unwrap();
        let counters = serde_json::json!({
            "hits": 3,
            "perfect_hits": 1,
            "double_hits": 1,
            "parried_hits": 1,
            "evaded_hits": 1,
            "multi_hits": 1,
            "extra_hits": 2,
            "extra_damage": 100,
            "dot_hits": 1,
            "dot_damage": 300,
        });
        let player = &json["players"][0];
        for row in [player, &player["skills"][0]] {
            for (name, value) in counters.as_object().unwrap() {
                assert_eq!(&row[name], value, "{name} of {row}");
            }
            assert_eq!(row["damage"], 1_100);
        }
        assert_eq!(player["healing"], 250);
        assert_eq!(player["hps"], 250.0);
        assert_eq!(json["duration_ms"], 1_000);
    }

    #[test]
    fn boss_of_an_update_carries_the_dungeon_and_difficulty_the_catalog_knows() {
        let shown = |npc_code| {
            let state = state(EncounterOrigin::Replay, NEVER);
            let updates = burst(
                &state,
                vec![combat::FeedMessage::Hits(vec![Hit {
                    boosts: Vec::new(),
                    timestamp_ms: 1_000,
                    boss: Some(Boss {
                        npc_code,
                        ..boss(AULDOR)
                    }),
                    own: true,
                    event: Some(event(1_000, 100)),
                }])],
            );
            serde_json::to_value(updates.last().unwrap()).unwrap()["boss"].clone()
        };

        assert_eq!(
            shown(DEMO_BOSS_CODE),
            serde_json::json!({
                "id": AULDOR,
                "name": "Divine Auldor",
                "hp": 1_000,
                "max_hp": 1_000,
                "stagger": null,
                "dungeon": "Urugugu Canyon",
                "difficulty": "Conquest (Hard)",
            })
        );
        let unknown = shown(1);
        assert_eq!(unknown["name"], "Divine Auldor");
        assert!(unknown["dungeon"].is_null() && unknown["difficulty"].is_null());
    }

    fn live_runs(idle: Duration) -> AppState {
        let encounter = Encounter::with_timing(EncounterOrigin::Live, timing(NEVER, NEVER))
            .with_run_timing(dummy::Timing {
                idle,
                ..dummy::Timing::default()
            });
        AppState::with_encounter(EncounterOrigin::Live, encounter)
    }

    fn own_dummy_hit(timestamp_ms: u64, damage: u64) -> combat::FeedMessage {
        combat::FeedMessage::Hits(vec![Hit {
            boosts: Vec::new(),
            timestamp_ms,
            boss: Some(Boss {
                name: "Training Scarecrow".to_owned(),
                npc_code: SCARECROW_CODE,
                dummy: true,
                ..boss(u64::from(SECOND_DUMMY))
            }),
            own: true,
            event: Some(event(timestamp_ms, damage)),
        }])
    }

    #[test]
    fn live_run_is_cancelled_by_its_own_clock_while_the_capture_goes_on() {
        let state = live_runs(SOON);
        let mut seen = Vec::new();
        let (sender, incoming) = mpsc::channel();
        let (ended, seen_ended) = mpsc::channel();
        thread::scope(|scope| {
            scope.spawn(move || {
                sender.send(own_dummy_hit(1_000, 100)).unwrap();
                wait_for_end(&seen_ended);
            });
            run_feed(&state, &incoming, UNPACED, |update| {
                let _ = ended.send(update.ended);
                seen.push(run_of(&update));
            });
        });

        assert_eq!(
            seen,
            [
                Some((dummy::RunState::Running, false)),
                Some((dummy::RunState::Cancelled, true))
            ]
        );
    }

    #[test]
    fn turning_runs_off_cancels_the_one_under_way_and_reset_takes_it_off() {
        let state = live_runs(NEVER);
        let mut encounter = state.encounter.lock().unwrap();
        let mut updates = Vec::new();
        apply_message(
            &state,
            &mut encounter,
            own_dummy_hit(1_000, 100),
            false,
            &mut updates,
        );
        assert!(encounter.runs().running());

        assert!(encounter.set_dummy_auto(false));
        assert_eq!(
            run_of(&state.update(&encounter)),
            Some((dummy::RunState::Cancelled, true))
        );
        encounter.reset();
        assert!(state.update(&encounter).dummy_run.is_none());

        apply_message(
            &state,
            &mut encounter,
            own_dummy_hit(90_000, 100),
            false,
            &mut updates,
        );
        let update = state.update(&encounter);
        assert!(update.dummy && update.dummy_run.is_none());
    }

    #[test]
    fn running_encounter_is_shown_again_while_no_hit_comes() {
        let state = state(EncounterOrigin::Live, NEVER);
        let pace = Pace {
            min_interval: Duration::ZERO,
            heartbeat: SOON,
        };
        let mut durations = Vec::new();
        let (sender, incoming) = mpsc::channel();
        let (shown, seen_shown) = mpsc::channel();
        thread::scope(|scope| {
            scope.spawn(move || {
                sender.send(hit(now_ms(), 100)).unwrap();
                for _ in 0..3 {
                    seen_shown.recv_timeout(PATIENCE).expect("an update");
                }
            });
            run_feed(&state, &incoming, pace, |update| {
                let _ = shown.send(());
                durations.push((update.snapshot.duration_ms, update.ended));
            });
        });

        let beats: Vec<u64> = durations
            .iter()
            .filter(|(_, ended)| !ended)
            .map(|(duration_ms, _)| *duration_ms)
            .collect();
        assert!(beats.len() >= 3, "{durations:?}");
        assert!(beats.windows(2).all(|pair| pair[0] < pair[1]), "{beats:?}");
    }

    #[test]
    fn update_tells_whether_the_encounter_lost_capture_data() {
        let capture = live::CaptureHealth::default();
        capture.publish(live::CaptureDiagnostics {
            totals: live::LossTotals {
                gaps: 1,
                gap_bytes: 64,
                last_loss_ms: Some(1_500),
                ..live::LossTotals::default()
            },
            flows: Vec::new(),
        });
        let watched = AppState {
            capture: Some(capture),
            ..state(EncounterOrigin::Replay, NEVER)
        };

        let hit_before_the_loss = burst(&watched, vec![hit(1_000, 100)]);
        let capture = hit_before_the_loss[0].capture.unwrap();
        assert!(capture.lossy);
        assert_eq!((capture.gaps, capture.gap_bytes), (1, 64));

        let hit_after_the_loss = burst(&watched, vec![hit(2_000, 100)]);
        assert!(!hit_after_the_loss.last().unwrap().capture.unwrap().lossy);

        let without_capture = burst(
            &state(EncounterOrigin::Replay, NEVER),
            vec![hit(1_000, 100)],
        );
        assert_eq!(without_capture[0].capture, None);
    }

    #[test]
    fn demo_shows_every_part_of_a_boss_fight() {
        let mut encounter = Encounter::new(EncounterOrigin::Demo);
        let mut demo = DemoEncounter::default();
        let mut seen = std::collections::BTreeSet::new();
        for step in 0..3_000 {
            let now = 1_000_000 + step * DEMO_TICK_MS;
            let capture = demo.step(&mut encounter, now);
            let snapshot = encounter.snapshot(now);
            let (time_to_kill, enrage) = encounter.outlook(&snapshot, now);
            let rows = || snapshot.players.iter();
            let skills = || rows().flat_map(|player| &player.skills);
            let players = || {
                snapshot
                    .players
                    .iter()
                    .map(|player| encounter.player_state(player.player.id, snapshot.started_at_ms))
            };
            let checks = [
                ("time to kill", time_to_kill.is_some()),
                (
                    "enrage",
                    enrage.is_some_and(|enrage| enrage.kills_before_enrage.is_some()),
                ),
                (
                    "settled pace",
                    snapshot.boss_pace.is_some_and(|pace| pace.settled),
                ),
                ("lossy capture", capture.lossy),
                ("kill", encounter.cleared()),
                (
                    "guaranteed crits",
                    skills().any(|skill| skill.guaranteed_critical_hits > 0),
                ),
                (
                    "uses",
                    skills().any(|skill| skill.uses > 0 && skill.uses < skill.hits),
                ),
                (
                    "tick",
                    skills().any(|skill| skill.skill.id == 105 && skill.uses > 0),
                ),
                (
                    "death",
                    players().any(|state| state.deaths > 0 && state.dead_since_ms.is_some()),
                ),
                (
                    "revive",
                    players().any(|state| state.deaths > 0 && state.dead_since_ms.is_none()),
                ),
                (
                    "stagger per player",
                    players().any(|state| state.stagger > 0),
                ),
                (
                    "stagger broken",
                    encounter
                        .boss()
                        .and_then(|boss| boss.stagger)
                        .is_some_and(|gauge| gauge.broken),
                ),
                (
                    "stagger locked",
                    encounter
                        .boss()
                        .and_then(|boss| boss.stagger)
                        .is_some_and(|gauge| gauge.locked),
                ),
                (
                    "map name",
                    encounter.map().is_some_and(|map| map.name.is_some()),
                ),
                (
                    "combat power",
                    players().all(|state| state.combat_power.is_some()),
                ),
                (
                    "perfect",
                    rows().all(|row| row.perfect_hits > 0 && row.perfect_hits < row.hits),
                ),
                ("double", rows().any(|row| row.double_hits > 0)),
                ("parried", rows().any(|row| row.parried_hits > 0)),
                ("avoided", rows().any(|row| row.evaded_hits > 0)),
                (
                    "extra hits",
                    rows().any(|row| row.multi_hits > 0 && row.extra_damage > 0),
                ),
                (
                    "ticks among hits",
                    rows().any(|row| row.dot_hits > 0 && row.dot_hits < row.hits),
                ),
                (
                    "healing",
                    rows().any(|row| row.healing > 0 && row.hps > 0.0),
                ),
                (
                    "dungeon and difficulty",
                    encounter.boss().is_some_and(|boss| {
                        let boss = serde_json::to_value(boss).unwrap();
                        boss["dungeon"] == DEMO_MAP.1 && boss["difficulty"].is_string()
                    }),
                ),
            ];
            assert!(
                !encounter.ended() || encounter.cleared(),
                "every demo fight is a kill"
            );
            seen.extend(
                checks
                    .into_iter()
                    .filter(|(_, shown)| *shown)
                    .map(|(name, _)| name),
            );
        }

        assert_eq!(seen.len(), 23, "only seen: {seen:?}");
    }

    #[test]
    fn kill_is_what_the_windows_see_until_something_else_happens() {
        let state = state(EncounterOrigin::Replay, NEVER);
        let updates = burst(
            &state,
            vec![
                boss_hit(2_000, 100, AULDOR),
                boss_health(2_000, 0),
                hit(2_500, 7),
            ],
        );

        let last = updates.last().unwrap();
        assert_eq!(last.snapshot.total_damage, 100);
        assert_eq!(last.boss.as_ref().map(|boss| boss.hp), Some(0));
        assert!(last.ended && last.cleared);
    }

    #[test]
    fn boss_health_alone_reaches_the_windows() {
        let state = state(EncounterOrigin::Live, NEVER);
        let updates = feed(&state, |sender, seen_ended| {
            sender.send(boss_hit(1_000, 100, AULDOR)).unwrap();
            let _ = seen_ended.recv_timeout(PATIENCE);
            sender.send(boss_health(1_500, 640)).unwrap();
            let _ = seen_ended.recv_timeout(PATIENCE);
        });

        assert_eq!(updates.len(), 3, "hit, health, capture gone");
        let update = state.update(&state.encounter.lock().unwrap());
        assert_eq!(update.boss.map(|boss| boss.hp), Some(640));
    }

    #[test]
    fn live_boss_is_given_up_after_the_wipe_window_not_the_quiet_one() {
        let state = AppState::with_timing(EncounterOrigin::Live, timing(NEVER, SOON));
        let mut tries = Vec::new();
        let (sender, incoming) = mpsc::channel();
        let (ended, seen_ended) = mpsc::channel();
        thread::scope(|scope| {
            scope.spawn(move || {
                sender.send(boss_hit(1_000, 100, AULDOR)).unwrap();
                wait_for_end(&seen_ended);
            });
            run_feed(&state, &incoming, UNPACED, |update| {
                let _ = ended.send(update.ended);
                tries.push((update.ended, update.cleared, update.boss.is_some()));
            });
        });

        assert_eq!(tries, [(false, false, true), (true, false, true)]);
    }

    #[test]
    fn stranger_hitting_a_boss_clears_the_meter_and_shows_the_boss() {
        let state = state(EncounterOrigin::Replay, NEVER);
        let updates = burst(
            &state,
            vec![
                hit(1_000, 50),
                combat::FeedMessage::Hits(vec![Hit {
                    boosts: Vec::new(),
                    timestamp_ms: 2_000,
                    boss: Some(boss(AULDOR)),
                    own: true,
                    event: None,
                }]),
            ],
        );

        let cleared = &updates[0];
        assert_eq!(cleared.snapshot.status, MeterStatus::Idle);
        assert_eq!(cleared.boss.as_ref().map(|boss| boss.id), Some(AULDOR));
        assert!(!cleared.ended);
    }

    #[test]
    fn boss_combat_flag_opens_the_fight_and_a_wipe_closes_it_as_a_try() {
        let state = state(EncounterOrigin::Replay, NEVER);
        let updates = burst(
            &state,
            vec![
                hit(1_000, 50),
                combat::FeedMessage::BossCombat {
                    timestamp_ms: 2_000,
                    boss: boss(AULDOR),
                    in_combat: true,
                },
                boss_hit(2_100, 100, AULDOR),
                combat::FeedMessage::Death {
                    timestamp_ms: 2_500,
                    id: 1,
                },
                combat::FeedMessage::Wipe {
                    timestamp_ms: 2_500,
                },
            ],
        );

        let last = updates.last().unwrap();
        assert!(last.ended);
        assert!(!last.cleared);
        assert_eq!(last.snapshot.total_damage, 100);
        let player = &last.snapshot.players[0];
        assert_eq!((player.deaths, player.dead), (1, true));
        assert_eq!(player.dead_since_ms, Some(400));
    }

    #[test]
    fn update_carries_the_map_the_stagger_and_the_player_state_in_the_contract_shape() {
        let state = state(EncounterOrigin::Replay, NEVER);
        let updates = burst(
            &state,
            vec![
                combat::FeedMessage::Map {
                    timestamp_ms: 500,
                    id: 600_013,
                },
                boss_hit(1_000, 100, AULDOR),
                combat::FeedMessage::Stagger {
                    timestamp_ms: 1_000,
                    id: AULDOR,
                    gauge: StaggerGauge {
                        left: 1_790,
                        max: 1_800,
                        locked: false,
                        broken: false,
                    },
                    drop: 10,
                    by: Some(1),
                },
                combat::FeedMessage::CombatPower {
                    id: 1,
                    combat_power: Some(257_757),
                },
            ],
        );

        let json = serde_json::to_value(updates.last().unwrap()).unwrap();
        assert_eq!(
            json["map"],
            serde_json::json!({ "id": 600_013, "name": "Urugugu Canyon" })
        );
        assert_eq!(
            json["boss"]["stagger"],
            serde_json::json!({ "left": 1_790, "max": 1_800, "locked": false, "broken": false })
        );
        let player = &json["players"][0];
        assert_eq!(player["stagger"], 10);
        assert_eq!(player["deaths"], 0);
        assert_eq!(player["dead"], false);
        assert_eq!(player["dead_since_ms"], serde_json::Value::Null);
        assert_eq!(player["combat_power"], 257_757);
        assert_eq!(player["damage"], 100);
        assert!(json.get("total_damage").is_some());
    }

    use fights::tests::Scratch;

    /// `state` with a database of its own to save its fights in; `any_origin` for a
    /// harness that lets a replay write.
    fn saving(
        mut state: AppState,
        scratch: &Scratch,
        any_origin: bool,
    ) -> (AppState, Arc<fights::Store>, fights::Keeper) {
        let store = Arc::new(scratch.store());
        let keeper = fights::Keeper::start(store.clone(), |_| {}).unwrap();
        if any_origin {
            state.tell_endings(keeper.clone());
        } else {
            state.keep_fights(keeper.clone());
        }
        (state, store, keeper)
    }

    fn rows(store: &fights::Store, keeper: &fights::Keeper) -> Vec<fights::Preview> {
        keeper.settle();
        store
            .previews(1, 50, "", &fights::Filter::default())
            .unwrap()
            .encounters
    }

    fn kill(timestamp_ms: u64) -> Vec<combat::FeedMessage> {
        vec![
            combat::FeedMessage::LocalPlayer("Neha".to_owned()),
            boss_hit(timestamp_ms, 400, AULDOR),
            boss_hit(timestamp_ms + 4_000, 600, AULDOR),
            boss_health(timestamp_ms + 4_000, 0),
            combat::FeedMessage::BossDespawn {
                timestamp_ms: timestamp_ms + 4_500,
                id: AULDOR,
                died: true,
            },
            hit(timestamp_ms + 5_000, 7),
        ]
    }

    fn minute_on_the_dummy(start_ms: u64) -> Vec<(u64, CombatRecord)> {
        let mut records = training_ground();
        records.extend(
            (0..=60).map(|second| damage(start_ms + second * 1_000, NEHA, SECOND_DUMMY, 500)),
        );
        records
    }

    #[test]
    fn boss_that_dies_in_a_live_session_is_saved_once_with_its_last_snapshot() {
        let scratch = Scratch::new("kill");
        let (state, store, keeper) = saving(state(EncounterOrigin::Live, NEVER), &scratch, false);
        let updates = burst(&state, kill(1_000));

        assert_eq!(updates.last().unwrap().snapshot.status, MeterStatus::Active);
        assert_eq!(
            serde_json::to_value(rows(&store, &keeper)).unwrap(),
            serde_json::json!([{
                "id": 1,
                "fightStart": 1_000,
                "bossName": "Divine Auldor",
                "duration": 4_000,
                "classes": [15],
                "names": ["Neha"],
                "localPlayer": "Neha",
                "myDps": 250.0,
                "favorite": false,
                "cleared": true,
                "bossOnlyDamage": true,
                "dummy": false,
                "dungeon": "Urugugu Canyon",
                "difficulty": "Conquest (Hard)",
            }])
        );
        let loaded = store.load(1).unwrap();
        let snapshot: serde_json::Value = serde_json::from_str(loaded.snapshot.get()).unwrap();
        assert_eq!(snapshot["total_damage"], 1_000);
        assert_eq!(snapshot["duration_ms"], 4_000);
        assert!(loaded.cleared && loaded.boss_hp_pct.is_none());
    }

    #[test]
    fn live_meter_retains_a_saved_kill_until_the_next_pull_starts_empty() {
        let scratch = Scratch::new("kill-reset");
        let (state, store, keeper) = saving(state(EncounterOrigin::Live, NEVER), &scratch, false);
        let mut dead = boss(AULDOR);
        dead.hp = 0;
        let late_hit = |timestamp_ms| {
            // The decoder no longer names a dead boss on hits against it.
            combat::FeedMessage::Hits(vec![landed(timestamp_ms, |event| {
                event.target_id = AULDOR;
                event.over_time = true;
            })])
        };
        let updates = burst(
            &state,
            vec![
                boss_hit(1_000, 400, AULDOR),
                boss_hit(5_000, 600, AULDOR),
                boss_health(5_000, 0),
                late_hit(5_100),
                combat::FeedMessage::BossCombat {
                    timestamp_ms: 5_200,
                    boss: dead.clone(),
                    in_combat: false,
                },
                combat::FeedMessage::BossDespawn {
                    timestamp_ms: 6_000,
                    id: AULDOR,
                    died: true,
                },
            ],
        );

        let saved = rows(&store, &keeper);
        assert_eq!(saved.len(), 1);
        assert!(saved[0].cleared);
        let snapshot: serde_json::Value =
            serde_json::from_str(store.load(1).unwrap().snapshot.get()).unwrap();
        assert_eq!(snapshot["total_damage"], 1_000);
        assert_eq!(snapshot["duration_ms"], 4_000);
        let retained = updates.last().unwrap();
        assert_eq!(
            retained.snapshot.status,
            MeterStatus::Active,
            "overlay after kill"
        );
        assert_eq!(retained.snapshot.total_damage, 1_000);
        assert_eq!(retained.snapshot.duration_ms, 4_000);
        assert!(retained.ended && retained.cleared);
        assert_eq!(retained.boss.as_ref().map(|boss| boss.hp), Some(0));

        let next = AULDOR + 1;
        let updates = burst(
            &state,
            vec![
                combat::FeedMessage::BossCombat {
                    timestamp_ms: 7_000,
                    boss: dead,
                    in_combat: true,
                },
                late_hit(7_100),
                combat::FeedMessage::BossCombat {
                    timestamp_ms: 8_000,
                    boss: boss(next),
                    in_combat: true,
                },
            ],
        );
        let opening = &updates[0];
        assert_eq!(opening.boss.as_ref().map(|boss| boss.id), Some(next));
        assert_eq!(opening.snapshot.duration_ms, 0);
        assert!(opening.snapshot.players.is_empty());
        assert!(
            updates
                .iter()
                .all(|update| update.snapshot.total_dps == 0.0)
        );
        assert!(
            updates
                .last()
                .unwrap()
                .snapshot
                .players
                .iter()
                .all(|player| player.stats.dps == 0.0 && player.stats.boss_damage == 0)
        );
        assert_eq!(rows(&store, &keeper).len(), 1);
    }

    #[test]
    fn attempt_is_saved_however_short_with_what_the_boss_had_left_and_a_common_fight_is_not() {
        let scratch = Scratch::new("attempt");
        let (state, store, keeper) = saving(state(EncounterOrigin::Live, NEVER), &scratch, false);
        state.boss_only_damage.store(false, Ordering::Relaxed);
        burst(
            &state,
            vec![
                hit(1_000, 50),
                combat::FeedMessage::BossCombat {
                    timestamp_ms: 2_000,
                    boss: boss(AULDOR),
                    in_combat: true,
                },
                boss_hit(2_100, 100, AULDOR),
                boss_health(2_200, 375),
                combat::FeedMessage::Wipe {
                    timestamp_ms: 2_500,
                },
            ],
        );
        burst(&state, vec![hit(900_000, 5)]);

        let rows = rows(&store, &keeper);
        assert_eq!(rows.len(), 1, "{rows:?}");
        let row = &rows[0];
        assert_eq!(
            (row.boss_name.as_str(), row.cleared),
            ("Divine Auldor", false)
        );
        assert_eq!((row.boss_hp_pct, row.duration), (Some(37.5), 0));
        assert!(!row.boss_only_damage && row.local_player.is_empty());
        let snapshot: serde_json::Value =
            serde_json::from_str(store.load(row.id).unwrap().snapshot.get()).unwrap();
        assert_eq!(snapshot["boss"]["hp"], 375);
        assert_eq!(
            (&snapshot["ended"], &snapshot["cleared"]),
            (&true.into(), &false.into())
        );
    }

    #[test]
    fn finished_dummy_run_is_saved_and_a_cancelled_one_is_not() {
        let scratch = Scratch::new("dummy");
        let (state, store, keeper) = saving(state(EncounterOrigin::Live, NEVER), &scratch, false);
        let mut records = training_ground();
        records.extend([
            damage(1_000, NEHA, SECOND_DUMMY, 300),
            damage(4_000, NEHA, SECOND_DUMMY, 300),
        ]);
        let updates = decoded(&state, false, records);

        let cancelled = serde_json::to_value(updates.last().unwrap()).unwrap()["dummy_run"].clone();
        println!("cancelled run: {cancelled}");
        assert_eq!(
            (
                &cancelled["state"],
                &cancelled["cancel_reason"],
                &cancelled["stored"]
            ),
            (&"cancelled".into(), &"idle".into(), &true.into())
        );
        assert!(rows(&store, &keeper).is_empty());

        decoded(&state, false, minute_on_the_dummy(100_000));
        let rows = rows(&store, &keeper);
        assert_eq!(rows.len(), 1, "{rows:?}");
        let row = &rows[0];
        assert!(row.dummy && !row.cleared && row.boss_hp_pct.is_none());
        assert_eq!(
            (row.duration, row.my_dps, row.fight_start),
            (60_000, 500.0, 100_000)
        );
        assert_eq!(
            (row.local_player.as_str(), &row.names),
            ("Neha", &vec!["Neha".to_owned()])
        );
        let snapshot: serde_json::Value =
            serde_json::from_str(store.load(row.id).unwrap().snapshot.get()).unwrap();
        let run = &snapshot["dummy_run"];
        assert_eq!(
            (
                &run["state"],
                &run["length_s"],
                &run["label"],
                &run["clean"]
            ),
            (&"finished".into(), &60.into(), &"".into(), &true.into())
        );
    }

    #[test]
    fn replay_and_demo_save_no_fight_and_keep_no_dummy_run() {
        for origin in [EncounterOrigin::Replay, EncounterOrigin::Demo] {
            let scratch = Scratch::new(&format!("{origin:?}"));
            let (state, store, keeper) = saving(state(origin, NEVER), &scratch, false);
            burst(&state, kill(1_000));
            assert!(state.encounter.lock().unwrap().cleared());
            assert!(save_now(&state).is_none(), "nor by hand");
            assert!(rows(&store, &keeper).is_empty(), "{origin:?}");
        }

        let scratch = Scratch::new("demo-loop");
        let demo_state = AppState::new(EncounterOrigin::Demo, None);
        let (looping, store, keeper) = saving(demo_state, &scratch, false);
        let mut demo = DemoEncounter::default();
        let mut kills = 0;
        for step in 0..3_000 {
            let mut encounter = looping.encounter.lock().unwrap();
            let before = encounter.cleared();
            demo.step(&mut encounter, 1_000_000 + step * DEMO_TICK_MS);
            kills += u32::from(encounter.cleared() && !before);
        }
        assert!(kills > 0);
        assert!(rows(&store, &keeper).is_empty());

        let replay = state(EncounterOrigin::Replay, NEVER);
        let updates = decoded(&replay, false, minute_on_the_dummy(1_000));
        let run = updates.last().unwrap().dummy_run.clone().unwrap();
        assert_eq!(run.state, dummy::RunState::Finished);
        assert!(!run.stored && !run.new_best);
        let records = replay.encounter.lock().unwrap().runs().records();
        assert_eq!((records.best_dps, records.last_dps), (None, None));
    }

    #[test]
    fn save_by_hand_keeps_what_is_on_the_meter_and_starts_it_over() {
        let scratch = Scratch::new("by-hand");
        let (state, store, keeper) = saving(state(EncounterOrigin::Live, NEVER), &scratch, false);
        assert!(save_now(&state).is_none(), "an empty meter");
        {
            let mut encounter = state.encounter.lock().unwrap();
            apply_message(
                &state,
                &mut encounter,
                hit(1_000, 100),
                false,
                &mut Vec::new(),
            );
        }

        let cleared = save_now(&state).expect("a fight to save");
        assert_eq!(cleared.snapshot.status, MeterStatus::Idle);
        let saved = rows(&store, &keeper);
        assert_eq!(saved.len(), 1, "{saved:?}");
        assert_eq!((saved[0].boss_name.as_str(), saved[0].cleared), ("", false));

        // A kill the meter kept on its own is not kept a second time, even if saved by hand.
        burst(&state, kill(50_000));
        assert!(save_now(&state).is_some());
        let saved = rows(&store, &keeper);
        assert_eq!(saved.len(), 2, "{saved:?}");
        assert!(saved[0].cleared);
    }

    /// Replays the recording `NEHA_TRACE` names into a database of its own, which a replay
    /// is otherwise never given, and prints what was saved.
    #[test]
    #[ignore = "needs a recording: NEHA_TRACE=<capture.jsonl> cargo test recording -- --ignored --nocapture"]
    fn recording_saves_its_boss_fights_when_a_replay_may_write() {
        let scratch = Scratch::new("recording");
        let (events, incoming) = mpsc::channel();
        let capture = live::CaptureHealth::default();
        let mode = live::start(
            std::env::temp_dir(),
            Arc::new(AtomicBool::new(false)),
            Arc::new(AtomicBool::new(true)),
            events,
            capture.clone(),
        );
        assert!(matches!(mode, live::Mode::Replay(_)), "{mode:?}");
        let replay = AppState::new(EncounterOrigin::Replay, Some(capture));
        let (state, store, keeper) = saving(replay, &scratch, true);
        run_feed(&state, &incoming, UNPACED, |_| {});

        let mut saved = rows(&store, &keeper);
        saved.reverse();
        println!("rows: {}", saved.len());
        for row in saved {
            println!("{}", serde_json::to_string(&row).unwrap());
            let loaded = store.load(row.id).unwrap();
            let snapshot: serde_json::Value = serde_json::from_str(loaded.snapshot.get()).unwrap();
            println!(
                "  total_damage={} total_boss_damage={} duration_ms={} started_at_ms={} map={}",
                snapshot["total_damage"],
                snapshot["total_boss_damage"],
                snapshot["duration_ms"],
                snapshot["started_at_ms"],
                snapshot["map"]
            );
            println!(
                "  ping_ms={} energy={}",
                snapshot["ping_ms"], snapshot["energy"]
            );
            for player in snapshot["players"].as_array().unwrap() {
                let fields = [
                    "damage",
                    "hits",
                    "dot_hits",
                    "perfect_hits",
                    "double_hits",
                    "parried_hits",
                    "evaded_hits",
                    "healing",
                    "hps",
                    "deaths",
                    "damage_taken",
                    "hits_taken",
                    "evaded_hits_taken",
                    "absorbed_damage",
                    "healing_received",
                    "absorbed_given",
                    "control_ms",
                    "rdps_damage_given",
                    "rdps_damage_received",
                    "rdps_unvalued_damage",
                ];
                let stats: Vec<String> = fields
                    .iter()
                    .map(|field| format!("{field}={}", player[field]))
                    .collect();
                println!("  {} {}", player["player"]["name"], stats.join(" "));
            }
            let kept: u64 = snapshot["players"]
                .as_array()
                .unwrap()
                .iter()
                .map(|player| {
                    player["damage"].as_u64().unwrap()
                        - player["rdps_damage_received"].as_u64().unwrap()
                        + player["rdps_damage_given"].as_u64().unwrap()
                })
                .sum();
            assert_eq!(Some(kept), snapshot["total_damage"].as_u64());
            if std::env::var_os("NEHA_LEDGER").is_some() {
                let ledger_keys = [
                    "taken_skills",
                    "shields",
                    "heal_skills",
                    "effects",
                    "deaths",
                    "shields_given",
                    "controls",
                    "rdps_given",
                    "rdps_received",
                    "rdps_unvalued",
                    "rdps_skills",
                ];
                for player in snapshot["players"].as_array().unwrap() {
                    let mut shown = serde_json::Map::new();
                    for key in ledger_keys.iter().chain(&["player"]) {
                        shown.insert((*key).to_owned(), player[*key].clone());
                    }
                    println!("LEDGER player {}", serde_json::Value::Object(shown));
                }
                for key in [
                    "enemy_skills",
                    "boss_effects",
                    "deaths",
                    "interrupts",
                    "local_casts",
                ] {
                    println!("LEDGER {key} {}", snapshot[key]);
                }
            }
        }
    }

    const AULDOR_CODE: u32 = 2_320_218;
    const MINION_CODE: u32 = 2_400_034;
    const AULDOR_ACTOR: u32 = 700;
    const MINION: u32 = 701;
    const OTHER_MINION: u32 = 702;
    const NEVER_SPAWNED: u32 = 703;
    const NAMELESS_PLAYER: u32 = 704;

    fn spawned(actor_id: u32, npc_code: u32, boss: bool) -> (u64, CombatRecord) {
        let (timestamp_ms, CombatRecord::Spawn(spawn)) = dummy_spawn(actor_id) else {
            unreachable!()
        };
        let spawn = SpawnRecord {
            npc_code,
            boss,
            ..spawn
        };
        (timestamp_ms, CombatRecord::Spawn(spawn))
    }

    /// The same record with a skill no class has, as a monster uses.
    fn of_a_monster((timestamp_ms, record): (u64, CombatRecord)) -> (u64, CombatRecord) {
        let CombatRecord::Damage(record) = record else {
            unreachable!()
        };
        let record = DamageRecord {
            skill_id: 1_200_345,
            raw_skill_id: 1_200_345,
            ..record
        };
        (timestamp_ms, CombatRecord::Damage(record))
    }

    #[test]
    fn boss_and_monsters_get_no_row_whatever_they_do_and_a_nameless_player_keeps_its_own() {
        let state = state(EncounterOrigin::Live, NEVER);
        let updates = decoded(
            &state,
            true,
            vec![
                identity(NEHA, "Neha", true),
                identity(KAEL, "Kael", false),
                spawned(AULDOR_ACTOR, AULDOR_CODE, true),
                spawned(MINION, MINION_CODE, false),
                spawned(OTHER_MINION, MINION_CODE, false),
                damage(1_000, NEHA, AULDOR_ACTOR, 400),
                damage(1_100, KAEL, AULDOR_ACTOR, 300),
                of_a_monster(damage(1_200, AULDOR_ACTOR, AULDOR_ACTOR, 5_000)),
                of_a_monster(damage(1_300, MINION, OTHER_MINION, 700)),
                of_a_monster(damage(1_400, AULDOR_ACTOR, MINION, 900)),
                of_a_monster(avoided(1_500, MINION, OTHER_MINION)),
                of_a_monster(damage(1_600, NEVER_SPAWNED, MINION, 250)),
                damage(1_700, MINION, OTHER_MINION, 60),
                damage(1_800, NAMELESS_PLAYER, AULDOR_ACTOR, 50),
                damage(2_000, NEHA, AULDOR_ACTOR, 100),
            ],
        );

        let shown = serde_json::to_value(updates.last().unwrap()).unwrap();
        let rows: Vec<(&str, u64)> = shown["players"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| {
                (
                    row["player"]["name"].as_str().unwrap(),
                    row["damage"].as_u64().unwrap(),
                )
            })
            .collect();
        assert_eq!(rows, [("Neha", 500), ("Kael", 300), ("#704", 50)]);
        assert_eq!(shown["boss"]["name"], "Divine Auldor");
        assert_eq!(shown["total_damage"], 850);
    }

    #[test]
    fn ping_and_energy_reach_the_snapshot_without_opening_a_fight() {
        let state = state(EncounterOrigin::Live, NEVER);
        let mut updates = Vec::new();
        {
            let mut encounter = state.encounter.lock().unwrap();
            let ping = apply_message(
                &state,
                &mut encounter,
                combat::FeedMessage::Latency {
                    timestamp_ms: 1_000,
                    ping_ms: 24,
                },
                false,
                &mut updates,
            );
            assert!(ping.changed);
            let energy = apply_message(
                &state,
                &mut encounter,
                combat::FeedMessage::Energy {
                    timestamp_ms: 1_001,
                    energy: 750,
                    energy_bonus: 250,
                },
                false,
                &mut updates,
            );
            assert!(energy.changed);
        }
        let update = state.update(&state.encounter.lock().unwrap());
        assert_eq!(update.ping_ms, Some(24));
        assert_eq!((update.energy, update.energy_bonus), (Some(750), Some(250)));
        assert_eq!(update.snapshot.status, MeterStatus::Idle);
        assert!(update.snapshot.players.is_empty());
    }
}
