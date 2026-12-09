//! Splits the stream of hits into encounters. A boss fight opens when the boss enters
//! combat or takes its first hit, and closes when the boss dies, leaves combat, the party
//! wipes, the map changes or the fight goes quiet. A live kill stays on screen until its
//! result timeout or the next boss fight; anything else is over after a quiet spell, and
//! the next hit starts a fresh encounter. A training dummy opens an encounter like a boss
//! but ends only like a common one, unless a dummy run is on: a run starts the meter over
//! and ends the encounter by its own clock. A hit the target avoided and a heal are counted
//! by the encounter under way and open or extend none.

use std::{
    collections::{HashMap, HashSet},
    time::Duration,
};

use neha_catalog::BossRage;
use neha_core::{
    CombatEvent, EncounterOrigin, EncounterSnapshot, Meter, Player, TargetKind, enrage_countdown,
    time_to_kill_ms,
};
use serde::Serialize;

use crate::dummy::{self, Blow, CancelReason, Routed, Runs};
use crate::ledger::{Absorbed, CastEnd, EffectChange, Ledger, LedgerView, Mend, Taken};
use crate::rdps::{Boost, PlayerRdps, Rdps};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(into = "BossView")]
pub struct Boss {
    pub id: u64,
    pub name: String,
    pub hp: u64,
    pub max_hp: u64,
    pub npc_code: u32,
    pub dummy: bool,
    /// `None` for a boss without a gauge.
    pub stagger: Option<StaggerGauge>,
}

/// What the windows are told of a boss: where the catalog places it, in place of its code.
#[derive(Serialize)]
struct BossView {
    id: u64,
    name: String,
    hp: u64,
    max_hp: u64,
    stagger: Option<StaggerGauge>,
    dungeon: Option<&'static str>,
    difficulty: Option<&'static str>,
}

impl From<Boss> for BossView {
    fn from(boss: Boss) -> Self {
        let place = neha_catalog::npc_dungeon(boss.npc_code);
        Self {
            id: boss.id,
            name: boss.name,
            hp: boss.hp,
            max_hp: boss.max_hp,
            stagger: boss.stagger,
            dungeon: place.map(|place| place.dungeon),
            difficulty: place.and_then(|place| place.difficulty),
        }
    }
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
    /// The effects on the hitter and the target when it landed.
    pub boosts: Vec<Boost>,
}

impl Hit {
    /// The target avoided the hit, which dealt nothing.
    pub fn avoided(&self) -> bool {
        self.event.as_ref().is_some_and(|event| event.evaded)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timing {
    /// Without a boss, this long without a hit closes the encounter.
    pub quiet: Duration,
    /// With a boss alive, this long without a hit means the party gave up or wiped.
    pub wipe: Duration,
    /// How long hits on common targets are held after a dummy run.
    pub result_hold: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            quiet: Duration::from_secs(30),
            wipe: Duration::from_secs(30),
            result_hold: Duration::from_secs(60),
        }
    }
}

#[derive(Debug, Default)]
struct ActivityClock {
    elapsed_ms: u64,
    since_ms: Option<u64>,
}

impl ActivityClock {
    fn start(&mut self, timestamp_ms: u64) {
        self.since_ms.get_or_insert(timestamp_ms);
    }

    fn stop(&mut self, timestamp_ms: u64) {
        if let Some(since) = self.since_ms.take() {
            self.elapsed_ms = self
                .elapsed_ms
                .saturating_add(timestamp_ms.saturating_sub(since));
        }
    }

    fn elapsed_ms(&self, snapshot: &EncounterSnapshot) -> u64 {
        let end_ms = snapshot
            .started_at_ms
            .map_or(0, |start| start.saturating_add(snapshot.duration_ms));
        self.elapsed_ms.saturating_add(
            self.since_ms
                .map_or(0, |since| end_ms.saturating_sub(since)),
        )
    }
}

#[derive(Debug, Default)]
struct BossActivity {
    total: ActivityClock,
    players: HashMap<u64, ActivityClock>,
    active_players: usize,
}

impl BossActivity {
    fn apply(&mut self, event: &CombatEvent) {
        if event.evaded {
            return;
        }
        let player = self.players.entry(event.source.id).or_default();
        match event.target_kind {
            TargetKind::Boss if player.since_ms.is_none() => {
                if self.active_players == 0 {
                    self.total.start(event.timestamp_ms);
                }
                self.active_players += 1;
                player.start(event.timestamp_ms);
            }
            TargetKind::Normal if player.since_ms.is_some() => {
                player.stop(event.timestamp_ms);
                self.active_players -= 1;
                if self.active_players == 0 {
                    self.total.stop(event.timestamp_ms);
                }
            }
            TargetKind::Boss | TargetKind::Normal => {}
        }
    }

