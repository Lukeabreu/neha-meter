//! Splits the stream of hits into encounters. A boss fight opens when the boss enters
//! combat or takes its first hit, and closes when the boss dies, leaves combat, the party
//! wipes, the map changes or the fight goes quiet; anything else is over after a longer
//! quiet spell, and the next hit starts a fresh encounter. A training dummy opens an
//! encounter like a boss but ends only like a common one, unless a dummy run is on: a run
//! starts the meter over and ends the encounter by its own clock.

use std::{collections::HashMap, time::Duration};

use neha_catalog::BossRage;
use neha_core::{
    CombatEvent, EncounterOrigin, EncounterSnapshot, Meter, enrage_countdown, time_to_kill_ms,
};
use serde::Serialize;

use crate::dummy::{self, Blow, Routed, Runs};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Boss {
    pub id: u64,
    pub name: String,
    pub hp: u64,
    pub max_hp: u64,
    #[serde(skip)]
    pub npc_code: u32,
    #[serde(skip)]
    pub dummy: bool,
    /// `None` for a boss without a gauge.
    pub stagger: Option<StaggerGauge>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct StaggerGauge {
    pub left: u32,
    pub max: u32,
    /// Hits take nothing off the gauge for now.
    pub locked: bool,
    /// The gauge ran out and the boss is staggered.
    pub broken: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MapView {
    pub id: u32,
    pub name: Option<String>,
}

/// What the meter knows of a player besides its damage.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PlayerState {
    pub deaths: u32,
    pub dead_since_ms: Option<u64>,
    pub stagger: u64,
    pub combat_power: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Enrage {
    pub total_ms: u64,
    pub remaining_ms: u64,
    pub kills_before_enrage: Option<bool>,
    /// The tables the rage time comes from disagree on it.
    pub disputed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    pub timestamp_ms: u64,
    /// The boss that took the hit, or the training dummy when the hit is the local
    /// player's.
    pub boss: Option<Boss>,
    /// The local player dealt it, itself or through a summon.
    pub own: bool,
    /// `None` when the hit comes from outside the party: it shows a boss is being
    /// fought and adds nothing to the meter.
    pub event: Option<CombatEvent>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timing {
    /// Without a boss, this long without a hit closes the encounter.
    pub quiet: Duration,
    /// With a boss alive, this long without a hit means the party gave up or wiped.
    pub wipe: Duration,
    /// How long a kill stays up before hits on common targets may replace it.
    pub result_hold: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            quiet: Duration::from_secs(60),
            wipe: Duration::from_secs(30),
            result_hold: Duration::from_secs(60),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Observed {
    /// The hit belongs to the running encounter.
    Running,
    /// The hit opened an encounter and what the meter showed before was cleared.
    Fresh,
    /// The hit landed on a common target while a kill or a dummy run is still on screen.
    Held,
    /// A dummy run keeps the hit off the meter.
    LeftOut,
}

pub struct Encounter {
    meter: Meter,
    origin: EncounterOrigin,
    timing: Timing,
    last_hit_ms: Option<u64>,
    ended: bool,
    boss: Option<Boss>,
    pulled_at_ms: Option<u64>,
    rage: Option<BossRage>,
    cleared_at_ms: Option<u64>,
    run_ended_at_ms: Option<u64>,
    runs: Runs,
    heals_left_out: u64,
    deaths: HashMap<u64, u32>,
    stagger: HashMap<u64, u64>,
    stagger_unattributed: u64,
    // These outlive an encounter.
    dead: HashMap<u64, u64>,
    combat_power: HashMap<u64, u64>,
    map: Option<MapView>,
}

impl Encounter {
    pub fn new(origin: EncounterOrigin) -> Self {
        Self::with_timing(origin, Timing::default())
    }

    pub fn with_timing(origin: EncounterOrigin, timing: Timing) -> Self {
        Self {
            meter: Meter::new(origin),
            origin,
            timing,
            last_hit_ms: None,
            ended: false,
            boss: None,
            pulled_at_ms: None,
            rage: None,
            cleared_at_ms: None,
            run_ended_at_ms: None,
            runs: Runs::new(origin != EncounterOrigin::Replay, dummy::Timing::default()),
            heals_left_out: 0,
            deaths: HashMap::new(),
            stagger: HashMap::new(),
            stagger_unattributed: 0,
            dead: HashMap::new(),
            combat_power: HashMap::new(),
            map: None,
        }
    }

    #[cfg(test)]
    pub fn with_run_timing(mut self, timing: dummy::Timing) -> Self {
        self.runs = Runs::new(self.origin != EncounterOrigin::Replay, timing);
        self
    }

    pub fn runs(&self) -> &Runs {
        &self.runs
    }

    pub fn runs_mut(&mut self) -> &mut Runs {
        &mut self.runs
    }

    /// Notes when a hit happened and on which boss, whether or not it ends up counted.
    pub fn observe(&mut self, timestamp_ms: u64, boss: Option<&Boss>) -> Observed {
        self.engage(timestamp_ms, boss, "its first hit")
    }

    /// Notes a hit as `observe` does, after the dummy runs had their say on it. `counted`
    /// when the meter is about to count it.
    pub fn observe_hit(&mut self, hit: &Hit, counted: bool) -> Observed {
        let dummy = hit.boss.as_ref().filter(|boss| boss.dummy);
        let blow = Blow {
            timestamp_ms: hit.timestamp_ms,
            own: hit.own,
            on_dummy: dummy.is_some(),
            direct: hit.event.as_ref().is_some_and(|event| !event.over_time),
            damage: hit
                .event
                .as_ref()
                .filter(|_| counted)
                .map(|event| event.damage),
        };
        let busy = self.boss_fight_running() && !self.quiet_at(hit.timestamp_ms);
        match (self.runs.route(blow, busy), dummy) {
            (Routed::LeftOut, _) => Observed::LeftOut,
            (Routed::Start, Some(dummy)) => {
                if !self.ended {
                    self.give_up(self.idle_window());
                }
                let shown = self.has_hits() || self.ended || self.boss.is_some();
                self.reset();
                self.last_hit_ms = Some(hit.timestamp_ms);
                self.pull(dummy, hit.timestamp_ms, "a dummy run");
                self.runs
                    .start(hit.timestamp_ms, blow.damage.unwrap_or_default());
                if shown {
                    Observed::Fresh
                } else {
                    Observed::Running
                }
            }
            _ => self.observe(hit.timestamp_ms, hit.boss.as_ref()),
        }
    }

    /// Moves the dummy run's clock to a time the capture told of. Returns whether that
    /// ended the run, and the encounter with it.
    pub fn advance(&mut self, timestamp_ms: u64) -> bool {
        match self.runs.advance(timestamp_ms) {
            Some(ended_at_ms) => {
                self.end_run(ended_at_ms);
                true
            }
            None => false,
        }
    }

    /// Ends the dummy run as if nothing more came until its deadline. Returns whether one
    /// was running.
    pub fn expire_run(&mut self) -> bool {
        self.runs
            .deadline_ms()
            .is_some_and(|deadline| self.advance(deadline))
    }

    /// How long the running dummy run has before it ends without another hit.
    pub fn run_due_in(&self) -> Option<Duration> {
        self.runs.due_in()
    }

    pub fn dummy_run(&self, now_ms: u64) -> Option<dummy::RunView> {
        self.runs.view(now_ms)
    }

    /// Turns dummy runs on or off; off cancels the one under way. Returns whether one was.
    pub fn set_dummy_auto(&mut self, auto: bool) -> bool {
        let cancelled = self.runs.set_auto(auto);
        if cancelled {
            self.end_run(self.last_hit_ms.unwrap_or_default());
        }
        cancelled
    }

    /// The rates of the encounter fall with the wall clock while no hit comes.
    pub fn ticking(&self) -> bool {
        self.origin != EncounterOrigin::Replay && !self.ended && self.has_hits()
    }

    // The result of a run stays up the way a kill does.
    fn end_run(&mut self, timestamp_ms: u64) {
        if !self.ended {
            self.ended = true;
            self.run_ended_at_ms = Some(timestamp_ms);
        }
    }

    fn quiet_at(&self, timestamp_ms: u64) -> bool {
        let window = self.idle_window();
        self.last_hit_ms
            .is_some_and(|last| u128::from(timestamp_ms.saturating_sub(last)) >= window.as_millis())
    }

    /// A boss entered or left combat. Entering opens its fight like a first hit; leaving
    /// ends it, a kill when the boss is dead and a try when it is alive (it reset).
    pub fn combat(&mut self, boss: &Boss, in_combat: bool, timestamp_ms: u64) -> Option<Observed> {
        if in_combat {
            return Some(self.engage(timestamp_ms, Some(boss), "its combat flag"));
        }
        if self.ended
            || self
                .boss
                .as_ref()
                .is_none_or(|current| current.id != boss.id)
        {
            return None;
        }
        if boss.hp == 0 {
            return self
                .health(boss.id, 0, timestamp_ms)
                .then_some(Observed::Running);
        }
        self.close_try("the boss left combat alive (reset)");
        Some(Observed::Running)
    }

    fn engage(&mut self, timestamp_ms: u64, boss: Option<&Boss>, signal: &str) -> Observed {
        if boss.is_none() && self.holds_result(timestamp_ms) {
            return Observed::Held;
        }
        let window = self.idle_window();
        let quiet = self.quiet_at(timestamp_ms);
        self.last_hit_ms = Some(
            self.last_hit_ms
                .map_or(timestamp_ms, |last| last.max(timestamp_ms)),
        );
        let over = self.ended || quiet;
        let opens_boss = boss.is_some_and(|incoming| {
            over || self
                .boss
                .as_ref()
                .is_none_or(|current| current.dummy && !incoming.dummy)
        });
        if !over && !opens_boss {
            // Only the local player's hits name a dummy, so another one is where it went.
            if let (Some(current), Some(incoming)) = (self.boss.as_mut(), boss)
                && current.dummy
                && incoming.dummy
                && current.id != incoming.id
            {
                log::info!(
                    "encounter: training dummy changed: {} actor={} after actor={}",
                    incoming.name,
                    incoming.id,
                    current.id
                );
                *current = incoming.clone();
            }
            return Observed::Running;
        }
        // Hits that arrive in a burst never meet the clock that closes a quiet fight.
        if !self.ended {
            self.give_up(window);
        }
        let shown = self.has_hits() || self.ended || self.boss.is_some();
        self.reset();
        if let Some(boss) = boss {
            self.pull(boss, timestamp_ms, signal);
        }
        if shown {
            Observed::Fresh
        } else {
            Observed::Running
        }
    }

    fn pull(&mut self, boss: &Boss, timestamp_ms: u64, signal: &str) {
        self.pulled_at_ms = Some(timestamp_ms);
        self.boss = Some(boss.clone());
        if boss.dummy {
            log::info!(
                "encounter: training dummy started: {} actor={} npc={}",
                boss.name,
                boss.id,
                boss.npc_code
            );
            return;
        }
        self.rage = neha_catalog::boss_rage(boss.npc_code);
        match self.rage {
            Some(rage) => log::info!(
                "encounter: boss fight started by {signal}: {} actor={} npc={} hp={}/{} rage={}s disputed={}",
                boss.name,
                boss.id,
                boss.npc_code,
                boss.hp,
                boss.max_hp,
                rage.seconds,
                rage.disputed
            ),
            None => log::info!(
                "encounter: boss fight started by {signal}: {} actor={} npc={} hp={}/{}, no rage time known",
                boss.name,
                boss.id,
                boss.npc_code,
                boss.hp,
                boss.max_hp
            ),
        }
    }

    /// Ends a running boss fight with its boss alive.
    fn close_try(&mut self, reason: &str) {
        let Some(boss) = self.boss.as_ref() else {
            return;
        };
        if !self.has_hits() {
            log::info!(
                "encounter: boss fight dropped, {reason}, nobody counted hit {} actor={}",
                boss.name,
                boss.id
            );
            self.boss = None;
            return;
        }
        log::info!(
            "encounter: boss try, {reason}: {} actor={} hp={}/{} deaths={} stagger_unattributed={} heals_left_out={}",
            boss.name,
            boss.id,
            boss.hp,
            boss.max_hp,
            self.deaths.values().sum::<u32>(),
            self.stagger_unattributed,
            self.heals_left_out
        );
        self.ended = true;
    }

    fn boss_fight_running(&self) -> bool {
        !self.ended
            && self
                .boss
                .as_ref()
                .is_some_and(|boss| !boss.dummy && boss.hp > 0)
    }

    /// The local player was placed in another map, which ends what was running there.
    pub fn change_map(&mut self, id: u32, name: Option<String>) -> bool {
        let left = self.map.as_ref().map(|map| map.id);
        self.map = Some(MapView { id, name });
        if left.is_none_or(|left| left == id) || self.ended {
            return false;
        }
        self.runs.abandon();
        if self.boss_fight_running() {
            self.close_try("the map changed");
            return true;
        }
        let ended = self.has_hits() || self.boss.is_some();
        if self.has_hits() {
            log::info!(
                "encounter: ended, the map changed, heals_left_out={}",
                self.heals_left_out
            );
            self.ended = true;
        } else {
            self.boss = None;
        }
        ended
    }

    pub fn map(&self) -> Option<&MapView> {
        self.map.as_ref()
    }

    pub fn death(&mut self, id: u64, timestamp_ms: u64) -> bool {
        self.dead.insert(id, timestamp_ms);
        if !self.ended {
            *self.deaths.entry(id).or_default() += 1;
        }
        true
    }

    pub fn revive(&mut self, id: u64) -> bool {
        self.dead.remove(&id).is_some()
    }

    /// Everybody in the party is dead: a boss fight is over at once, as a try.
    pub fn wipe(&mut self) -> bool {
        if !self.boss_fight_running() {
            return false;
        }
        self.close_try("the party wiped");
        true
    }

    /// The gauge of a boss moved by `drop`, taken off by player `by` when known.
    pub fn stagger(&mut self, id: u64, gauge: StaggerGauge, drop: u64, by: Option<u64>) -> bool {
        if self.ended {
            return false;
        }
        let Some(boss) = self.boss.as_mut().filter(|boss| boss.id == id) else {
            return false;
        };
        boss.stagger = Some(gauge);
        match by {
            Some(player) => *self.stagger.entry(player).or_default() += drop,
            None => self.stagger_unattributed += drop,
        }
        if gauge.broken {
            log::info!(
                "encounter: boss staggered: {} actor={} stagger_unattributed={}",
                boss.name,
                boss.id,
                self.stagger_unattributed
            );
        }
        true
    }

    pub fn set_combat_power(&mut self, id: u64, combat_power: Option<u64>) -> bool {
        match combat_power {
            Some(combat_power) => self.combat_power.insert(id, combat_power) != Some(combat_power),
            None => self.combat_power.remove(&id).is_some(),
        }
    }

    /// Deaths, stagger and combat power of a player; `dead_since_ms` counts from `start_ms`.
    pub fn player_state(&self, id: u64, start_ms: Option<u64>) -> PlayerState {
        PlayerState {
            deaths: self.deaths.get(&id).copied().unwrap_or_default(),
            dead_since_ms: self
                .dead
                .get(&id)
                .map(|&at| at.saturating_sub(start_ms.unwrap_or(at))),
            stagger: self.stagger.get(&id).copied().unwrap_or_default(),
            combat_power: self.combat_power.get(&id).copied(),
        }
    }

    pub fn apply(&mut self, event: CombatEvent) {
        self.meter.apply(event);
    }

    /// Notes heals that were kept off the meter, so a recording can be checked against it.
    pub fn leave_out_heals(&mut self, healed: u64) {
        self.heals_left_out += healed;
    }

    /// Moves the bar of the boss being fought; at zero the fight is won. Returns false
    /// when the health is not this fight's.
    pub fn health(&mut self, id: u64, hp: u64, timestamp_ms: u64) -> bool {
        if self.ended {
            return false;
        }
        let Some(boss) = self.boss.as_mut().filter(|boss| boss.id == id) else {
            return false;
        };
        boss.hp = hp;
        if hp > 0 || boss.dummy {
            return true;
        }
        let snapshot = self.meter.snapshot(0);
        log::info!(
            "encounter: boss killed: {} actor={} damage={} duration_ms={} players={} deaths={} stagger_unattributed={} heals_left_out={}",
            boss.name,
            boss.id,
            snapshot.total_damage,
            snapshot.duration_ms,
            snapshot.players.len(),
            self.deaths.values().sum::<u32>(),
            self.stagger_unattributed,
            self.heals_left_out
        );
        if self.has_hits() {
            self.ended = true;
            self.cleared_at_ms = Some(timestamp_ms);
        } else {
            // Nobody counted took part, so there is no result worth keeping up.
            self.boss = None;
        }
        true
    }

    /// The boss left the world. Dead, it is a kill the health frames did not report; alive,
    /// it reset or went out of sight, and the fight ends as a try. Returns false when the
    /// boss is not this fight's.
    pub fn despawn(&mut self, id: u64, died: bool, timestamp_ms: u64) -> bool {
        if self.ended {
            return false;
        }
        let Some(boss) = self
            .boss
            .as_ref()
            .filter(|boss| boss.id == id && !boss.dummy)
        else {
            return false;
        };
        if died {
            log::info!(
                "encounter: boss despawned dead at hp={}/{}: {} actor={}",
                boss.hp,
                boss.max_hp,
                boss.name,
                boss.id
            );
            return self.health(id, 0, timestamp_ms);
        }
        self.close_try("the boss left the world alive");
        true
    }

    /// Closes the running encounter after a quiet spell. Returns false when nothing the
    /// windows show changed.
    pub fn end(&mut self) -> bool {
        if self.expire_run() {
            return true;
        }
        if self.ended {
            return false;
        }
        self.give_up(self.idle_window())
    }

    pub fn reset(&mut self) {
        self.meter.reset();
        self.runs.clear();
        self.ended = false;
        self.boss = None;
        self.pulled_at_ms = None;
        self.rage = None;
        self.cleared_at_ms = None;
        self.run_ended_at_ms = None;
        self.heals_left_out = 0;
        self.deaths.clear();
        self.stagger.clear();
        self.stagger_unattributed = 0;
    }

    pub fn ended(&self) -> bool {
        self.ended
    }

    /// The encounter ended with its boss dead.
    pub fn cleared(&self) -> bool {
        self.cleared_at_ms.is_some()
    }

    pub fn boss(&self) -> Option<&Boss> {
        self.boss.as_ref()
    }

    /// The first hit of the encounter, counted or not.
    pub fn started_at_ms(&self, snapshot: &EncounterSnapshot) -> Option<u64> {
        match (snapshot.started_at_ms, self.pulled_at_ms) {
            (Some(counted), Some(pulled)) => Some(counted.min(pulled)),
            (counted, pulled) => counted.or(pulled),
        }
    }

    /// The encounter is about a training dummy.
    pub fn dummy(&self) -> bool {
        self.boss.as_ref().is_some_and(|boss| boss.dummy)
    }

    /// Time to kill the boss at the pace of `snapshot`, and the countdown to its rage from
    /// the pull. Both only while a boss fight is running.
    pub fn outlook(
        &self,
        snapshot: &EncounterSnapshot,
        now_ms: u64,
    ) -> (Option<u64>, Option<Enrage>) {
        let Some(boss) = self.boss.as_ref().filter(|boss| !boss.dummy) else {
            return (None, None);
        };
        let in_combat = !self.ended;
        let time_to_kill = snapshot
            .boss_pace
            .as_ref()
            .filter(|_| in_combat)
            .and_then(|pace| time_to_kill_ms(boss.hp, pace));
        let since_pull_ms = self
            .pulled_at_ms
            .map_or(0, |pulled| self.clock_ms(now_ms).saturating_sub(pulled));
        let enrage = enrage_countdown(
            self.rage.map(|rage| rage.seconds),
            since_pull_ms,
            in_combat,
            time_to_kill,
        )
        .map(|countdown| Enrage {
            total_ms: countdown.total_ms,
            remaining_ms: countdown.remaining_ms,
            kills_before_enrage: countdown.kills_before_enrage,
            disputed: self.rage.is_some_and(|rage| rage.disputed),
        });
        (time_to_kill, enrage)
    }

    // A replay has no clock of its own beyond its hits.
    fn clock_ms(&self, now_ms: u64) -> u64 {
        let last = self.last_hit_ms.unwrap_or(now_ms);
        match self.origin {
            EncounterOrigin::Replay => last,
            EncounterOrigin::Live | EncounterOrigin::Demo => last.max(now_ms),
        }
    }

    /// How long the running encounter may go without a hit.
    pub fn idle_window(&self) -> Duration {
        if self.boss.as_ref().is_some_and(|boss| !boss.dummy) && !self.ended {
            self.timing.wipe
        } else {
            self.timing.quiet
        }
    }

    pub fn snapshot(&self, now_ms: u64) -> EncounterSnapshot {
        // A snapshot taken at time zero stops at the last hit, so a finished encounter
        // keeps its length instead of growing with the clock.
        self.meter.snapshot(if self.ended { 0 } else { now_ms })
    }

    fn give_up(&mut self, window: Duration) -> bool {
        let counted = self.has_hits();
        match &self.boss {
            Some(boss) if boss.dummy && counted => log::info!(
                "encounter: training dummy ended after {window:?} without a hit: {} actor={} heals_left_out={}",
                boss.name,
                boss.id,
                self.heals_left_out
            ),
            Some(boss) if counted => log::info!(
                "encounter: boss try: {} actor={} hp={}/{} after {window:?} without a hit, heals_left_out={}",
                boss.name,
                boss.id,
                boss.hp,
                boss.max_hp,
                self.heals_left_out
            ),
            Some(boss) => log::info!(
                "encounter: boss fight dropped, nobody counted hit {} actor={}",
                boss.name,
                boss.id
            ),
            None if counted => {
                log::info!(
                    "encounter: ended after {window:?} without a hit, heals_left_out={}",
                    self.heals_left_out
                );
            }
            None => {}
        }
        if counted {
            self.ended = true;
            return true;
        }
        self.boss.take().is_some()
    }

    fn holds_result(&self, timestamp_ms: u64) -> bool {
        let shown_since = self.cleared_at_ms.or(self.run_ended_at_ms);
        shown_since.is_some_and(|since| {
            u128::from(timestamp_ms.saturating_sub(since)) < self.timing.result_hold.as_millis()
        })
    }

    fn has_hits(&self) -> bool {
        !self.meter.events().is_empty()
    }
}

#[cfg(test)]
mod tests {
    use neha_core::{MeterStatus, Player, Skill, TargetKind};

    use super::*;

    const NOW_MS: u64 = 10_000_000;
    const IDLE_MS: u64 = 60_000;
    const WIPE_MS: u64 = 30_000;
    const HOLD_MS: u64 = 60_000;
    const AULDOR: u64 = 17_953;
    const AULDOR_CODE: u32 = 2_320_218;
    const RAUR: u64 = 18_200;
    const RAUR_CODE: u32 = 2_320_206;
    const SCARECROW: u64 = 4_242;

    fn hit(timestamp_ms: u64, damage: u64) -> CombatEvent {
        CombatEvent {
            timestamp_ms,
            source: Player {
                id: 1,
                name: "Neha".to_owned(),
                class_id: Some(15),
                class_name: "Sorcerer".to_owned(),
            },
            skill: Skill {
                id: 101,
                name: "101".to_owned(),
            },
            target_id: 9_000,
            target_kind: TargetKind::Normal,
            damage,
            critical: false,
            position: None,
            guaranteed_critical: false,
            cast_id: None,
            over_time: false,
        }
    }

    fn boss(id: u64, name: &str) -> Boss {
        Boss {
            id,
            name: name.to_owned(),
            hp: 1_000,
            max_hp: 1_000,
            npc_code: AULDOR_CODE,
            dummy: false,
            stagger: None,
        }
    }

    fn scarecrow() -> Boss {
        Boss {
            npc_code: 2_500_075,
            dummy: true,
            ..boss(SCARECROW, "Training Scarecrow")
        }
    }

    fn boss_hit(timestamp_ms: u64, damage: u64) -> CombatEvent {
        CombatEvent {
            target_kind: TargetKind::Boss,
            ..hit(timestamp_ms, damage)
        }
    }

    fn outlook(encounter: &Encounter) -> (Option<u64>, Option<Enrage>) {
        encounter.outlook(&encounter.snapshot(NOW_MS), NOW_MS)
    }

    fn feed(encounter: &mut Encounter, timestamp_ms: u64, damage: u64) -> Observed {
        let observed = encounter.observe(timestamp_ms, None);
        if observed != Observed::Held {
            encounter.apply(hit(timestamp_ms, damage));
        }
        observed
    }

    fn feed_boss(encounter: &mut Encounter, timestamp_ms: u64, damage: u64, id: u64) -> Observed {
        let observed = encounter.observe(timestamp_ms, Some(&boss(id, "Divine Auldor")));
        encounter.apply(boss_hit(timestamp_ms, damage));
        observed
    }

    fn killed(timestamp_ms: u64) -> Encounter {
        let mut encounter = Encounter::new(EncounterOrigin::Live);
        feed_boss(&mut encounter, 1_000, 100, AULDOR);
        feed_boss(&mut encounter, timestamp_ms, 900, AULDOR);
        assert!(encounter.health(AULDOR, 0, timestamp_ms));
        encounter
    }

    #[test]
    fn hits_closer_than_the_idle_window_share_an_encounter() {
        let mut encounter = Encounter::new(EncounterOrigin::Live);
        assert_eq!(feed(&mut encounter, 1_000, 100), Observed::Running);
        assert_eq!(
            feed(&mut encounter, 1_000 + IDLE_MS - 1, 50),
            Observed::Running
        );

        assert_eq!(encounter.snapshot(NOW_MS).total_damage, 150);
    }

    #[test]
    fn hit_after_the_idle_window_starts_a_new_encounter() {
        let mut encounter = Encounter::new(EncounterOrigin::Replay);
        feed(&mut encounter, 1_000, 100);
        assert_eq!(feed(&mut encounter, 1_000 + IDLE_MS, 7), Observed::Fresh);
        feed(&mut encounter, 3_000 + IDLE_MS, 8);

        let snapshot = encounter.snapshot(NOW_MS);
        assert_eq!(snapshot.total_damage, 15);
        assert_eq!(snapshot.started_at_ms, Some(1_000 + IDLE_MS));
        assert_eq!(snapshot.duration_ms, 2_000);
    }

    #[test]
    fn ended_encounter_keeps_the_length_of_the_fight() {
        let mut encounter = Encounter::new(EncounterOrigin::Live);
        feed(&mut encounter, 1_000, 100);
        feed(&mut encounter, 5_000, 100);
        assert_eq!(encounter.snapshot(NOW_MS).duration_ms, NOW_MS - 1_000);

        assert!(encounter.end());
        assert!(encounter.ended());
        let snapshot = encounter.snapshot(NOW_MS);
        assert_eq!(snapshot.status, MeterStatus::Active);
        assert_eq!(snapshot.duration_ms, 4_000);
        assert_eq!(snapshot.total_damage, 200);
        assert!(!encounter.end(), "an encounter ends only once");
    }

    #[test]
    fn hit_after_the_end_starts_a_new_encounter_even_inside_the_window() {
        let mut encounter = Encounter::new(EncounterOrigin::Live);
        feed(&mut encounter, 1_000, 100);
        encounter.end();

        assert_eq!(feed(&mut encounter, 2_000, 7), Observed::Fresh);
        assert!(!encounter.ended());
        assert_eq!(encounter.snapshot(NOW_MS).total_damage, 7);
    }

    #[test]
    fn empty_meter_has_nothing_to_end_or_clear() {
        let mut encounter = Encounter::new(EncounterOrigin::Live);
        assert!(!encounter.end());

        feed(&mut encounter, 1_000, 100);
        encounter.reset();
        assert!(!encounter.end());
        assert_eq!(
            encounter.observe(1_000 + 2 * IDLE_MS, None),
            Observed::Running,
            "a manual reset already cleared the meter"
        );
    }

    #[test]
    fn hits_that_are_seen_but_not_counted_keep_the_encounter_open() {
        let mut encounter = Encounter::new(EncounterOrigin::Live);
        feed(&mut encounter, 1_000, 100);
        assert_eq!(
            encounter.observe(1_000 + IDLE_MS - 1, None),
            Observed::Running
        );
        assert_eq!(
            feed(&mut encounter, 1_000 + 2 * IDLE_MS - 2, 50),
            Observed::Running
        );

        assert_eq!(encounter.snapshot(NOW_MS).total_damage, 150);
    }

    #[test]
    fn first_hit_on_a_boss_clears_what_was_counted_before() {
        let mut encounter = Encounter::new(EncounterOrigin::Live);
        feed(&mut encounter, 1_000, 100);

        assert_eq!(feed_boss(&mut encounter, 2_000, 7, AULDOR), Observed::Fresh);
        assert_eq!(
            feed_boss(&mut encounter, 3_000, 8, AULDOR),
            Observed::Running
        );
        assert_eq!(encounter.snapshot(NOW_MS).total_damage, 15);
        assert_eq!(encounter.boss(), Some(&boss(AULDOR, "Divine Auldor")));
    }

    #[test]
    fn boss_hit_that_is_not_counted_still_opens_the_fight() {
        let mut encounter = Encounter::new(EncounterOrigin::Live);
        feed(&mut encounter, 1_000, 100);

        let stranger_hit = encounter.observe(2_000, Some(&boss(AULDOR, "Divine Auldor")));
        assert_eq!(stranger_hit, Observed::Fresh);
        assert_eq!(encounter.snapshot(NOW_MS).total_damage, 0);
        assert_eq!(encounter.boss().map(|boss| boss.id), Some(AULDOR));
    }

    #[test]
    fn boss_on_an_empty_meter_has_nothing_to_clear() {
        let mut encounter = Encounter::new(EncounterOrigin::Live);

        assert_eq!(
            feed_boss(&mut encounter, 1_000, 7, AULDOR),
            Observed::Running
        );
        assert_eq!(encounter.boss().map(|boss| boss.id), Some(AULDOR));
    }

    #[test]
    fn hit_on_a_second_boss_stays_in_the_running_fight() {
        let mut encounter = Encounter::new(EncounterOrigin::Live);
        feed_boss(&mut encounter, 1_000, 100, AULDOR);

        assert_eq!(feed_boss(&mut encounter, 2_000, 7, RAUR), Observed::Running);
        assert_eq!(encounter.boss().map(|boss| boss.id), Some(AULDOR));
        assert_eq!(encounter.snapshot(NOW_MS).total_damage, 107);
    }

    #[test]
    fn health_moves_the_bar_of_the_boss_being_fought() {
        let mut encounter = Encounter::new(EncounterOrigin::Live);
        feed_boss(&mut encounter, 1_000, 100, AULDOR);

        assert!(!encounter.health(RAUR, 0, 1_500));
        assert!(encounter.health(AULDOR, 640, 2_000));
        assert_eq!(encounter.boss().map(|boss| boss.hp), Some(640));
        assert!(!encounter.ended());
    }

    #[test]
    fn boss_health_at_zero_ends_the_encounter_as_a_clear() {
        let encounter = killed(5_000);

        assert!(encounter.ended());
        assert!(encounter.cleared());
        assert_eq!(encounter.boss().map(|boss| boss.hp), Some(0));
        let snapshot = encounter.snapshot(NOW_MS);
        assert_eq!(snapshot.total_damage, 1_000);
        assert_eq!(snapshot.duration_ms, 4_000);
    }

    #[test]
    fn boss_that_despawns_dead_is_a_kill() {
        let mut encounter = Encounter::new(EncounterOrigin::Live);
        feed_boss(&mut encounter, 1_000, 100, AULDOR);
        encounter.health(AULDOR, 40, 4_000);

        assert!(!encounter.despawn(RAUR, true, 4_500));
        assert!(encounter.despawn(AULDOR, true, 5_000));
        assert!(encounter.ended());
        assert!(encounter.cleared());
        assert_eq!(encounter.boss().map(|boss| boss.hp), Some(0));
    }

    #[test]
    fn despawn_after_the_killing_health_changes_nothing() {
        let mut encounter = killed(5_000);

        assert!(!encounter.despawn(AULDOR, true, 5_100));
        assert!(encounter.cleared());
    }

    #[test]
    fn boss_that_leaves_alive_ends_the_fight_as_a_try() {
        let mut encounter = Encounter::new(EncounterOrigin::Live);
        feed_boss(&mut encounter, 1_000, 100, AULDOR);
        encounter.health(AULDOR, 640, 2_000);

        assert!(encounter.despawn(AULDOR, false, 3_000));
        assert!(encounter.ended());
        assert!(!encounter.cleared());
        assert_eq!(encounter.boss().map(|boss| boss.hp), Some(640));
        assert_eq!(
            feed_boss(&mut encounter, 3_500, 7, RAUR),
            Observed::Fresh,
            "the boss back at full health is a new pull"
        );
    }

    #[test]
    fn boss_that_leaves_before_anyone_counted_hit_it_is_dropped() {
        let mut encounter = Encounter::new(EncounterOrigin::Live);
        encounter.observe(1_000, Some(&boss(AULDOR, "Divine Auldor")));

        assert!(encounter.despawn(AULDOR, false, 2_000));
        assert_eq!(encounter.boss(), None);
        assert!(!encounter.ended());
    }

    #[test]
    fn common_hits_wait_while_a_kill_is_on_screen() {
        let mut encounter = killed(5_000);

        assert_eq!(feed(&mut encounter, 5_000 + HOLD_MS - 1, 7), Observed::Held);
        assert!(encounter.cleared());
        assert_eq!(encounter.snapshot(NOW_MS).total_damage, 1_000);

        assert_eq!(feed(&mut encounter, 5_000 + HOLD_MS, 7), Observed::Fresh);
        assert!(!encounter.cleared());
        assert_eq!(encounter.boss(), None);
        assert_eq!(encounter.snapshot(NOW_MS).total_damage, 7);
    }

    #[test]
    fn another_boss_starts_right_after_a_kill() {
        let mut encounter = killed(5_000);

        assert_eq!(feed_boss(&mut encounter, 5_001, 7, RAUR), Observed::Fresh);
        assert!(!encounter.ended());
        assert!(!encounter.cleared());
        assert_eq!(encounter.boss().map(|boss| boss.id), Some(RAUR));
        assert_eq!(encounter.snapshot(NOW_MS).total_damage, 7);
    }

    #[test]
    fn kill_with_nothing_counted_leaves_no_result_to_hold() {
        let mut encounter = Encounter::new(EncounterOrigin::Live);
        encounter.observe(1_000, Some(&boss(AULDOR, "Divine Auldor")));

        assert!(encounter.health(AULDOR, 0, 2_000));
        assert_eq!(encounter.boss(), None);
        assert!(!encounter.ended());
        assert_eq!(feed(&mut encounter, 2_001, 7), Observed::Running);
        assert_eq!(encounter.snapshot(NOW_MS).total_damage, 7);
    }

    #[test]
    fn live_boss_shortens_the_quiet_window() {
        let mut encounter = Encounter::new(EncounterOrigin::Live);
        feed(&mut encounter, 1_000, 100);
        assert_eq!(encounter.idle_window(), Duration::from_millis(IDLE_MS));

        feed_boss(&mut encounter, 2_000, 7, AULDOR);
        assert_eq!(encounter.idle_window(), Duration::from_millis(WIPE_MS));

        encounter.end();
        assert_eq!(encounter.idle_window(), Duration::from_millis(IDLE_MS));
    }

    #[test]
    fn quiet_spell_with_the_boss_alive_is_a_try() {
        let mut encounter = Encounter::new(EncounterOrigin::Live);
        feed_boss(&mut encounter, 1_000, 100, AULDOR);
        encounter.health(AULDOR, 640, 2_000);

        assert!(encounter.end());
        assert!(encounter.ended());
        assert!(!encounter.cleared());
        assert_eq!(encounter.boss().map(|boss| boss.hp), Some(640));

        assert!(!encounter.health(AULDOR, 1_000, 40_000));
        assert_eq!(
            encounter.boss().map(|boss| boss.hp),
            Some(640),
            "the bar stays where the try stopped"
        );
    }

    #[test]
    fn hit_past_the_wipe_window_is_another_try() {
        let mut encounter = Encounter::new(EncounterOrigin::Replay);
        feed_boss(&mut encounter, 1_000, 100, AULDOR);
        assert_eq!(
            feed_boss(&mut encounter, 1_000 + WIPE_MS - 1, 50, AULDOR),
            Observed::Running
        );

        assert_eq!(
            feed_boss(&mut encounter, 1_000 + 2 * WIPE_MS - 1, 7, AULDOR),
            Observed::Fresh
        );
        assert_eq!(encounter.snapshot(NOW_MS).total_damage, 7);
        assert_eq!(encounter.boss().map(|boss| boss.id), Some(AULDOR));
    }

    #[test]
    fn boss_fight_nobody_counted_in_is_dropped_when_it_goes_quiet() {
        let mut encounter = Encounter::new(EncounterOrigin::Live);
        encounter.observe(1_000, Some(&boss(AULDOR, "Divine Auldor")));

        assert!(encounter.end(), "the boss bar goes away");
        assert_eq!(encounter.boss(), None);
        assert!(!encounter.ended());
        assert!(!encounter.end());
    }

    #[test]
    fn enrage_counts_from_the_first_hit_and_time_to_kill_follows_the_pace() {
        let mut encounter = Encounter::new(EncounterOrigin::Replay);
        feed_boss(&mut encounter, 1_000, 100, AULDOR);
        feed_boss(&mut encounter, 11_000, 900, AULDOR);
        encounter.health(AULDOR, 500, 11_000);

        assert_eq!(
            outlook(&encounter),
            (
                Some(5_000),
                Some(Enrage {
                    total_ms: 240_000,
                    remaining_ms: 230_000,
                    kills_before_enrage: Some(true),
                    disputed: false,
                })
            )
        );
    }

    #[test]
    fn live_enrage_keeps_counting_between_hits() {
        let mut encounter = Encounter::new(EncounterOrigin::Live);
        feed_boss(&mut encounter, 1_000, 100, AULDOR);

        let (_, enrage) = encounter.outlook(&encounter.snapshot(31_000), 31_000);
        assert_eq!(enrage.map(|enrage| enrage.remaining_ms), Some(210_000));
    }

    #[test]
    fn boss_without_a_rage_time_has_a_time_to_kill_and_no_countdown() {
        let mut encounter = Encounter::new(EncounterOrigin::Replay);
        let raur = Boss {
            npc_code: RAUR_CODE,
            ..boss(RAUR, "Guardian Captain Raur")
        };
        encounter.observe(1_000, Some(&raur));
        encounter.apply(boss_hit(1_000, 1_000));
        encounter.observe(11_000, Some(&raur));
        encounter.apply(boss_hit(11_000, 1_000));

        assert_eq!(outlook(&encounter), (Some(5_000), None));
    }

    #[test]
    fn no_countdown_once_the_fight_is_over() {
        let mut encounter = killed(5_000);
        assert_eq!(outlook(&encounter), (None, None));

        encounter = Encounter::new(EncounterOrigin::Live);
        feed_boss(&mut encounter, 1_000, 100, AULDOR);
        encounter.end();
        assert_eq!(outlook(&encounter), (None, None));
    }

    #[test]
    fn training_dummy_is_shown_like_a_boss_but_never_fought_like_one() {
        let mut encounter = Encounter::new(EncounterOrigin::Replay);
        feed(&mut encounter, 1_000, 100);

        assert_eq!(
            encounter.observe(2_000, Some(&scarecrow())),
            Observed::Fresh
        );
        encounter.apply(boss_hit(2_000, 500));
        encounter.apply(boss_hit(9_000, 500));
        assert!(encounter.dummy());
        assert_eq!(
            encounter.boss().map(|boss| boss.name.as_str()),
            Some("Training Scarecrow")
        );
        assert_eq!(encounter.idle_window(), Duration::from_millis(IDLE_MS));
        assert_eq!(outlook(&encounter), (None, None));

        assert!(encounter.health(SCARECROW, 0, 9_500));
        assert!(!encounter.despawn(SCARECROW, true, 9_600));
        assert!(!encounter.ended() && !encounter.cleared());
        assert_eq!(
            encounter.observe(9_000 + WIPE_MS, Some(&scarecrow())),
            Observed::Running,
            "a dummy has no wipe window"
        );
        assert_eq!(
            feed(&mut encounter, 9_000 + WIPE_MS + 1, 7),
            Observed::Running
        );
    }

    #[test]
    fn boss_hit_takes_over_from_a_training_dummy() {
        let mut encounter = Encounter::new(EncounterOrigin::Live);
        encounter.observe(1_000, Some(&scarecrow()));
        encounter.apply(boss_hit(1_000, 500));

        assert_eq!(feed_boss(&mut encounter, 2_000, 7, AULDOR), Observed::Fresh);
        assert!(!encounter.dummy());
        assert_eq!(encounter.boss().map(|boss| boss.id), Some(AULDOR));
        assert_eq!(
            encounter.observe(3_000, Some(&scarecrow())),
            Observed::Running,
            "the boss fight stays"
        );
        assert_eq!(encounter.boss().map(|boss| boss.id), Some(AULDOR));
    }

    #[test]
    fn manual_reset_forgets_the_boss() {
        let mut encounter = killed(5_000);
        encounter.reset();

        assert_eq!(encounter.boss(), None);
        assert!(!encounter.cleared());
        assert_eq!(feed(&mut encounter, 5_001, 7), Observed::Running);
    }

    #[test]
    fn windows_come_from_the_timing() {
        let timing = Timing {
            quiet: Duration::from_millis(500),
            wipe: Duration::from_millis(200),
            result_hold: Duration::from_millis(300),
        };
        let mut encounter = Encounter::with_timing(EncounterOrigin::Live, timing);
        feed_boss(&mut encounter, 1_000, 100, AULDOR);
        assert_eq!(feed_boss(&mut encounter, 1_200, 7, AULDOR), Observed::Fresh);
        encounter.health(AULDOR, 0, 1_300);
        assert_eq!(feed(&mut encounter, 1_599, 7), Observed::Held);
        assert_eq!(feed(&mut encounter, 1_600, 7), Observed::Fresh);
        assert_eq!(feed(&mut encounter, 2_099, 7), Observed::Running);
        assert_eq!(feed(&mut encounter, 2_599, 7), Observed::Fresh);
    }

    fn auldor_at(hp: u64) -> Boss {
        Boss {
            hp,
            ..boss(AULDOR, "Divine Auldor")
        }
    }

    fn gauge(left: u32, broken: bool) -> StaggerGauge {
        StaggerGauge {
            left,
            max: 1_800,
            locked: false,
            broken,
        }
    }

    #[test]
    fn combat_flag_opens_the_boss_fight_before_the_first_hit() {
        let mut encounter = Encounter::new(EncounterOrigin::Live);
        feed(&mut encounter, 1_000, 100);

        let opened = encounter.combat(&auldor_at(1_000), true, 2_000);
        assert_eq!(opened, Some(Observed::Fresh));
        assert_eq!(encounter.boss().map(|boss| boss.id), Some(AULDOR));
        assert_eq!(encounter.snapshot(NOW_MS).total_damage, 0);
        assert_eq!(
            feed_boss(&mut encounter, 2_150, 300, AULDOR),
            Observed::Running
        );
        assert_eq!(
            encounter.combat(&auldor_at(990), true, 2_200),
            Some(Observed::Running),
            "the flag again on the running fight changes nothing"
        );
    }

    #[test]
    fn boss_leaving_combat_alive_is_a_try_and_the_next_pull_a_fresh_fight() {
        let mut encounter = Encounter::new(EncounterOrigin::Live);
        encounter.combat(&auldor_at(1_000), true, 1_000);
        feed_boss(&mut encounter, 1_100, 300, AULDOR);
        encounter.health(AULDOR, 700, 1_100);

        assert!(encounter.combat(&auldor_at(700), false, 5_000).is_some());
        assert!(encounter.ended());
        assert!(!encounter.cleared());
        assert_eq!(
            encounter.combat(&auldor_at(1_000), true, 9_000),
            Some(Observed::Fresh)
        );
        assert!(!encounter.ended());
    }

    #[test]
    fn boss_leaving_combat_at_zero_health_is_a_kill() {
        let mut encounter = Encounter::new(EncounterOrigin::Live);
        feed_boss(&mut encounter, 1_000, 300, AULDOR);

        assert!(encounter.combat(&auldor_at(0), false, 2_000).is_some());
        assert!(encounter.cleared());
        assert_eq!(encounter.combat(&auldor_at(0), false, 2_050), None);
    }

    #[test]
    fn other_boss_leaving_combat_does_not_end_the_fight() {
        let mut encounter = Encounter::new(EncounterOrigin::Live);
        feed_boss(&mut encounter, 1_000, 300, AULDOR);

        assert_eq!(encounter.combat(&boss(RAUR, "Raur"), false, 2_000), None);
        assert!(!encounter.ended());
    }

    #[test]
    fn change_of_map_ends_a_boss_fight_as_a_try() {
        let mut encounter = Encounter::new(EncounterOrigin::Live);
        assert!(
            !encounter.change_map(600_013, None),
            "the first map ends nothing"
        );
        feed_boss(&mut encounter, 1_000, 300, AULDOR);

        assert!(!encounter.change_map(600_013, None), "the same map again");
        assert!(!encounter.ended());
        assert!(encounter.change_map(1, Some("Tutorial Map".to_owned())));
        assert!(encounter.ended());
        assert!(!encounter.cleared());
        assert_eq!(
            encounter.map(),
            Some(&MapView {
                id: 1,
                name: Some("Tutorial Map".to_owned())
            })
        );
    }

    #[test]
    fn change_of_map_ends_a_common_encounter() {
        let mut encounter = Encounter::new(EncounterOrigin::Live);
        encounter.change_map(600_013, None);
        feed(&mut encounter, 1_000, 100);

        assert!(encounter.change_map(1, None));
        assert!(encounter.ended());
    }

    #[test]
    fn wipe_ends_a_boss_fight_at_once_as_a_try() {
        let mut encounter = Encounter::new(EncounterOrigin::Live);
        feed(&mut encounter, 1_000, 100);
        assert!(!encounter.wipe(), "no boss, nothing to wipe on");

        feed_boss(&mut encounter, 2_000, 300, AULDOR);
        assert!(encounter.wipe());
        assert!(encounter.ended());
        assert!(!encounter.cleared());
        assert!(!encounter.wipe());
    }

    #[test]
    fn wipe_on_a_training_dummy_changes_nothing() {
        let mut encounter = Encounter::new(EncounterOrigin::Live);
        encounter.observe(1_000, Some(&scarecrow()));
        encounter.apply(boss_hit(1_000, 500));

        assert!(!encounter.wipe());
        assert!(!encounter.ended());
    }

    #[test]
    fn deaths_count_in_the_running_encounter_and_dead_since_follows_its_clock() {
        let mut encounter = Encounter::new(EncounterOrigin::Live);
        feed_boss(&mut encounter, 1_000, 300, AULDOR);
        encounter.death(1, 4_000);

        let state = encounter.player_state(1, Some(1_000));
        assert_eq!((state.deaths, state.dead_since_ms), (1, Some(3_000)));
        assert!(encounter.revive(1));
        assert_eq!(encounter.player_state(1, Some(1_000)).dead_since_ms, None);
        encounter.death(1, 6_000);
        assert_eq!(encounter.player_state(1, Some(1_000)).deaths, 2);

        encounter.health(AULDOR, 0, 7_000);
        encounter.revive(1);
        encounter.death(1, 8_000);
        let after = encounter.player_state(1, Some(1_000));
        assert_eq!(after.deaths, 2, "a death after the kill is not the fight's");
        assert!(after.dead_since_ms.is_some());
    }

    #[test]
    fn dead_state_outlives_the_encounter_and_deaths_do_not() {
        let mut encounter = Encounter::new(EncounterOrigin::Live);
        feed_boss(&mut encounter, 1_000, 300, AULDOR);
        encounter.death(1, 2_000);
        encounter.health(AULDOR, 0, 3_000);

        feed_boss(&mut encounter, 70_000, 100, RAUR);
        let state = encounter.player_state(1, Some(70_000));
        assert_eq!(state.deaths, 0);
        assert_eq!(state.dead_since_ms, Some(0));
    }

    #[test]
    fn stagger_is_credited_per_player_and_moves_the_boss_gauge() {
        let mut encounter = Encounter::new(EncounterOrigin::Live);
        feed_boss(&mut encounter, 1_000, 300, AULDOR);

        assert!(encounter.stagger(AULDOR, gauge(1_790, false), 10, Some(1)));
        assert!(encounter.stagger(AULDOR, gauge(1_780, false), 10, None));
        assert!(encounter.stagger(AULDOR, gauge(0, true), 1_780, Some(1)));
        assert!(!encounter.stagger(RAUR, gauge(100, false), 5, Some(1)));

        assert_eq!(encounter.player_state(1, None).stagger, 1_790);
        assert_eq!(encounter.stagger_unattributed, 10);
        assert_eq!(
            encounter.boss().and_then(|boss| boss.stagger),
            Some(gauge(0, true))
        );
    }

    #[test]
    fn combat_power_is_kept_across_encounters() {
        let mut encounter = Encounter::new(EncounterOrigin::Live);
        encounter.set_combat_power(1, Some(257_757));
        feed(&mut encounter, 1_000, 100);
        encounter.reset();

        assert_eq!(encounter.player_state(1, None).combat_power, Some(257_757));
        assert_eq!(encounter.player_state(2, None).combat_power, None);
    }
}
