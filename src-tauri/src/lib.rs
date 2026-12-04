mod combat;
mod live;
mod logging;

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use neha_core::{
    CombatEvent, EncounterOrigin, EncounterSnapshot, HitPosition, Meter, Player, Skill, TargetKind,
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
    meter: Mutex<Meter>,
    local_player: Mutex<Option<String>>,
    paused: AtomicBool,
    generation: AtomicU64,
}

impl AppState {
    fn new(origin: EncounterOrigin) -> Self {
        let local_player = (origin == EncounterOrigin::Demo).then(|| DEMO_LOCAL_PLAYER.to_owned());
        Self {
            meter: Mutex::new(Meter::new(origin)),
            local_player: Mutex::new(local_player),
            paused: AtomicBool::new(false),
            generation: AtomicU64::new(0),
        }
    }

    fn update(&self, snapshot: EncounterSnapshot) -> MeterUpdate {
        MeterUpdate {
            snapshot,
            local_player: self
                .local_player
                .lock()
                .map_or(None, |local_player| local_player.clone()),
        }
    }
}

/// What the frontend receives: the encounter plus the name its "you" row is matched by.
#[derive(Debug, Clone, Serialize)]
struct MeterUpdate {
    #[serde(flatten)]
    snapshot: EncounterSnapshot,
    local_player: Option<String>,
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
            .meter
            .lock()
            .map(|meter| state.update(meter.snapshot(now_ms())))
            .map_err(|error| error.to_string()),
    )
}

#[tauri::command]
fn reset_meter(state: tauri::State<'_, AppState>) -> Result<MeterUpdate, String> {
    let snapshot = logging::command_result(
        "reset_meter",
        state
            .meter
            .lock()
            .map_err(|error| error.to_string())
            .map(|mut meter| {
                meter.reset();
                state.update(meter.snapshot(now_ms()))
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
    toggle_meter(&app);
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

fn build_tray(app: &tauri::App, mode: &live::Mode, record: Arc<AtomicBool>) -> tauri::Result<()> {
    let status = MenuItem::with_id(app, "mode", mode.label(), false, None::<&str>)?;
    let record_item = CheckMenuItem::with_id(
        app,
        "record-capture",
        "Record Capture",
        *mode == live::Mode::Live,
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
                let Ok(mut meter) = state.meter.lock() else {
                    if !lock_poisoned {
                        log::error!("demo feed: meter lock is poisoned, feed stopped");
                    }
                    lock_poisoned = true;
                    continue;
                };
                for event in demo.next_events() {
                    meter.apply(event);
                }
                state.update(meter.snapshot(now_ms()))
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
            let mut applied: u64 = 0;
            log::info!("combat feed started");
            while let Ok(first) = incoming.recv() {
                let state = app.state::<AppState>();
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
                if state.paused.load(Ordering::Relaxed) {
                    continue;
                }
                let snapshot = {
                    let Ok(mut meter) = state.meter.lock() else {
                        log::error!("combat feed: meter lock is poisoned, feed stopped");
                        return;
                    };
                    applied += events.len() as u64;
                    for event in events {
                        meter.apply(event);
                    }
                    state.update(meter.snapshot(now_ms()))
                };
                let emitted = app.emit("encounter-update", snapshot);
                match (&emitted, emit_failing) {
                    (Err(error), false) => log::warn!("combat feed: emit failed: {error}"),
                    (Ok(()), true) => log::info!("combat feed: emit recovered"),
                    _ => {}
                }
                emit_failing = emitted.is_err();
                thread::sleep(FEED_MIN_INTERVAL);
            }
            log::info!("combat feed: capture ended, events applied={applied}");
        });
    if let Err(error) = spawned {
        log::error!("combat feed: thread did not start: {error}");
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    logging::install_panic_hook();
    tauri::Builder::default()
        .plugin(logging::plugin())
        .setup(|app| {
            logging::log_startup(app);
            let record = Arc::new(AtomicBool::new(false));
            // The capture thread may decode events before the meter state exists, so
            // they wait in the channel until the feed thread starts.
            let (events, incoming) = mpsc::channel();
            let mode = live::start(app.path().app_log_dir()?, record.clone(), events);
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
            build_tray(app, &mode, record)?;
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