    fn elapsed_ms(&self, snapshot: &EncounterSnapshot, player: Option<u64>) -> u64 {
        let empty = ActivityClock::default();
        let clock = match player {
            Some(id) => self.players.get(&id).unwrap_or(&empty),
            None => &self.total,
        };
        clock.elapsed_ms(snapshot)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Observed {
    /// The hit belongs to the running encounter.
    Running,
    /// The hit opened an encounter and what the meter showed before was cleared.
    Fresh,
    /// The hit landed on a common target during the hold after a kill or a dummy run.
    Held,
    /// Kept off the meter: by a dummy run, or avoided by its target with no encounter
    /// under way to count it in.
    LeftOut,
    /// The target avoided the hit: the encounter under way counts it as that, and it is
    /// no sign the fight goes on.
    Avoided,
}

/// Told of an encounter the moment it ends, while it still is as it ended.
pub type EndListener = Box<dyn FnMut(&Encounter) + Send>;

pub struct Encounter {
    on_end: Option<EndListener>,
    meter: Meter,
    origin: EncounterOrigin,
    timing: Timing,
    boss_activity: BossActivity,
    last_hit_ms: Option<u64>,
    ended: bool,
    boss: Option<Boss>,
    pulled_at_ms: Option<u64>,
    rage: Option<BossRage>,
    cleared_at_ms: Option<u64>,
    run_ended_at_ms: Option<u64>,
    runs: Runs,
    healing: u64,
    deaths: HashMap<u64, u32>,
    stagger: HashMap<u64, u64>,
    stagger_unattributed: u64,
    ledger: Ledger,
    rdps: Rdps,
    // These outlive an encounter.
    dead: HashMap<u64, u64>,
    dead_bosses: HashSet<u64>,
    combat_power: HashMap<u64, u64>,
    map: Option<MapView>,
}

impl Encounter {
    pub fn new(origin: EncounterOrigin) -> Self {
        Self::with_timing(origin, Timing::default())
    }

    pub fn with_timing(origin: EncounterOrigin, timing: Timing) -> Self {
        Self {
            on_end: None,
            meter: Meter::new(origin),
            origin,
            timing,
            boss_activity: BossActivity::default(),
            last_hit_ms: None,
            ended: false,
            boss: None,
            pulled_at_ms: None,
            rage: None,
            cleared_at_ms: None,
            run_ended_at_ms: None,
            runs: runs_of(origin, dummy::Timing::default()),
            healing: 0,
            deaths: HashMap::new(),
            stagger: HashMap::new(),
            stagger_unattributed: 0,
            ledger: Ledger::default(),
            rdps: Rdps::default(),
            dead: HashMap::new(),
            dead_bosses: HashSet::new(),
            combat_power: HashMap::new(),
            map: None,
        }
    }

    #[cfg(test)]
    pub fn with_run_timing(mut self, timing: dummy::Timing) -> Self {
        self.runs = runs_of(self.origin, timing);
        self
    }

    /// `listener` is called at every end from now on: a kill, a try, a run that ended, a
    /// quiet spell or a change of map.
    pub fn on_end(&mut self, listener: EndListener) {
        self.on_end = Some(listener);
    }

    // What the end shows has to be in place before this is called.
    fn close(&mut self) {
        self.ended = true;
        if let Some(mut listener) = self.on_end.take() {
            listener(self);
            self.on_end = Some(listener);
        }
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
        match hit.boss.as_ref() {
            Some(boss) if boss.hp > 0 => {
                self.dead_bosses.remove(&boss.id);
            }
            Some(boss) if self.dead_bosses.contains(&boss.id) => return Observed::LeftOut,
            _ => {}
        }
        if hit.event.as_ref().is_some_and(|event| {
            event.target_kind == TargetKind::Boss && self.dead_bosses.contains(&event.target_id)
        }) {
            return Observed::LeftOut;
        }
        let dummy = hit.boss.as_ref().filter(|boss| boss.dummy);
        let avoided = hit.avoided();
        let blow = Blow {
            timestamp_ms: hit.timestamp_ms,
            own: hit.own,
            on_dummy: dummy.is_some(),
            direct: hit.event.as_ref().is_some_and(|event| !event.over_time),
            avoided,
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
            _ if avoided => {
                if self.under_way(hit.timestamp_ms) {
                    Observed::Avoided
                } else {
                    Observed::LeftOut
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
            self.run_ended_at_ms = Some(timestamp_ms);
            self.close();
        }
    }

    /// A counted hit opened the encounter and neither its end nor a quiet spell closed it.
    pub fn under_way(&self, timestamp_ms: u64) -> bool {
        !self.ended && self.has_hits() && !self.quiet_at(timestamp_ms)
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
            if boss.hp == 0 && self.dead_bosses.contains(&boss.id) {
                return None;
            }
            if boss.hp > 0 {
                self.dead_bosses.remove(&boss.id);
            }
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
        if boss.is_none() && self.holds_common_hits(timestamp_ms) {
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
            "encounter: boss try, {reason}: {} actor={} hp={}/{} deaths={} stagger_unattributed={} healing={}",
            boss.name,
            boss.id,
            boss.hp,
            boss.max_hp,
            self.deaths.values().sum::<u32>(),
            self.stagger_unattributed,
            self.healing
        );
        self.close();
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
        let changed = left.is_some_and(|left| left != id);
        let ended = changed && !self.ended && self.leave_map();
        if changed {
            let keep = self.keeps_effects_from();
            let at = self.last_hit_ms.unwrap_or_default();
            self.ledger.end_effects(at, |from| from <= keep);
        }
        self.map = Some(MapView { id, name });
        ended
    }

    // The map is still the one that was left, which is where what ends here was fought.
    fn leave_map(&mut self) -> bool {
        self.runs.abandon(CancelReason::MapChange);
        if self.boss_fight_running() {
            self.close_try("the map changed");
            return true;
        }
        let ended = self.has_hits() || self.boss.is_some();
        if self.has_hits() {
            log::info!(
                "encounter: ended, the map changed, healing={}",
                self.healing
            );
            self.close();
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
            self.ledger.death(id, timestamp_ms);
        }
        true
    }

    // Hits and heals on players count like heals: in the encounter under way only, and
    // not while a dummy run is on.
    fn counts_on_players(&self, timestamp_ms: u64) -> bool {
        self.under_way(timestamp_ms) && !self.runs.running()
    }

    /// Notes a hit an enemy dealt to a player. Returns whether the fight counted it.
    pub fn taken(&mut self, taken: &Taken) -> bool {
        let counted = self.counts_on_players(taken.timestamp_ms);
        self.ledger.taken(taken, counted);
        counted
    }

    /// Notes the share of a hit a barrier took. Returns whether the fight counted it.
    pub fn absorbed(&mut self, absorbed: &Absorbed) -> bool {
        let counted = self.counts_on_players(absorbed.timestamp_ms);
        self.ledger.absorbed(absorbed, counted);
        counted
    }

    // An effect that starts after the last hit of a fight that ended can count in none.
    fn keeps_effects_from(&self) -> u64 {
        match self.last_hit_ms {
            Some(last) if self.ended => last,
            Some(_) => u64::MAX,
            None => 0,
        }
    }

    /// Returns whether the windows show what changed.
    pub fn effect(&mut self, change: &EffectChange) -> bool {
        let keep = self.keeps_effects_from();
        self.ledger.effect(change, |from| from <= keep);
        self.under_way(change.timestamp_ms)
    }

    pub fn effect_end(&mut self, target: u64, slot: u32, timestamp_ms: u64) -> bool {
        let keep = self.keeps_effects_from();
        self.ledger
            .effect_end(target, slot, timestamp_ms, |from| from <= keep);
        self.under_way(timestamp_ms)
    }

    /// What the fight did to the players besides damage, for the snapshot it goes with.
    pub fn ledger(&self, snapshot: &EncounterSnapshot) -> LedgerView {
        let boss = self.boss.as_ref().map(|boss| boss.id);
        self.ledger
            .view(snapshot.started_at_ms, snapshot.duration_ms, boss)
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
        self.boss_activity.apply(&event);
        self.meter.apply(event);
    }

    /// Counts a hit and splits it among the effects on it. A caster credited with a share
    /// gets a row, so the rows add up to the fight's damage. A dummy run is the local
    /// player's alone: nobody else is credited in it.
    pub fn apply_boosted(&mut self, event: CombatEvent, boosts: &[Boost]) {
        self.boss_activity.apply(&event);
        let credit_others = !self.runs.running();
        for caster in self.rdps.add(&event, boosts, credit_others) {
            self.meter.apply_heal(&caster, 0, event.timestamp_ms);
        }
        self.meter.apply(event);
    }

    /// What the effects of players added to each other's hits, by player.
    pub fn rdps(&self) -> std::collections::HashMap<u64, PlayerRdps> {
        self.rdps.view()
    }

    /// Notes how a cast ended. Returns whether the fight under way counted it.
    pub fn cast_end(&mut self, cast: &CastEnd) -> bool {
        let counted = self.counts_on_players(cast.timestamp_ms);
        if counted {
            self.ledger.cast_end(cast);
        }
        counted
    }

    /// Counts what a player healed, `own` when it is the local player. A heal opens no
    /// encounter and keeps none open: one that comes with none under way is nobody's, and
    /// a dummy run takes the local player's only. Returns whether it was counted.
    pub fn heal(&mut self, player: &Player, mend: &Mend, own: bool, timestamp_ms: u64) -> bool {
        if !self.under_way(timestamp_ms) || (self.runs.running() && !own) {
            return false;
        }
        let amount = mend.amount;
        self.ledger.heal(mend);
        self.meter.apply_heal(player, amount, timestamp_ms);
        self.healing = self.healing.saturating_add(amount);
        true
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
        self.dead_bosses.insert(id);
        let snapshot = self.meter.snapshot(0);
        log::info!(
            "encounter: boss killed: {} actor={} damage={} duration_ms={} players={} deaths={} stagger_unattributed={} healing={}",
            boss.name,
            boss.id,
            snapshot.total_damage,
            snapshot.duration_ms,
            snapshot.players.len(),
            self.deaths.values().sum::<u32>(),
            self.stagger_unattributed,
            self.healing
        );
        if self.has_hits() {
            self.cleared_at_ms = Some(timestamp_ms);
            self.close();
        } else {
            // Nobody counted took part, so there is no result worth keeping up.
            self.boss = None;
        }
        true
    }

    /// The boss left the world. Dead, it is a kill the health frames did not report; alive,
    /// it reset or went out of sight, and the fight ends as a try. A common target's death
    /// clears a live non-boss encounter, but never an add's boss encounter. Returns false
    /// when the death does not change what the windows show.
    pub fn despawn(&mut self, id: u64, died: bool, timestamp_ms: u64) -> bool {
        let current = self
            .boss
            .as_ref()
            .is_some_and(|boss| boss.id == id && !boss.dummy);
        if died && current {
            self.dead_bosses.insert(id);
        }
        if died
            && self.origin == EncounterOrigin::Live
            && self.boss.is_none()
            && self
                .meter
                .events()
                .iter()
                .any(|event| event.target_id == id)
        {
            self.reset();
            return true;
        }
        if self.ended || !current {
            return false;
        }
        if died {
            let boss = self.boss.as_ref().unwrap();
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

    /// Closes the running encounter after a quiet spell. A live boss result clears when
    /// its quiet timer expires. Returns false when nothing the windows show changed.
    pub fn end(&mut self) -> bool {
        if self.expire_run() {
            return true;
        }
        if self.origin == EncounterOrigin::Live && self.cleared() {
            self.reset();
            return true;
        }
        if self.ended {
            return false;
        }
        self.give_up(self.idle_window())
    }

    pub fn reset(&mut self) {
        self.meter.reset();
        self.boss_activity = BossActivity::default();
        self.runs.clear();
        self.ended = false;
        self.boss = None;
        self.pulled_at_ms = None;
        self.rage = None;
        self.cleared_at_ms = None;
        self.run_ended_at_ms = None;
        self.healing = 0;
        self.deaths.clear();
        self.stagger.clear();
        self.stagger_unattributed = 0;
        self.ledger.clear();
        self.rdps.clear();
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

    pub fn boss_activity_ms(&self, snapshot: &EncounterSnapshot, player: Option<u64>) -> u64 {
        self.boss_activity.elapsed_ms(snapshot, player)
    }

    fn give_up(&mut self, window: Duration) -> bool {
        let counted = self.has_hits();
        match &self.boss {
            Some(boss) if boss.dummy && counted => log::info!(
                "encounter: training dummy ended after {window:?} without a hit: {} actor={} healing={}",
                boss.name,
                boss.id,
                self.healing
            ),
            Some(boss) if counted => log::info!(
                "encounter: boss try: {} actor={} hp={}/{} after {window:?} without a hit, healing={}",
                boss.name,
                boss.id,
                boss.hp,
                boss.max_hp,
                self.healing
            ),
            Some(boss) => log::info!(
                "encounter: boss fight dropped, nobody counted hit {} actor={}",
                boss.name,
                boss.id
            ),
            None if counted => {
                log::info!(
                    "encounter: ended after {window:?} without a hit, healing={}",
                    self.healing
                );
            }
            None => {}
        }
        if counted {
            self.close();
            return true;
        }
        self.boss.take().is_some()
    }

    fn holds_common_hits(&self, timestamp_ms: u64) -> bool {
        if self.cleared() {
            return true;
        }
        self.run_ended_at_ms.is_some_and(|since| {
            u128::from(timestamp_ms.saturating_sub(since)) < self.timing.result_hold.as_millis()
        })
    }

    // The meter keeps a hit its target avoided, which is no hit of the encounter.
    fn has_hits(&self) -> bool {
        self.meter.events().iter().any(|event| !event.evaded)
    }
}

// Only a live session has runs of the user's own to keep.
fn runs_of(origin: EncounterOrigin, timing: dummy::Timing) -> Runs {
    let runs = Runs::new(origin != EncounterOrigin::Replay, timing);
    if origin == EncounterOrigin::Live {
        runs
    } else {
        runs.without_records()
    }
}

#[cfg(test)]
mod tests {
    use neha_core::{MeterStatus, Player, Skill, TargetKind};

    use super::*;

    const NOW_MS: u64 = 10_000_000;
    const IDLE_MS: u64 = 30_000;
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
            perfect: false,
            double: false,
            parried: false,
            evaded: false,
            extra_hits: 0,
            extra_damage: 0,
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
        let (on_end, saved) = std::sync::mpsc::channel();
        encounter.on_end(Box::new(move |encounter| {
            on_end
                .send((encounter.cleared(), encounter.boss().map(|boss| boss.hp)))
                .unwrap();
        }));

        assert!(!encounter.despawn(RAUR, true, 4_500));
        assert!(encounter.despawn(AULDOR, true, 5_000));
        assert_eq!(saved.recv().unwrap(), (true, Some(0)));
        assert!(encounter.ended() && encounter.cleared());
        assert_eq!(encounter.boss().map(|boss| boss.hp), Some(0));
        assert!(
            encounter.end(),
            "a live boss result clears after its idle timeout"
        );
        assert_eq!(encounter.snapshot(NOW_MS).status, MeterStatus::Idle);
    }

    #[test]
    fn despawn_after_the_killing_health_keeps_the_saved_kill() {
        let mut encounter = killed(5_000);

        assert!(!encounter.despawn(AULDOR, true, 5_100));
        assert!(encounter.ended() && encounter.cleared());
        assert_eq!(encounter.boss().map(|boss| boss.hp), Some(0));
        assert_eq!(feed(&mut encounter, 5_200, 7), Observed::Held);
    }

    #[test]
    fn living_boss_can_reuse_a_dead_boss_actor_id() {
        let mut encounter = killed(5_000);
        assert!(!encounter.despawn(AULDOR, true, 5_100));
        assert_eq!(encounter.combat(&auldor_at(0), true, 5_200), None);

        let late_hit = |timestamp_ms| Hit {
            timestamp_ms,
            boss: None,
            own: true,
            event: Some(CombatEvent {
                target_id: AULDOR,
                ..boss_hit(timestamp_ms, 50)
            }),
            boosts: Vec::new(),
        };
        assert_eq!(
            encounter.observe_hit(&late_hit(5_300), true),
            Observed::LeftOut
        );
        assert_eq!(encounter.snapshot(NOW_MS).total_damage, 1_000);

        assert_eq!(
            encounter.combat(&auldor_at(1_000), true, 6_000),
            Some(Observed::Fresh)
        );
        assert_eq!(feed_hit(&mut encounter, late_hit(6_100)), Observed::Running);
        assert_eq!(encounter.snapshot(NOW_MS).total_damage, 50);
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
    fn common_hits_never_replace_a_kill_before_the_next_boss() {
        let mut encounter = killed(5_000);

        for timestamp_ms in [5_000 + HOLD_MS - 1, 5_000 + HOLD_MS, 500_000] {
            assert_eq!(feed(&mut encounter, timestamp_ms, 7), Observed::Held);
            assert!(encounter.cleared());
            assert_eq!(encounter.snapshot(NOW_MS).total_damage, 1_000);
        }
    }

    #[test]
    fn adds_stay_in_the_boss_encounter_under_way() {
        let mut encounter = Encounter::new(EncounterOrigin::Live);
        feed_boss(&mut encounter, 1_000, 100, AULDOR);

        assert_eq!(feed(&mut encounter, 2_000, 7), Observed::Running);
        assert_eq!(encounter.boss().map(|boss| boss.id), Some(AULDOR));
        assert!(!encounter.ended());
        assert_eq!(encounter.snapshot(NOW_MS).total_damage, 107);
    }

    #[test]
    fn killed_boss_result_clears_after_idle_timeout() {
        let mut encounter = killed(5_000);
        assert_eq!(encounter.idle_window(), Duration::from_millis(IDLE_MS));

        assert!(encounter.end());
        assert_eq!(encounter.snapshot(NOW_MS).status, MeterStatus::Idle);
        assert!(!encounter.cleared());
        assert_eq!(encounter.boss(), None);
    }

    #[test]
    fn normal_mob_death_clears_non_boss_encounter() {
        let mut encounter = Encounter::new(EncounterOrigin::Live);
        feed(&mut encounter, 1_000, 100);

        assert!(encounter.despawn(9_000, true, 2_000));
        assert_eq!(encounter.snapshot(NOW_MS).status, MeterStatus::Idle);
        assert_eq!(encounter.snapshot(NOW_MS).total_damage, 0);
        assert!(!encounter.ended());
    }

    #[test]
    fn add_death_preserves_boss_encounter_and_damage() {
        let mut encounter = Encounter::new(EncounterOrigin::Live);
        feed_boss(&mut encounter, 1_000, 100, AULDOR);
        feed(&mut encounter, 2_000, 7);

        assert!(!encounter.despawn(9_000, true, 3_000));
        assert_eq!(encounter.boss().map(|boss| boss.id), Some(AULDOR));
        assert_eq!(encounter.snapshot(NOW_MS).total_damage, 107);
        assert_eq!(encounter.snapshot(NOW_MS).total_boss_damage, 100);

        assert_eq!(
            feed_boss(&mut encounter, 4_000, 20, AULDOR),
            Observed::Running
        );
        let snapshot = encounter.snapshot(NOW_MS);
        assert_eq!(snapshot.started_at_ms, Some(1_000));
        assert_eq!(snapshot.total_damage, 127);
        assert_eq!(snapshot.total_boss_damage, 120);
        assert!(!encounter.ended());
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
    fn common_and_live_boss_encounters_use_thirty_second_idle_windows() {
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
        let mut encounter = Encounter::with_timing(
            EncounterOrigin::Replay,
            Timing {
                quiet: Duration::from_secs(60),
                ..Timing::default()
            },
        );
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
        assert_eq!(encounter.idle_window(), Duration::from_secs(60));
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
        assert_eq!(feed(&mut encounter, 1_600, 7), Observed::Held);
        assert_eq!(feed(&mut encounter, 5_000, 7), Observed::Held);
        assert_eq!(feed_boss(&mut encounter, 6_000, 7, RAUR), Observed::Fresh);
        assert_eq!(feed(&mut encounter, 6_199, 7), Observed::Running);
        assert_eq!(feed(&mut encounter, 6_399, 7), Observed::Fresh);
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

    fn avoided(timestamp_ms: u64, boss: Option<Boss>) -> Hit {
        Hit {
            boosts: Vec::new(),
            timestamp_ms,
            boss,
            own: true,
            event: Some(CombatEvent {
                evaded: true,
                ..hit(timestamp_ms, 0)
            }),
        }
    }

    fn on_scarecrow(timestamp_ms: u64, damage: u64) -> Hit {
        Hit {
            boosts: Vec::new(),
            timestamp_ms,
            boss: Some(scarecrow()),
            own: true,
            event: Some(hit(timestamp_ms, damage)),
        }
    }

    /// Feeds one hit the way the feed does: observed, then counted unless it is kept out.
    fn feed_hit(encounter: &mut Encounter, hit: Hit) -> Observed {
        let observed = encounter.observe_hit(&hit, true);
        if !matches!(observed, Observed::Held | Observed::LeftOut)
            && let Some(event) = hit.event
        {
            encounter.apply_boosted(event, &hit.boosts);
        }
        observed
    }

    // Debilitating Mark from the healer on the target.
    fn marked(mut hit: Hit) -> Hit {
        hit.boosts = vec![Boost {
            effect: neha_core::HitEffect {
                buff_id: 170_802_401,
                caster_id: 4,
                holder: neha_core::Holder::Target,
            },
            caster: Some(healer()),
        }];
        hit
    }

    #[test]
    fn a_caster_credited_with_a_share_gets_a_row_and_the_rows_add_up_to_the_fight() {
        let mut encounter = Encounter::new(EncounterOrigin::Live);
        let on_boss = |timestamp_ms, damage| Hit {
            boosts: Vec::new(),
            timestamp_ms,
            boss: Some(boss(AULDOR, "Divine Auldor")),
            own: true,
            event: Some(boss_hit(timestamp_ms, damage)),
        };
        feed_hit(&mut encounter, marked(on_boss(1_000, 11_570)));
        feed_hit(&mut encounter, marked(on_boss(2_000, 7)));
        feed_hit(&mut encounter, on_boss(3_000, 5_000));

        let snapshot = encounter.snapshot(NOW_MS);
        let rdps = encounter.rdps();
        let healer_row = snapshot
            .players
            .iter()
            .find(|player| player.player.id == 4)
            .expect("the healer has a row for what the mark gave");
        assert_eq!(healer_row.damage, 0);
        let given = rdps[&4].rdps_damage_given;
        // 11 570 × (1 − 1 / 1.157) is 1 570; the mark's share of 7 rounds to 1.
        assert_eq!(given, 1_571);
        assert_eq!(rdps[&1].rdps_damage_received, given);
        let kept: u64 = snapshot
            .players
            .iter()
            .map(|player| {
                let credit = rdps.get(&player.player.id).cloned().unwrap_or_default();
                player.damage - credit.rdps_damage_received + credit.rdps_damage_given
            })
            .sum();
        assert_eq!(kept, snapshot.total_damage);

        encounter.reset();
        assert!(encounter.rdps().is_empty());
    }

    #[test]
    fn nobody_else_is_credited_in_a_dummy_run() {
        let mut encounter = Encounter::new(EncounterOrigin::Live);
        feed_hit(&mut encounter, marked(on_scarecrow(1_000, 10_000)));
        feed_hit(&mut encounter, marked(on_scarecrow(2_000, 10_000)));
        assert!(encounter.rdps().is_empty());
        assert!(
            encounter
                .snapshot(NOW_MS)
                .players
                .iter()
                .all(|player| player.player.id != 4)
        );
    }

    fn mend(amount: u64) -> crate::ledger::Mend {
        crate::ledger::Mend {
            healer: 4,
            target: 1,
            skill: Skill {
                id: 17_090_230,
                name: "Healing Light".to_owned(),
            },
            amount,
            critical: false,
            over_time: false,
        }
    }

    fn healer() -> Player {
        Player {
            id: 4,
            name: "Rin".to_owned(),
            class_id: Some(17),
            class_name: "Cleric".to_owned(),
        }
    }

    #[test]
    fn avoided_hit_opens_no_encounter_whatever_it_was_aimed_at() {
        let mut encounter = Encounter::new(EncounterOrigin::Live);
        for target in [None, Some(boss(AULDOR, "Divine Auldor")), Some(scarecrow())] {
            assert_eq!(
                feed_hit(&mut encounter, avoided(1_000, target)),
                Observed::LeftOut
            );
        }

        let snapshot = encounter.snapshot(NOW_MS);
        assert_eq!(snapshot.status, MeterStatus::Idle);
        assert!(snapshot.players.is_empty());
        assert!(encounter.boss().is_none());
        assert!(encounter.dummy_run(1_000).is_none());
        assert!(!encounter.end(), "there is nothing to end");
    }

    #[test]
    fn avoided_hit_is_counted_by_the_encounter_under_way_and_does_not_keep_it_open() {
        let mut encounter = Encounter::new(EncounterOrigin::Live);
        feed(&mut encounter, 1_000, 100);
        assert_eq!(
            feed_hit(&mut encounter, avoided(1_000 + IDLE_MS - 1, None)),
            Observed::Avoided
        );

        let snapshot = encounter.snapshot(0);
        let player = &snapshot.players[0];
        assert_eq!(
            (player.hits, player.evaded_hits, player.damage),
            (1, 1, 100)
        );
        assert_eq!(snapshot.duration_ms, 0, "the fight is as long as its hits");

        // The quiet window still runs from the hit that landed.
        assert_eq!(feed(&mut encounter, 1_000 + IDLE_MS, 7), Observed::Fresh);
        assert_eq!(encounter.snapshot(0).players[0].evaded_hits, 0);
    }

    #[test]
    fn avoided_hit_is_left_out_once_the_encounter_went_quiet_or_ended() {
        let mut encounter = Encounter::new(EncounterOrigin::Live);
        feed(&mut encounter, 1_000, 100);
        assert_eq!(
            feed_hit(&mut encounter, avoided(1_000 + IDLE_MS, None)),
            Observed::LeftOut
        );
        assert!(encounter.end());
        assert_eq!(
            feed_hit(&mut encounter, avoided(2_000, None)),
            Observed::LeftOut
        );
        assert_eq!(encounter.snapshot(0).players[0].evaded_hits, 0);
    }

    #[test]
    fn avoided_hit_does_not_pull_a_boss_or_hold_off_its_wipe_window() {
        let mut encounter = Encounter::new(EncounterOrigin::Live);
        let auldor = || Some(boss(AULDOR, "Divine Auldor"));
        feed(&mut encounter, 1_000, 100);
        assert_eq!(
            feed_hit(&mut encounter, avoided(2_000, auldor())),
            Observed::Avoided
        );
        assert!(
            encounter.boss().is_none(),
            "a miss is no first hit on a boss"
        );

        assert_eq!(
            feed_boss(&mut encounter, 3_000, 100, AULDOR),
            Observed::Fresh
        );
        feed_hit(&mut encounter, avoided(3_000 + WIPE_MS - 1, auldor()));
        assert!(
            !encounter.under_way(3_000 + WIPE_MS),
            "the try is over a wipe window after the last hit that landed"
        );
    }

    #[test]
    fn avoided_hit_neither_starts_a_dummy_run_nor_keeps_one_going() {
        let mut encounter = Encounter::new(EncounterOrigin::Replay);
        assert_eq!(
            feed_hit(&mut encounter, avoided(1_000, Some(scarecrow()))),
            Observed::LeftOut
        );
        assert!(!encounter.runs().running());
        assert!(encounter.boss().is_none());

        feed_hit(&mut encounter, on_scarecrow(2_000, 150));
        feed_hit(&mut encounter, on_scarecrow(5_000, 150));
        assert!(encounter.runs().running());
        assert_eq!(
            feed_hit(&mut encounter, avoided(9_000, Some(scarecrow()))),
            Observed::Avoided
        );
        assert_eq!(
            encounter.runs().deadline_ms(),
            Some(15_000),
            "ten seconds after the last hit that landed"
        );

        assert!(encounter.advance(15_000));
        let run = encounter.dummy_run(15_000).unwrap();
        assert_eq!(
            (run.state, run.elapsed_s, run.dps),
            (dummy::RunState::Cancelled, 3.0, 100.0)
        );
        let snapshot = encounter.snapshot(0);
        let player = &snapshot.players[0];
        assert_eq!(
            (player.damage, player.hits, player.evaded_hits),
            (300, 2, 1)
        );
        assert_eq!(snapshot.duration_ms, 3_000);
    }

    #[test]
    fn heal_counts_in_the_encounter_under_way_and_lists_a_healer_without_damage() {
        let mut encounter = Encounter::new(EncounterOrigin::Live);
        assert!(
            !encounter.heal(&healer(), &mend(500), false, 900),
            "no encounter to count it in"
        );
        feed(&mut encounter, 1_000, 100);
        assert!(encounter.heal(&healer(), &mend(400), false, 2_000));
        assert!(encounter.heal(&healer(), &mend(200), false, 3_000));

        let snapshot = encounter.snapshot(0);
        assert_eq!(snapshot.duration_ms, 0, "a heal is no hit of the fight");
        let rows: Vec<(&str, u64, u64, f64)> = snapshot
            .players
            .iter()
            .map(|row| (row.player.name.as_str(), row.damage, row.healing, row.hps))
            .collect();
        assert_eq!(rows, [("Neha", 100, 0, 0.0), ("Rin", 0, 600, 600.0)]);
    }

    #[test]
    fn heal_neither_keeps_an_encounter_open_nor_changes_one_that_ended() {
        let mut encounter = Encounter::new(EncounterOrigin::Live);
        feed(&mut encounter, 1_000, 100);
        assert!(encounter.heal(&healer(), &mend(600), false, 1_000 + IDLE_MS - 1));
        assert!(!encounter.heal(&healer(), &mend(600), false, 1_000 + IDLE_MS));
        assert_eq!(feed(&mut encounter, 1_000 + IDLE_MS, 7), Observed::Fresh);
        assert_eq!(
            encounter.snapshot(0).players.len(),
            1,
            "the healer went too"
        );

        assert!(encounter.end());
        assert!(!encounter.heal(&healer(), &mend(600), false, 1_500 + IDLE_MS));
        assert_eq!(encounter.snapshot(0).players.len(), 1);
    }

    #[test]
    fn dummy_run_counts_the_heals_of_the_local_player_only() {
        let mut encounter = Encounter::new(EncounterOrigin::Replay);
        feed_hit(&mut encounter, on_scarecrow(2_000, 150));
        let local = hit(0, 0).source;

        assert!(!encounter.heal(&healer(), &mend(600), false, 3_000));
        assert!(encounter.heal(&local, &mend(250), true, 3_000));
        assert_eq!(
            encounter.runs().deadline_ms(),
            Some(12_000),
            "a heal is no hit of the run"
        );

        let snapshot = encounter.snapshot(0);
        assert_eq!(snapshot.players.len(), 1);
        assert_eq!(snapshot.players[0].healing, 250);
    }

    #[test]
    fn boss_is_told_with_the_dungeon_and_difficulty_the_catalog_places_it_in() {
        let told = |npc_code| {
            let boss = Boss {
                npc_code,
                ..boss(AULDOR, "Divine Auldor")
            };
            serde_json::to_value(boss).unwrap()
        };

        assert_eq!(
            told(AULDOR_CODE),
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
        let no_difficulty = told(2_301_207);
        assert_eq!(
            no_difficulty["dungeon"],
            "Corroded Decontamination Facility"
        );
        assert!(no_difficulty["difficulty"].is_null());
        let unknown = told(1);
        assert!(unknown["dungeon"].is_null() && unknown["difficulty"].is_null());
        assert!(unknown.get("npc_code").is_none() && unknown.get("dummy").is_none());
    }
}
