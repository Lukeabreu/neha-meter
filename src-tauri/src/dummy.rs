//! Timed runs on a training dummy. A run counts the local player's own hits only, ends
//! by its own clock instead of the encounter's, and is compared with the best and the
//! last run of the same character and length, which are kept in a file.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    time::Duration,
};

use serde::{Deserialize, Serialize};

pub const LENGTHS_S: [u32; 4] = [60, 120, 180, 300];
const OPEN_KEY: &str = "open";
const LABEL_CHARS: usize = 80;
// The damage dealt by the end of each second is kept for this much of a run.
const CURVE_SECONDS: usize = 3_600;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// A hit of the local player on a training dummy starts a run.
    pub auto: bool,
    /// `None` for a run without a time limit.
    pub length_s: Option<u32>,
    /// Typed by the user and stored with the runs that start after it.
    pub label: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            auto: true,
            length_s: Some(60),
            label: String::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timing {
    /// This long without a hit ends a run: cancelled when it had time left.
    pub idle: Duration,
    /// How long the player has to stop after a run before a hit starts the next, so the
    /// hits that go on past the end of a timed run do not open one of their own.
    pub rest: Duration,
    /// A run without a limit shorter than this is cancelled: one hit is not a pace.
    pub shortest_open: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            idle: Duration::from_secs(10),
            rest: Duration::from_secs(5),
            shortest_open: Duration::from_secs(10),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RunState {
    Running,
    Finished,
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CancelReason {
    /// The hits of a timed run stopped before its time was up.
    Idle,
    /// A run without a limit ended before it was long enough to tell a pace.
    TooShort,
    MapChange,
    /// Runs were switched off while this one was under way.
    TurnedOff,
}

/// What the windows are told about the run on screen.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RunView {
    pub state: RunState,
    pub run_id: String,
    pub length_s: Option<u32>,
    pub elapsed_s: f64,
    /// `None` for a run without a time limit.
    pub left_s: Option<f64>,
    pub label: String,
    /// No effect cast by another player was on the local player during the run.
    pub clean: bool,
    pub dps: f64,
    /// While running: how far ahead of the best run at the same elapsed time, in percent.
    pub pace_pct: Option<f64>,
    /// Once finished: the change against the best and against the previous run.
    pub vs_best_pct: Option<f64>,
    pub vs_last_pct: Option<f64>,
    pub new_best: bool,
    /// The runs this one is compared with, as they stood before it.
    pub best_dps: Option<f64>,
    pub last_dps: Option<f64>,
    /// `None` unless the run was cancelled.
    pub cancel_reason: Option<CancelReason>,
    /// The run is kept and compared: false while the character is not known, and in a
    /// replay or the demo.
    pub stored: bool,
}

/// The best and the last run the next run would be compared with.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Records {
    pub character: Option<String>,
    pub length_s: Option<u32>,
    pub best_dps: Option<f64>,
    pub last_dps: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Record {
    run_id: String,
    ended_at_ms: u64,
    duration_ms: u64,
    damage: u64,
    dps: f64,
    label: String,
    clean: bool,
    // The damage dealt by the end of each second of the run.
    curve: Vec<u64>,
}

impl Record {
    /// The damage the run had dealt this far in; past its end, what its pace would have.
    fn damage_by(&self, elapsed_ms: u64) -> f64 {
        if elapsed_ms >= self.duration_ms {
            return self.dps * elapsed_ms as f64 / 1_000.0;
        }
        let second = (elapsed_ms / 1_000) as usize;
        let at = |index: usize| self.curve.get(index).copied().unwrap_or(self.damage) as f64;
        let before = if second == 0 { 0.0 } else { at(second - 1) };
        before + (at(second) - before) * (elapsed_ms % 1_000) as f64 / 1_000.0
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    best: Option<Record>,
    last: Option<Record>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    settings: Settings,
    // By character, then by length in seconds or `open`.
    runs: BTreeMap<String, BTreeMap<String, Kept>>,
}

#[derive(Debug, Clone)]
struct Run {
    id: String,
    character: Option<String>,
    length_ms: Option<u64>,
    label: String,
    started_ms: u64,
    last_hit_ms: u64,
    damage: u64,
    curve: Vec<u64>,
    clean: bool,
    state: RunState,
    cancel: Option<CancelReason>,
    // Set when the run ends: how long it counts as, and what it was compared with.
    duration_ms: u64,
    compared: Kept,
    new_best: bool,
}

impl Run {
    fn length_s(&self) -> Option<u32> {
        self.length_ms
            .map(|length| u32::try_from(length / 1_000).unwrap_or(u32::MAX))
    }

    fn deadline_ms(&self, timing: &Timing) -> u64 {
        let idle = self.last_hit_ms.saturating_add(millis(timing.idle));
        match self.length_ms {
            Some(length) => idle.min(self.started_ms.saturating_add(length)),
            None => idle,
        }
    }

    fn count(&mut self, timestamp_ms: u64, damage: u64) {
        let second = (timestamp_ms.saturating_sub(self.started_ms) / 1_000) as usize;
        self.fill_curve(second);
        self.damage = self.damage.saturating_add(damage);
        self.last_hit_ms = self.last_hit_ms.max(timestamp_ms);
    }

    fn fill_curve(&mut self, seconds: usize) {
        while self.curve.len() < seconds.min(CURVE_SECONDS) {
            self.curve.push(self.damage);
        }
    }
}

/// What becomes of a hit while runs are on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Routed {
    /// Not a run's business: the encounter takes it as it always did.
    Pass,
    /// Kept off the meter: somebody else's while a run lasts, or the local player's own
    /// on a dummy between two runs.
    LeftOut,
    /// The first hit of a run, which the meter starts over for.
    Start,
    /// One more hit of the running run.
    Count,
}

/// One hit, as far as a run cares.
#[derive(Debug, Clone, Copy)]
pub struct Blow {
    pub timestamp_ms: u64,
    pub own: bool,
    pub on_dummy: bool,
    /// Not a tick of damage over time, which goes on after the player stopped.
    pub direct: bool,
    /// The target avoided the hit: it neither starts a run nor is one more hit of one.
    pub avoided: bool,
    /// `None` when the meter does not count the hit, as while paused.
    pub damage: Option<u64>,
}

pub struct Runs {
    settings: Settings,
    timing: Timing,
    kept: BTreeMap<String, BTreeMap<String, Kept>>,
    path: Option<PathBuf>,
    character: Option<String>,
    outside_buffed: bool,
    run: Option<Run>,
    // The newest time the capture told of.
    clock_ms: u64,
    last_direct_ms: Option<u64>,
    started: u64,
    // A replay has no clock beyond its own times.
    wall_clock: bool,
    keeps: bool,
}

impl Runs {
    pub fn new(wall_clock: bool, timing: Timing) -> Self {
        Self {
            settings: Settings::default(),
            timing,
            kept: BTreeMap::new(),
            path: None,
            character: None,
            outside_buffed: false,
            run: None,
            clock_ms: 0,
            last_direct_ms: None,
            started: 0,
            wall_clock,
            keeps: true,
        }
    }

    /// Runs of a replay or of the demo are shown, and neither kept nor compared with the
    /// user's own.
    pub fn without_records(mut self) -> Self {
        self.keeps = false;
        self
    }

    /// Reads the settings and the kept runs from `path`, where changes are written from
    /// now on.
    pub fn open(&mut self, path: PathBuf) {
        match std::fs::read(&path) {
            Ok(bytes) => match serde_json::from_slice::<Saved>(&bytes) {
                Ok(saved) => {
                    log::info!(
                        "dummy runs: read {} with runs of {} characters",
                        path.display(),
                        saved.runs.len()
                    );
                    self.settings = saved.settings;
                    if !valid_length(self.settings.length_s) {
                        self.settings.length_s = Settings::default().length_s;
                    }
                    self.kept = saved.runs;
                }
                Err(error) => {
                    log::warn!("dummy runs: {} is not readable: {error}", path.display());
                }
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                log::info!("dummy runs: none kept yet at {}", path.display());
            }
            Err(error) => log::warn!("dummy runs: {} is not readable: {error}", path.display()),
        }
        self.path = Some(path);
    }

    fn save(&self) {
        let Some(path) = &self.path else {
            return;
        };
        if let Err(error) = write(path, &self.settings, &self.kept) {
            log::warn!("dummy runs: {} was not written: {error}", path.display());
        }
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// Turning runs off cancels the one under way. Returns whether one was.
    pub fn set_auto(&mut self, auto: bool) -> bool {
        self.settings.auto = auto;
        self.save();
        !auto && self.abandon(CancelReason::TurnedOff)
    }

    /// The length of the runs that start from now on; `None` for no limit.
    pub fn set_length(&mut self, length_s: Option<u32>) -> Result<(), String> {
        if !valid_length(length_s) {
            return Err(format!(
                "a run lasts one of {LENGTHS_S:?} seconds or has no limit, not {length_s:?}"
            ));
        }
        self.settings.length_s = length_s;
        self.save();
        Ok(())
    }

    pub fn set_label(&mut self, label: &str) {
        self.settings.label = label.trim().chars().take(LABEL_CHARS).collect();
        self.save();
    }

    pub fn set_character(&mut self, name: String) {
        self.character = Some(name);
    }

    pub fn set_outside_buffed(&mut self, on: bool) {
        self.outside_buffed = on;
        if on && let Some(run) = self.running_mut() {
            run.clean = false;
        }
    }

    pub fn records(&self) -> Records {
        let kept = self.kept(self.character.as_deref(), self.settings.length_s);
        Records {
            character: self.character.clone(),
            length_s: self.settings.length_s,
            best_dps: kept.and_then(|kept| kept.best.as_ref()).map(|run| run.dps),
            last_dps: kept.and_then(|kept| kept.last.as_ref()).map(|run| run.dps),
        }
    }

    fn kept(&self, character: Option<&str>, length_s: Option<u32>) -> Option<&Kept> {
        self.kept
            .get(character.filter(|_| self.keeps)?)?
            .get(&length_key(length_s))
    }

    pub fn running(&self) -> bool {
        self.run
            .as_ref()
            .is_some_and(|run| run.state == RunState::Running)
    }

    fn running_mut(&mut self) -> Option<&mut Run> {
        self.run
            .as_mut()
            .filter(|run| run.state == RunState::Running)
    }

    /// Says what becomes of a hit, counting it when it is the running run's. `busy` when
    /// a boss fight is under way, which no run starts over.
    pub fn route(&mut self, blow: Blow, busy: bool) -> Routed {
        if !self.settings.auto {
            return Routed::Pass;
        }
        let direct = blow.direct && blow.own && blow.on_dummy && !blow.avoided;
        let rested = self.last_direct_ms.is_none_or(|last| {
            u128::from(blow.timestamp_ms.saturating_sub(last)) >= self.timing.rest.as_millis()
        });
        if direct && blow.damage.is_some() {
            self.last_direct_ms = Some(blow.timestamp_ms);
        }
        if let Some(run) = self.running_mut() {
            return match (blow.own, blow.on_dummy, blow.damage) {
                (false, ..) | (true, true, None) => Routed::LeftOut,
                (true, false, _) => Routed::Pass,
                (true, true, Some(_)) if blow.avoided => Routed::Pass,
                (true, true, Some(damage)) => {
                    run.count(blow.timestamp_ms, damage);
                    Routed::Count
                }
            };
        }
        if !(blow.own && blow.on_dummy) || busy {
            return Routed::Pass;
        }
        if direct && rested && blow.damage.is_some() {
            Routed::Start
        } else {
            Routed::LeftOut
        }
    }

    /// Opens a run with its first hit.
    pub fn start(&mut self, timestamp_ms: u64, damage: u64) {
        self.started += 1;
        let mut run = Run {
            id: format!("{timestamp_ms:x}-{}", self.started),
            character: self.character.clone(),
            length_ms: self
                .settings
                .length_s
                .map(|length| u64::from(length) * 1_000),
            label: self.settings.label.clone(),
            started_ms: timestamp_ms,
            last_hit_ms: timestamp_ms,
            damage: 0,
            curve: Vec::new(),
            clean: !self.outside_buffed,
            state: RunState::Running,
            cancel: None,
            duration_ms: 0,
            compared: Kept::default(),
            new_best: false,
        };
        run.count(timestamp_ms, damage);
        log::info!(
            "dummy run {} started: character={:?} length_s={:?} label={:?} clean={}",
            run.id,
            run.character,
            run.length_s(),
            run.label,
            run.clean
        );
        self.clock_ms = self.clock_ms.max(timestamp_ms);
        self.run = Some(run);
    }

    /// When the running run ends unless another hit comes.
    pub fn deadline_ms(&self) -> Option<u64> {
        let run = self.run.as_ref().filter(|_| self.running())?;
        Some(run.deadline_ms(&self.timing))
    }

    /// How far the deadline is from the newest time the capture told of.
    pub fn due_in(&self) -> Option<Duration> {
        self.deadline_ms()
            .map(|deadline| Duration::from_millis(deadline.saturating_sub(self.clock_ms)))
    }

    /// Moves the clock, ending the running run when its time is up or it went idle.
    /// Returns when it ended.
    pub fn advance(&mut self, timestamp_ms: u64) -> Option<u64> {
        self.clock_ms = self.clock_ms.max(timestamp_ms);
        let deadline = self.deadline_ms()?;
        if self.clock_ms < deadline {
            return None;
        }
        let timing = self.timing;
        let run = self.running_mut()?;
        let hitting_ms = run.last_hit_ms.saturating_sub(run.started_ms);
        let finished_ms = match run.length_ms {
            Some(length) => (deadline == run.started_ms.saturating_add(length)).then_some(length),
            None => (hitting_ms >= millis(timing.shortest_open)).then_some(hitting_ms),
        };
        match finished_ms {
            Some(duration_ms) => self.finish(duration_ms, deadline),
            None => {
                run.state = RunState::Cancelled;
                run.cancel = Some(match run.length_ms {
                    Some(_) => CancelReason::Idle,
                    None => CancelReason::TooShort,
                });
                run.duration_ms = hitting_ms;
                log::info!(
                    "dummy run {} cancelled: no hit for {:?} after {hitting_ms} ms, damage={}",
                    run.id,
                    timing.idle,
                    run.damage
                );
            }
        }
        Some(deadline)
    }

    /// Cancels the running run for `reason`. Returns whether one ran.
    pub fn abandon(&mut self, reason: CancelReason) -> bool {
        let Some(run) = self.running_mut() else {
            return false;
        };
        run.state = RunState::Cancelled;
        run.cancel = Some(reason);
        run.duration_ms = run.last_hit_ms.saturating_sub(run.started_ms);
        log::info!("dummy run {} cancelled: {reason:?}", run.id);
        true
    }

    /// Takes the run off the screen, whatever its state.
    pub fn clear(&mut self) {
        if let Some(run) = self.running_mut() {
            log::info!("dummy run {}: the meter was cleared under it", run.id);
        }
        self.run = None;
    }

    fn finish(&mut self, duration_ms: u64, ended_at_ms: u64) {
        let character = self.character.clone();
        let Some(run) = self.running_mut() else {
            return;
        };
        run.state = RunState::Finished;
        run.duration_ms = duration_ms;
        run.fill_curve(duration_ms.div_ceil(1_000) as usize);
        // The name may have come while the run was under way.
        run.character = run.character.take().or(character);
        let record = Record {
            run_id: run.id.clone(),
            ended_at_ms,
            duration_ms,
            damage: run.damage,
            dps: dps(run.damage, duration_ms),
            label: run.label.clone(),
            clean: run.clean,
            curve: run.curve.clone(),
        };
        let run = run.clone();
        if !self.keeps {
            log::info!(
                "dummy run {} finished: dps={:.0}, not kept, this is no live session",
                run.id,
                record.dps
            );
            return;
        }
        let Some(character) = run.character.clone() else {
            log::info!(
                "dummy run {} finished: dps={:.0}, not kept, the character is not known",
                run.id,
                record.dps
            );
            return;
        };
        let kept = self
            .kept
            .entry(character)
            .or_default()
            .entry(length_key(run.length_s()))
            .or_default();
        let compared = kept.clone();
        // A run another player buffed is no mark for the clean ones to chase.
        let new_best = run.clean
            && compared
                .best
                .as_ref()
                .is_none_or(|best| record.dps > best.dps);
        log::info!(
            "dummy run {} finished: damage={} duration_ms={duration_ms} dps={:.0} clean={} new_best={new_best} best={:?} last={:?}",
            run.id,
            record.damage,
            record.dps,
            record.clean,
            compared.best.as_ref().map(|best| best.dps),
            compared.last.as_ref().map(|last| last.dps)
        );
        if new_best {
            kept.best = Some(record.clone());
        }
        kept.last = Some(record);
        if let Some(run) = self.run.as_mut() {
            run.compared = compared;
            run.new_best = new_best;
        }
        self.save();
    }

    /// The run on screen at wall time `now_ms`.
    pub fn view(&self, now_ms: u64) -> Option<RunView> {
        let run = self.run.as_ref()?;
        let running = run.state == RunState::Running;
        let kept = if running {
            self.kept(
                run.character.as_deref().or(self.character.as_deref()),
                run.length_s(),
            )
        } else {
            Some(&run.compared)
        };
        let best = kept.and_then(|kept| kept.best.as_ref());
        let last = kept.and_then(|kept| kept.last.as_ref());
        let elapsed_ms = if running {
            let clock = if self.wall_clock {
                self.clock_ms.max(now_ms)
            } else {
                self.clock_ms
            };
            let elapsed = clock.saturating_sub(run.started_ms);
            run.length_ms.map_or(elapsed, |length| elapsed.min(length))
        } else {
            run.duration_ms
        };
        let run_dps = dps(run.damage, elapsed_ms);
        let against = |other: Option<&Record>| {
            other
                .filter(|_| run.state == RunState::Finished)
                .and_then(|other| percent(run_dps, other.dps))
        };
        Some(RunView {
            state: run.state,
            run_id: run.id.clone(),
            length_s: run.length_s(),
            elapsed_s: elapsed_ms as f64 / 1_000.0,
            left_s: run
                .length_ms
                .map(|length| length.saturating_sub(elapsed_ms) as f64 / 1_000.0),
            label: run.label.clone(),
            clean: run.clean,
            dps: run_dps,
            pace_pct: best
                .filter(|_| running)
                .and_then(|best| percent(run.damage as f64, best.damage_by(elapsed_ms))),
            vs_best_pct: against(best),
            vs_last_pct: against(last),
            new_best: run.new_best,
            best_dps: best.map(|best| best.dps),
            last_dps: last.map(|last| last.dps),
            cancel_reason: run.cancel,
            stored: self.keeps && (run.character.is_some() || self.character.is_some()),
        })
    }
}

fn valid_length(length_s: Option<u32>) -> bool {
    length_s.is_none_or(|length| LENGTHS_S.contains(&length))
}

fn length_key(length_s: Option<u32>) -> String {
    length_s.map_or_else(|| OPEN_KEY.to_owned(), |length| length.to_string())
}

fn millis(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

// Over at least a second, as the meter's own rate is.
fn dps(damage: u64, duration_ms: u64) -> f64 {
    damage as f64 * 1_000.0 / duration_ms.max(1_000) as f64
}

fn percent(value: f64, against: f64) -> Option<f64> {
    (against > 0.0).then(|| (value / against - 1.0) * 100.0)
}

// Written beside the file first, so a crash half way leaves the old one whole.
fn write(
    path: &Path,
    settings: &Settings,
    kept: &BTreeMap<String, BTreeMap<String, Kept>>,
) -> std::io::Result<()> {
    #[derive(Serialize)]
    struct Saving<'a> {
        settings: &'a Settings,
        runs: &'a BTreeMap<String, BTreeMap<String, Kept>>,
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let json = serde_json::to_vec_pretty(&Saving {
        settings,
        runs: kept,
    })?;
    let beside = path.with_extension("json.tmp");
    std::fs::write(&beside, json)?;
    std::fs::rename(&beside, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn runs() -> Runs {
        let mut runs = Runs::new(false, Timing::default());
        runs.set_character("Neha".to_owned());
        runs
    }

    fn own(timestamp_ms: u64, damage: u64) -> Blow {
        Blow {
            timestamp_ms,
            own: true,
            on_dummy: true,
            direct: true,
            avoided: false,
            damage: Some(damage),
        }
    }

    /// Feeds one hit the way the encounter does. Returns what became of it.
    fn hit(runs: &mut Runs, blow: Blow) -> Routed {
        runs.advance(blow.timestamp_ms);
        let routed = runs.route(blow, false);
        if routed == Routed::Start {
            runs.clear();
            runs.start(blow.timestamp_ms, blow.damage.unwrap_or_default());
        }
        routed
    }

    /// A run of `seconds` that deals `per_second` at the start of every second.
    fn steady(runs: &mut Runs, start_ms: u64, seconds: u64, per_second: u64) -> RunView {
        for second in 0..seconds {
            hit(runs, own(start_ms + second * 1_000, per_second));
        }
        runs.advance(start_ms + seconds * 1_000 + 60_000);
        runs.view(0).unwrap()
    }

    #[test]
    fn first_own_hit_on_a_dummy_starts_a_run_and_only_own_hits_count() {
        let mut runs = runs();
        let stranger = Blow {
            own: false,
            ..own(500, 9_000)
        };
        assert_eq!(hit(&mut runs, stranger), Routed::Pass);
        assert!(runs.view(0).is_none());

        assert_eq!(hit(&mut runs, own(1_000, 100)), Routed::Start);
        assert_eq!(hit(&mut runs, own(2_000, 300)), Routed::Count);
        let stranger = Blow {
            own: false,
            ..own(2_500, 9_000)
        };
        assert_eq!(hit(&mut runs, stranger), Routed::LeftOut);
        let elsewhere = Blow {
            on_dummy: false,
            ..own(2_600, 50)
        };
        assert_eq!(hit(&mut runs, elsewhere), Routed::Pass);
        runs.advance(3_000);

        let view = runs.view(0).unwrap();
        assert_eq!(view.state, RunState::Running);
        assert_eq!(
            (view.length_s, view.elapsed_s, view.left_s),
            (Some(60), 2.0, Some(58.0))
        );
        assert_eq!(view.dps, 200.0);
        assert!(view.clean && !view.new_best);
    }

    #[test]
    fn nothing_starts_while_runs_are_off_or_a_boss_is_fought() {
        let mut runs = runs();
        assert_eq!(runs.route(own(1_000, 100), true), Routed::Pass);
        runs.set_auto(false);
        assert_eq!(runs.route(own(9_000, 100), false), Routed::Pass);
        assert!(runs.view(0).is_none());
    }

    #[test]
    fn timed_run_finishes_when_its_time_is_up_and_leaves_later_hits_out() {
        let mut runs = runs();
        for second in 0..60 {
            hit(&mut runs, own(1_000 + second * 1_000, 500));
        }
        assert_eq!(runs.deadline_ms(), Some(61_000));
        assert_eq!(hit(&mut runs, own(61_000, 500)), Routed::LeftOut);

        let view = runs.view(0).unwrap();
        assert_eq!(view.state, RunState::Finished);
        assert_eq!((view.elapsed_s, view.left_s), (60.0, Some(0.0)));
        assert_eq!(view.dps, 500.0);
        assert_eq!((view.vs_best_pct, view.vs_last_pct), (None, None));
        assert!(view.new_best);

        // Still hitting: no run of its own. After a rest the next hit starts one.
        assert_eq!(hit(&mut runs, own(63_000, 500)), Routed::LeftOut);
        let tick = Blow {
            direct: false,
            ..own(75_000, 40)
        };
        assert_eq!(hit(&mut runs, tick), Routed::LeftOut);
        assert_eq!(hit(&mut runs, own(76_000, 500)), Routed::Start);
    }

    #[test]
    fn avoided_hit_neither_starts_a_run_nor_keeps_one_going() {
        let mut runs = runs();
        let avoided = |timestamp_ms| Blow {
            avoided: true,
            ..own(timestamp_ms, 0)
        };
        assert_eq!(hit(&mut runs, avoided(500)), Routed::LeftOut);
        assert!(runs.view(0).is_none());

        // Nor is it a hit the player has to rest from before the next run.
        assert_eq!(hit(&mut runs, own(1_000, 100)), Routed::Start);
        assert_eq!(hit(&mut runs, own(5_000, 100)), Routed::Count);
        assert_eq!(hit(&mut runs, avoided(9_000)), Routed::Pass);
        assert_eq!(runs.deadline_ms(), Some(15_000));
        assert_eq!(runs.advance(15_000), Some(15_000));

        let view = runs.view(0).unwrap();
        assert_eq!(view.state, RunState::Cancelled);
        assert_eq!((view.elapsed_s, view.dps), (4.0, 50.0));
    }

    #[test]
    fn timed_run_is_cancelled_after_ten_seconds_without_a_hit() {
        let mut runs = runs();
        hit(&mut runs, own(1_000, 100));
        hit(&mut runs, own(5_000, 100));
        assert_eq!(runs.advance(14_999), None);
        assert_eq!(runs.advance(15_000), Some(15_000));

        let view = runs.view(0).unwrap();
        assert_eq!(view.state, RunState::Cancelled);
        assert_eq!(view.cancel_reason, Some(CancelReason::Idle));
        assert_eq!((view.elapsed_s, view.left_s), (4.0, Some(56.0)));
        assert!(!view.new_best);
        assert_eq!(runs.records().last_dps, None, "a cancelled run is not kept");
    }

    #[test]
    fn timed_run_whose_last_hit_is_near_its_end_still_finishes() {
        let mut runs = runs();
        hit(&mut runs, own(1_000, 100));
        for second in (5..=55).step_by(5) {
            hit(&mut runs, own(1_000 + second * 1_000, 100));
        }
        assert_eq!(runs.advance(90_000), Some(61_000));
        assert_eq!(runs.view(0).unwrap().state, RunState::Finished);
    }

    #[test]
    fn run_without_a_limit_finishes_ten_seconds_after_its_last_hit() {
        let mut runs = runs();
        runs.set_length(None).unwrap();
        for second in 0..=20 {
            hit(&mut runs, own(1_000 + second * 1_000, 300));
        }
        assert_eq!(runs.advance(30_999), None);
        assert_eq!(runs.advance(31_000), Some(31_000));

        let view = runs.view(0).unwrap();
        assert_eq!(view.state, RunState::Finished);
        assert_eq!((view.length_s, view.left_s), (None, None));
        assert_eq!(view.elapsed_s, 20.0);
        assert_eq!(view.dps, 21.0 * 300.0 / 20.0);
        assert_eq!(runs.records().best_dps, Some(view.dps));
    }

    #[test]
    fn run_without_a_limit_that_is_a_few_hits_long_is_cancelled() {
        let mut runs = runs();
        runs.set_length(None).unwrap();
        hit(&mut runs, own(1_000, 900_000));
        runs.advance(60_000);
        let view = runs.view(0).unwrap();
        assert_eq!(view.state, RunState::Cancelled);
        assert_eq!(view.cancel_reason, Some(CancelReason::TooShort));
        assert_eq!(runs.records().best_dps, None);
    }

    #[test]
    fn cancelled_run_tells_why_and_any_other_run_tells_nothing() {
        let mut runs = runs();
        hit(&mut runs, own(1_000, 100));
        assert_eq!(runs.view(0).unwrap().cancel_reason, None);
        assert!(runs.abandon(CancelReason::MapChange));
        assert_eq!(
            runs.view(0).unwrap().cancel_reason,
            Some(CancelReason::MapChange)
        );

        hit(&mut runs, own(20_000, 100));
        assert!(runs.set_auto(false));
        let off = runs.view(0).unwrap();
        assert_eq!(off.cancel_reason, Some(CancelReason::TurnedOff));
        assert_eq!(
            serde_json::to_value(&off).unwrap()["cancel_reason"],
            "turned_off"
        );

        runs.set_auto(true);
        let finished = steady(&mut runs, 100_000, 60, 500);
        assert_eq!(finished.state, RunState::Finished);
        assert_eq!(finished.cancel_reason, None);
        assert!(finished.stored);
    }

    #[test]
    fn run_of_a_replay_is_shown_and_neither_kept_nor_compared_nor_written() {
        let path = std::env::temp_dir().join(format!(
            "neha-dummy-replay-{}-{:?}.json",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_file(&path);
        let mut live = runs();
        live.open(path.clone());
        steady(&mut live, 0, 60, 1_000);
        let written = std::fs::read(&path).unwrap();

        let mut replay = Runs::new(false, Timing::default()).without_records();
        replay.set_character("Neha".to_owned());
        replay.open(path.clone());
        let view = steady(&mut replay, 500_000, 60, 2_000);
        assert_eq!(view.state, RunState::Finished);
        assert!(!view.stored && !view.new_best);
        assert_eq!((view.best_dps, view.vs_best_pct), (None, None));
        assert_eq!(replay.records().best_dps, None);
        assert_eq!(std::fs::read(&path).unwrap(), written);

        // A setting changed in a replay is the user's own and keeps the runs that were there.
        replay.set_label("later");
        let saved: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(saved["settings"]["label"], "later");
        assert_eq!(saved["runs"]["Neha"]["60"]["best"]["dps"], 1_000.0);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn effect_of_another_player_makes_the_run_unclean_and_no_best() {
        let mut runs = runs();
        hit(&mut runs, own(1_000, 100));
        assert!(runs.view(0).unwrap().clean);
        runs.set_outside_buffed(true);
        runs.set_outside_buffed(false);
        assert!(!runs.view(0).unwrap().clean);
        let buffed = steady(&mut runs, 2_000, 59, 100);
        assert!(!buffed.clean && !buffed.new_best);
        assert_eq!(
            (runs.records().best_dps, runs.records().last_dps),
            (None, Some(buffed.dps))
        );

        // An effect that is on before the first hit counts too.
        runs.set_outside_buffed(true);
        hit(&mut runs, own(200_000, 100));
        assert!(!runs.view(0).unwrap().clean);
    }

    #[test]
    fn running_run_is_paced_against_the_best_and_a_finished_one_compared() {
        let mut runs = runs();
        let first = steady(&mut runs, 0, 60, 1_000);
        assert_eq!(first.dps, 1_000.0);

        // Twice the pace of the best for ten seconds.
        for second in 0..10 {
            hit(&mut runs, own(200_000 + second * 1_000, 2_000));
        }
        runs.advance(210_000);
        let ahead = runs.view(0).unwrap();
        assert_eq!(ahead.state, RunState::Running);
        assert_eq!(ahead.pace_pct, Some(100.0));
        assert_eq!(
            (ahead.best_dps, ahead.last_dps),
            (Some(1_000.0), Some(1_000.0))
        );
        assert_eq!((ahead.vs_best_pct, ahead.vs_last_pct), (None, None));

        for second in 10..60 {
            hit(&mut runs, own(200_000 + second * 1_000, 1_000));
        }
        runs.advance(260_000);
        let second = runs.view(0).unwrap();
        assert_eq!(second.state, RunState::Finished);
        assert!(second.new_best);
        let gain = (70_000.0 / 60_000.0 - 1.0) * 100.0;
        assert!((second.vs_best_pct.unwrap() - gain).abs() < 1e-9);
        assert!((second.vs_last_pct.unwrap() - gain).abs() < 1e-9);
        assert_eq!(second.pace_pct, None);
        assert_eq!(
            second.best_dps,
            Some(1_000.0),
            "the best it was compared with"
        );

        let third = steady(&mut runs, 400_000, 60, 700);
        assert!(!third.new_best);
        assert!((third.vs_best_pct.unwrap() + 40.0).abs() < 1e-9);
        assert!((third.vs_last_pct.unwrap() + 40.0).abs() < 1e-9);
        let records = runs.records();
        assert!((records.best_dps.unwrap() - 70_000.0 / 60.0).abs() < 1e-9);
        assert_eq!(records.last_dps, Some(700.0));
    }

    #[test]
    fn runs_are_kept_apart_by_character_and_length() {
        let mut runs = runs();
        steady(&mut runs, 0, 60, 1_000);
        runs.set_length(Some(120)).unwrap();
        assert_eq!(runs.records().best_dps, None);
        runs.set_length(Some(60)).unwrap();
        runs.set_character("Kael".to_owned());
        assert_eq!(runs.records().best_dps, None);
        assert_eq!(
            runs.set_length(Some(45)),
            Err(
                "a run lasts one of [60, 120, 180, 300] seconds or has no limit, not Some(45)"
                    .to_owned()
            )
        );
    }

    #[test]
    fn run_of_a_character_not_yet_named_is_shown_but_not_kept() {
        let mut runs = Runs::new(false, Timing::default());
        let view = steady(&mut runs, 0, 60, 1_000);
        assert_eq!(view.state, RunState::Finished);
        assert!(!view.new_best && !view.stored);
        assert_eq!(runs.records().last_dps, None);
    }

    #[test]
    fn label_and_settings_and_runs_are_read_back_from_the_file() {
        let path = std::env::temp_dir().join(format!(
            "neha-dummy-runs-{}-{:?}.json",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_file(&path);
        let mut runs = runs();
        runs.open(path.clone());
        runs.set_label("  new weapon  ");
        runs.set_length(Some(120)).unwrap();
        let kept = steady(&mut runs, 0, 120, 1_000);
        assert_eq!(kept.label, "new weapon");

        let mut restarted = Runs::new(false, Timing::default());
        restarted.set_character("Neha".to_owned());
        restarted.open(path.clone());
        assert_eq!(
            restarted.settings(),
            &Settings {
                auto: true,
                length_s: Some(120),
                label: "new weapon".to_owned(),
            }
        );
        assert_eq!(restarted.records().best_dps, Some(1_000.0));
        let next = steady(&mut restarted, 500_000, 120, 1_500);
        assert_eq!(next.vs_best_pct, Some(50.0));
        assert_eq!(next.vs_last_pct, Some(50.0));
        assert!(next.new_best);

        let saved: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(saved["runs"]["Neha"]["120"]["best"]["dps"], 1_500.0);
        assert_eq!(saved["runs"]["Neha"]["120"]["last"]["label"], "new weapon");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn wall_clock_moves_a_live_run_between_hits() {
        let mut runs = Runs::new(true, Timing::default());
        hit(&mut runs, own(1_000, 4_000));
        let view = runs.view(5_000).unwrap();
        assert_eq!((view.elapsed_s, view.dps), (4.0, 1_000.0));
        assert_eq!(runs.due_in(), Some(Duration::from_secs(10)));
    }
}
