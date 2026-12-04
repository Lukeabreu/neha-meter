mod combat;
mod encounter;
mod live;
mod logging;

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use encounter::Encounter;
use neha_core::{
    CombatEvent, EncounterOrigin, EncounterSnapshot, HitPosition, Player, Skill, TargetKind,
};
use serde::Serialize;
use tauri::{
    AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, WebviewWindow, WindowEvent,
    menu::{CheckMenuItem, Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};

const METER_WINDOW: &str = "main";
const LOGS_WINDOW: &str = "logs";
const MINI_METER_SIZE: (f64, f64) = (1280.0, 200.0);
const DEMO_TICK_MS: u64 = 200;
const DEMO_HEARTBEAT_TICKS: u64 = 150;
const DEMO_LOCAL_PLAYER: &str = "Neha";
// Bursts of hits are folded into one snapshot per interval; the first hit after a quiet
// spell is still emitted at once.
const FEED_MIN_INTERVAL: Duration = Duration::from_millis(100);

struct AppState {
    encounter: Mutex<Encounter>,
    local_player: Mutex<Option<String>>,
    paused: AtomicBool,
    generation: AtomicU64,
}

impl AppState {
    fn new(origin: EncounterOrigin) -> Self {
        let local_player = (origin == EncounterOrigin::Demo).then(|| DEMO_LOCAL_PLAYER.to_owned());
        Self {
            encounter: Mutex::new(Encounter::new(origin)),
            local_player: Mutex::new(local_player),
            paused: AtomicBool::new(false),
            generation: AtomicU64::new(0),
        }
    }

    fn update(&self, encounter: &Encounter) -> MeterUpdate {
        MeterUpdate {
            snapshot: encounter.snapshot(now_ms()),
            local_player: self
                .local_player
                .lock()
                .map_or(None, |local_player| local_player.clone()),
            ended: encounter.ended(),
        }
    }
}

/// What the frontend receives: the encounter, the name its "you" row is matched by, and
/// whether the fight is over, which is what stops the windows' clocks.
#[derive(Debug, Clone, Serialize)]
struct MeterUpdate {
    #[serde(flatten)]
    snapshot: EncounterSnapshot,
    local_player: Option<String>,
    ended: bool,
}

#[derive(Debug)]
struct DemoEncounter {
    tick: u64,
}

impl DemoEncounter {
    fn next_events(&mut self) -> Vec<CombatEvent> {
        self.tick = self.tick.wrapping_add(1);
        let now = now_ms();
        let players = demo_players();
        let skills = demo_skills();
        let first = (self.tick as usize - 1) % players.len();
        let mut events = vec![demo_damage(
            now,
            players[first].clone(),
            skills[first].clone(),
            self.tick,
        )];

        if self.tick.is_multiple_of(3) {
            let second = (first + 1) % players.len();
            events.push(demo_damage(
                now,
                players[second].clone(),
                skills[second].clone(),
                self.tick + 5,
            ));
        }
        events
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
fn toggle_pause(state: tauri::State<'_, AppState>) -> bool {
    let paused = !state.paused.fetch_xor(true, Ordering::Relaxed);
    log::info!("toggle_pause: paused={paused}");
    paused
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
        let mut demo = DemoEncounter { tick: 0 };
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
                demo = DemoEncounter { tick: 0 };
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
                for event in demo.next_events() {
                    encounter.apply(event);
                }
                state.update(&encounter)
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
            let applied = run_feed(
                &app.state::<AppState>(),
                &incoming,
                encounter::IDLE,
                FEED_MIN_INTERVAL,
                |update| {
                    let emitted = app.emit("encounter-update", update);
                    match (&emitted, emit_failing) {
                        (Err(error), false) => log::warn!("combat feed: emit failed: {error}"),
                        (Ok(()), true) => log::info!("combat feed: emit recovered"),
                        _ => {}
                    }
                    emit_failing = emitted.is_err();
                },
            );
            log::info!("combat feed: capture ended, events applied={applied}");
        });
    if let Err(error) = spawned {
        log::error!("combat feed: thread did not start: {error}");
    }
}

/// Applies what the capture decodes until the capture goes away, handing `emit` every
/// state the windows should show. Returns how many hits were counted.
fn run_feed(
    state: &AppState,
    incoming: &mpsc::Receiver<combat::FeedMessage>,
    idle: Duration,
    min_interval: Duration,
    mut emit: impl FnMut(MeterUpdate),
) -> u64 {
    let mut applied: u64 = 0;
    let mut quiet_at: Option<Instant> = None;
    loop {
        let received = match quiet_at {
            Some(deadline) => {
                incoming.recv_timeout(deadline.saturating_duration_since(Instant::now()))
            }
            None => incoming
                .recv()
                .map_err(|_| mpsc::RecvTimeoutError::Disconnected),
        };
        let first = match received {
            Ok(first) => first,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                quiet_at = None;
                if let Some(update) = end_encounter(state) {
                    log::info!("combat feed: encounter ended after {idle:?} without a hit");
                    emit(update);
                }
                continue;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        };

        let mut events = Vec::new();
        for message in std::iter::once(first).chain(incoming.try_iter()) {
            match message {
                combat::FeedMessage::Events(batch) => events.extend(batch),
                combat::FeedMessage::LocalPlayer(name) => {
                    if let Ok(mut local_player) = state.local_player.lock() {
                        *local_player = Some(name);
                    }
                }
            }
        }
        if !events.is_empty() {
            quiet_at = Some(Instant::now() + idle);
        }
        // Hits dropped by a pause still show the fight is going on, so they are observed
        // either way and only the counting is skipped.
        let paused = state.paused.load(Ordering::Relaxed);
        let mut updates = Vec::new();
        {
            let Ok(mut encounter) = state.encounter.lock() else {
                log::error!("combat feed: meter lock is poisoned, feed stopped");
                return applied;
            };
            for event in events {
                if encounter.observe(event.timestamp_ms) {
                    log::info!("combat feed: new encounter, previous one cleared");
                    // The windows restart their clocks on the idle-to-active change, so
                    // they are shown the cleared meter before the first new hit.
                    updates.push(state.update(&encounter));
                }
                if !paused {
                    encounter.apply(event);
                    applied += 1;
                }
            }
            if !paused {
                updates.push(state.update(&encounter));
            }
        }
        if updates.is_empty() {
            continue;
        }
        for update in updates {
            emit(update);
        }
        thread::sleep(min_interval);
    }
    // No hit can follow a capture that is gone, so there is nothing to wait for.
    if let Some(update) = end_encounter(state) {
        log::info!("combat feed: encounter ended with the capture");
        emit(update);
    }
    applied
}

fn end_encounter(state: &AppState) -> Option<MeterUpdate> {
    let mut encounter = state.encounter.lock().ok()?;
    encounter.end().then(|| state.update(&encounter))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    logging::install_panic_hook();
    tauri::Builder::default()
        .plugin(logging::plugin())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .setup(|app| {
            logging::log_startup(app);
            let record = Arc::new(AtomicBool::new(false));
            let show_others = Arc::new(AtomicBool::new(false));
            // The capture thread may decode events before the meter state exists, so
            // they wait in the channel until the feed thread starts.
            let (events, incoming) = mpsc::channel();
            let mode = live::start(
                app.path().app_log_dir()?,
                record.clone(),
                show_others.clone(),
                events,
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
            app.manage(AppState::new(origin));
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
            reset_meter,
            toggle_pause,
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
    use neha_core::MeterStatus;

    use super::*;

    const NEVER: Duration = Duration::from_secs(3_600);
    const SOON: Duration = Duration::from_millis(30);

    fn hit(timestamp_ms: u64, damage: u64) -> combat::FeedMessage {
        let [player, ..] = demo_players();
        let [skill, ..] = demo_skills();
        combat::FeedMessage::Events(vec![CombatEvent {
            damage,
            ..demo_damage(timestamp_ms, player, skill, 1)
        }])
    }

    /// (status, total damage, ended) of each update, in the order the windows get them.
    fn feed(
        state: &AppState,
        idle: Duration,
        send: impl FnOnce(mpsc::Sender<combat::FeedMessage>, mpsc::Receiver<bool>) + Send,
    ) -> Vec<(MeterStatus, u64, bool)> {
        let (sender, incoming) = mpsc::channel();
        let (ended, seen_ended) = mpsc::channel();
        let mut updates = Vec::new();
        thread::scope(|scope| {
            scope.spawn(move || send(sender, seen_ended));
            run_feed(state, &incoming, idle, Duration::ZERO, |update| {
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

    fn wait_for_end(seen_ended: &mpsc::Receiver<bool>) {
        while !seen_ended.recv().expect("the feed ended the encounter") {}
    }

    #[test]
    fn quiet_spell_ends_the_encounter_and_the_next_hit_starts_another() {
        let state = AppState::new(EncounterOrigin::Live);
        let updates = feed(&state, SOON, |sender, seen_ended| {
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
        let state = AppState::new(EncounterOrigin::Replay);
        let updates = feed(&state, NEVER, |sender, _| {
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
        let state = AppState::new(EncounterOrigin::Replay);
        let (sender, incoming) = mpsc::channel();
        sender.send(hit(1_000, 100)).unwrap();
        sender.send(hit(1_000 + 60_000, 7)).unwrap();
        sender.send(hit(1_500 + 60_000, 8)).unwrap();
        drop(sender);

        let mut updates = Vec::new();
        run_feed(&state, &incoming, NEVER, Duration::ZERO, |update| {
            updates.push(update)
        });

        let seen: Vec<_> = updates
            .iter()
            .map(|update| (update.snapshot.total_damage, update.ended))
            .collect();
        assert_eq!(seen, [(0, false), (15, false), (15, true)]);
        assert_eq!(updates[2].snapshot.duration_ms, 500);
    }

    #[test]
    fn paused_meter_counts_nothing_and_has_nothing_to_end() {
        let state = AppState::new(EncounterOrigin::Live);
        state.paused.store(true, Ordering::Relaxed);
        let (sender, incoming) = mpsc::channel();
        sender.send(hit(1_000, 100)).unwrap();
        drop(sender);

        let mut updates = Vec::new();
        let applied = run_feed(&state, &incoming, NEVER, Duration::ZERO, |update| {
            updates.push(update)
        });

        assert_eq!(applied, 0);
        assert!(updates.is_empty());
    }

    #[test]
    fn manual_reset_reopens_an_ended_encounter() {
        let state = AppState::new(EncounterOrigin::Live);
        let (sender, incoming) = mpsc::channel();
        sender.send(hit(1_000, 100)).unwrap();
        drop(sender);
        run_feed(&state, &incoming, NEVER, Duration::ZERO, |_| {});
        assert!(state.encounter.lock().unwrap().ended());

        state.encounter.lock().unwrap().reset();
        let update = state.update(&state.encounter.lock().unwrap());
        assert_eq!(update.snapshot.status, MeterStatus::Idle);
        assert!(!update.ended);
    }
}
