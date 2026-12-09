//! Turns decoded protocol records into meter events, naming actors from the identity
//! frames seen so far.

use std::{
    collections::{BTreeMap, HashMap, HashSet, VecDeque},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
};

use neha_core::{CombatEvent, HitEffect, HitPosition, Holder, Player, Skill, TargetKind};
use neha_protocol::{
    BattleRecord, BuffChange, BuffEndRecord, BuffRecord, CastEndReason, CastEndRecord,
    CombatRecord, DamageRecord, DespawnRecord, HealthRecord, HitSide, IdentityRecord,
    PartyHealthRecord, PartyProfileRecord, PartyRecord, SpawnRecord, StaggerRecord,
};

use crate::encounter::{Boss, Hit, StaggerGauge};
use crate::ledger::{self, Absorbed, CastEnd, EffectChange, Mend, Taken};
use crate::rdps::Boost;

const UNKNOWN_CLASS: &str = "Unknown";
const BUFF_END_DIED: u8 = 19;
// Party health lags the target's own frames by about half a second, so for this long
// after one of those it may still tell the state from before.
const PARTY_HEALTH_LAG_MS: u64 = 1_500;
// Records held while the local player is unknown; a few seconds of a crowded area fit.
const HELD_LIMIT: usize = 50_000;
// Effects whose time ran out with no end frame are dropped this often.
const WORN_SWEEP_MS: u64 = 5_000;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Actor {
    name: String,
    job: Option<u8>,
    local: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FeedMessage {
    LocalPlayer(String),
    Hits(Vec<Hit>),
    BossHealth {
        timestamp_ms: u64,
        id: u64,
        hp: u64,
    },
    /// An NPC left the world; `died` when it had reached zero health.
    BossDespawn {
        timestamp_ms: u64,
        id: u64,
        died: bool,
    },
    /// Healing a counted player did to a player; `own` when the local player did it.
    Heal {
        timestamp_ms: u64,
        player: Player,
        amount: u64,
        own: bool,
        mend: Mend,
    },
    /// A hit an enemy landed on a player, or one the player avoided.
    Taken(Taken),
    /// The share of an enemy's hit a barrier on a player took.
    Absorbed(Absorbed),
    /// A timed effect on a player or a boss.
    Effect(EffectChange),
    EffectEnd {
        timestamp_ms: u64,
        target: u64,
        slot: u32,
    },
    /// A boss entered or left combat.
    BossCombat {
        timestamp_ms: u64,
        boss: Boss,
        in_combat: bool,
    },
    /// The local player was placed in a map, other than the one it was in.
    Map {
        timestamp_ms: u64,
        id: u32,
    },
    Death {
        timestamp_ms: u64,
        id: u64,
    },
    Revive {
        timestamp_ms: u64,
        id: u64,
    },
    /// The local player and every party member it knows of are dead.
    Wipe {
        timestamp_ms: u64,
    },
    /// The combat power of the player an actor is, `None` when not known.
    CombatPower {
        id: u64,
        combat_power: Option<u64>,
    },
    /// The stagger gauge of a boss moved; `drop` is what it lost, taken off by the actor
    /// `by` when one hit can be told apart as the cause.
    Stagger {
        timestamp_ms: u64,
        id: u64,
        gauge: StaggerGauge,
        drop: u64,
        by: Option<u64>,
    },
    /// Whether the local player has an effect on it that another player cast.
    OutsideBuff {
        timestamp_ms: u64,
        on: bool,
    },
    /// A cast of the local player ended, or an enemy's was interrupted.
    CastEnd(CastEnd),
    Latency {
        timestamp_ms: u64,
        ping_ms: u64,
    },
    Energy {
        timestamp_ms: u64,
        energy: u32,
        energy_bonus: u32,
    },
}

impl FeedMessage {
    /// When what the message tells happened; `None` for hits, which carry their own
    /// times, and for what has none.
    pub fn timestamp_ms(&self) -> Option<u64> {
        match self {
            Self::BossHealth { timestamp_ms, .. }
            | Self::BossDespawn { timestamp_ms, .. }
            | Self::BossCombat { timestamp_ms, .. }
            | Self::Map { timestamp_ms, .. }
            | Self::Death { timestamp_ms, .. }
            | Self::Revive { timestamp_ms, .. }
            | Self::Wipe { timestamp_ms }
            | Self::Stagger { timestamp_ms, .. }
            | Self::OutsideBuff { timestamp_ms, .. }
            | Self::EffectEnd { timestamp_ms, .. }
            | Self::Heal { timestamp_ms, .. }
            | Self::Latency { timestamp_ms, .. }
            | Self::Energy { timestamp_ms, .. } => Some(*timestamp_ms),
            Self::Taken(taken) => Some(taken.timestamp_ms),
            Self::Absorbed(absorbed) => Some(absorbed.timestamp_ms),
            Self::Effect(effect) => Some(effect.timestamp_ms),
            Self::CastEnd(cast) => Some(cast.timestamp_ms),
            Self::LocalPlayer(_) | Self::Hits(_) | Self::CombatPower { .. } => None,
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct Vital {
    dead: bool,
    // When the actor's own health or effects last changed what it is.
    direct_ms: Option<u64>,
}

// An effect slot on an actor, whoever it is: what a hit carries and whose barrier a
// tick names come from here.
#[derive(Debug, Clone, Copy)]
struct Worn {
    buff_id: u32,
    // The summoner for a summon's effect.
    caster: u32,
    from_ms: u64,
    // `None` for an effect without a time limit.
    until_ms: Option<u64>,
}

impl Worn {
    fn on_at(&self, timestamp_ms: u64) -> bool {
        self.from_ms <= timestamp_ms && self.until_ms.is_none_or(|until| until >= timestamp_ms)
    }
}

#[derive(Debug, Clone, Copy)]
struct StaggerHit {
    boss: u32,
    actor: u32,
    raw_skill_id: u32,
}

type Class = (u32, &'static str);

pub struct CombatFeed {
    actors: HashMap<u32, Actor>,
    // Identity frames only come with a zone load, so an actor met mid-zone has no job.
    // Damage ticks carry ids outside the class lines, hence the class is remembered.
    skill_classes: HashMap<u32, Class>,
    local: Option<u32>,
    // Names, because the identity frame of another player carries no server to tell two
    // characters of the same name apart.
    party: HashSet<String>,
    bosses: HashMap<u32, Boss>,
    // A summoned actor is never a row: its hits are its owner's, named by the spawn.
    summons: HashMap<u32, String>,
    // What the zone put there on its own, monsters and bosses: never a row either.
    npcs: HashSet<u32>,
    npc_names: HashMap<u32, String>,
    // The local player's name when no identity frame gave it: the owner of a summon that
    // appeared in the instant the local actor used a skill.
    local_name: Option<String>,
    last_local_use_ms: Option<u64>,
    // Until the local player is known nobody can be told apart from a stranger, so
    // nothing is decided: the records wait and are replayed in order once it is known.
    held: VecDeque<(u64, CombatRecord)>,
    held_dropped: u64,
    map: Option<u32>,
    vitals: HashMap<u32, Vital>,
    // The members other than the local player, by the ids their health comes with.
    party_actors: HashSet<u32>,
    // Hits on a boss in the instant the next stagger frame would come with.
    stagger_hits: Vec<StaggerHit>,
    stagger_hits_ms: u64,
    // What a skill takes off the gauge; the damage of the hit does not change it.
    stagger_sizes: HashMap<u32, u64>,
    // The local character's own frame carries no actor, and the actor changes with the map.
    local_power: Option<u64>,
    // By name: a member's profile may come before its actor is in sight.
    member_power: HashMap<String, u64>,
    powered: HashSet<u32>,
    // Effects other players cast on the local player, by slot, with when each runs out:
    // an end frame lost by the capture must not leave one on for good.
    outside_buffs: HashMap<u32, u64>,
    outside_buffed: bool,
    // By actor and slot; an ended slot stays to the end of its instant, since the tick of
    // a barrier that broke may come after the end frame.
    worn: HashMap<u32, BTreeMap<u32, Worn>>,
    worn_swept_ms: u64,
    show_others: Arc<AtomicBool>,
    sink: Option<mpsc::Sender<FeedMessage>>,
}

impl CombatFeed {
    pub fn new(sink: mpsc::Sender<FeedMessage>, show_others: Arc<AtomicBool>) -> Self {
        Self {
            actors: HashMap::new(),
            skill_classes: HashMap::new(),
            local: None,
            party: HashSet::new(),
            bosses: HashMap::new(),
            summons: HashMap::new(),
            npcs: HashSet::new(),
            npc_names: HashMap::new(),
            local_name: None,
            last_local_use_ms: None,
            held: VecDeque::new(),
            held_dropped: 0,
            map: None,
            vitals: HashMap::new(),
            party_actors: HashSet::new(),
            stagger_hits: Vec::new(),
            stagger_hits_ms: 0,
            stagger_sizes: HashMap::new(),
            local_power: None,
            member_power: HashMap::new(),
            powered: HashSet::new(),
            outside_buffs: HashMap::new(),
            outside_buffed: false,
            worn: HashMap::new(),
            worn_swept_ms: 0,
            show_others,
            sink: Some(sink),
        }
    }

    pub fn apply(&mut self, records: impl IntoIterator<Item = (u64, CombatRecord)>) {
        let mut ready = Vec::new();
        for (timestamp_ms, record) in records {
            if self.local.is_none() {
                if matches!(record, CombatRecord::ResourceStatus(_)) {
                    self.decide(vec![(timestamp_ms, record)]);
                    continue;
                }
                let Some(local) = local_actor(&record) else {
                    self.hold(timestamp_ms, record);
                    continue;
                };
                log::info!(
                    "combat: local actor={local} known, held records replayed={} dropped={}",
                    self.held.len(),
                    self.held_dropped
                );
                self.local = Some(local);
                self.send_power(local, self.local_power);
                ready.extend(std::mem::take(&mut self.held));
            }
            ready.push((timestamp_ms, record));
        }
        self.decide(ready);
    }

    fn hold(&mut self, timestamp_ms: u64, record: CombatRecord) {
        if self.held.is_empty() && self.held_dropped == 0 {
            log::info!("combat: holding records until the local player is known");
        }
        if self.held.len() == HELD_LIMIT {
            self.held.pop_front();
            self.held_dropped += 1;
        }
        self.held.push_back((timestamp_ms, record));
    }

    fn decide(&mut self, records: Vec<(u64, CombatRecord)>) {
        let mut hits = Vec::new();
        for (timestamp_ms, record) in records {
            match record {
                CombatRecord::Identity(identity) => self.identify(identity),
                // Taken by `apply` before anything is decided; an identity frame names the
                // same actor and more, so it is never overruled.
                CombatRecord::LocalActor(_) => {}
                CombatRecord::Damage(damage) => {
                    if !self.outside_buffs.is_empty() {
                        self.tell_outside_buffs(timestamp_ms, &mut hits);
                    }
                    // The wire does not tell a heal from a hit: what lands on a player is a
                    // heal, or the share of a monster's hit that a barrier took.
                    let on_player = self.is_player(damage.target_id);
                    let (heal, hit) = if on_player {
                        (self.heal(timestamp_ms, &damage), None)
                    } else {
                        (None, self.hit(timestamp_ms, &damage))
                    };
                    log::debug!(
                        "combat: damage actor={} target={} skill={} raw_skill={} damage={} crit={} side={:?} dot={} perfect={} double={} parried={} blocked={} perfect_block={} evaded={} extra_hits={} extra_hit_damage={} cast={:?} actor_heal={} on_player={} heal={} counted={} boss={}",
                        damage.actor_id,
                        damage.target_id,
                        damage.skill_id,
                        damage.raw_skill_id,
                        damage.damage,
                        damage.critical,
                        damage.side,
                        damage.over_time,
                        damage.perfect,
                        damage.double,
                        damage.parried,
                        damage.blocked,
                        damage.perfect_block,
                        damage.evaded,
                        damage.extra_hits,
                        damage.extra_hit_damage,
                        damage.cast_id,
                        damage.actor_heal,
                        on_player,
                        heal.is_some(),
                        hit.as_ref().is_some_and(|hit| hit.event.is_some()),
                        hit.as_ref().is_some_and(|hit| hit.boss.is_some())
                    );
                    hits.extend(hit);
                    if let Some(heal) = heal {
                        self.emit(&mut hits, heal);
                    } else if on_player && let Some(taken) = self.taken(timestamp_ms, &damage) {
                        self.emit(&mut hits, taken);
                    }
                }
                CombatRecord::Spawn(spawn) => self.spawn(timestamp_ms, &spawn),
                CombatRecord::Health(health) => self.health(timestamp_ms, health, &mut hits),
                CombatRecord::Party(party) => self.join(party),
                CombatRecord::Despawn(despawn) => {
                    if let Some(id) = self.despawn(despawn) {
                        self.emit(
                            &mut hits,
                            FeedMessage::BossDespawn {
                                timestamp_ms,
                                id,
                                died: despawn.died,
                            },
                        );
                    }
                }
                CombatRecord::Map(map) => {
                    if self.map != Some(map.map_id) {
                        log::info!("combat: map {} after {:?}", map.map_id, self.map);
                        if self.map.is_some() {
                            self.forget_actors();
                        }
                        self.map = Some(map.map_id);
                        self.emit(
                            &mut hits,
                            FeedMessage::Map {
                                timestamp_ms,
                                id: map.map_id,
                            },
                        );
                    }
                }
                CombatRecord::Battle(battle) => self.battle(timestamp_ms, battle, &mut hits),
                CombatRecord::PartyHealth(health) => {
                    self.party_health(timestamp_ms, health, &mut hits);
                }
                CombatRecord::BuffEnd(end) => self.buff_end(timestamp_ms, end, &mut hits),
                CombatRecord::Stagger(stagger) => self.stagger(timestamp_ms, stagger, &mut hits),
                // Several come in a row on a change of map, the last one complete.
                CombatRecord::CombatPower(power) => {
                    self.local_power = Some(u64::from(power.combat_power));
                    if let Some(local) = self.local {
                        self.send_power(local, self.local_power);
                    }
                }
                CombatRecord::PartyProfile(profile) => self.profile(&profile),
                CombatRecord::SkillUse(skill_use) => {
                    if self.local == Some(skill_use.actor_id) {
                        self.last_local_use_ms = Some(timestamp_ms);
                    }
                }
                CombatRecord::Buff(buff) => self.buff(timestamp_ms, buff, &mut hits),
                CombatRecord::CastEnd(end) => {
                    if let Some(cast) = self.cast_end(timestamp_ms, &end) {
                        self.emit(&mut hits, FeedMessage::CastEnd(cast));
                    }
                }
                CombatRecord::Latency(latency) => {
                    if let Some(ping_ms) = latency_ms(timestamp_ms, latency.client_ms) {
                        self.emit(
                            &mut hits,
                            FeedMessage::Latency {
                                timestamp_ms,
                                ping_ms,
                            },
                        );
                    }
                }
                CombatRecord::ResourceStatus(status) => {
                    if let Some(energy) = status.energy {
                        self.emit(
                            &mut hits,
                            FeedMessage::Energy {
                                timestamp_ms,
                                energy: energy.base,
                                energy_bonus: energy.bonus,
                            },
                        );
                    }
                }
                CombatRecord::EffectTrigger(_) => {}
            }
        }
        self.flush(&mut hits);
    }

    // The hits decoded ahead of a message happened before it, and the meter has to count
    // them first: the hit that kills comes ahead of the health it leaves.
    fn emit(&mut self, hits: &mut Vec<Hit>, message: FeedMessage) {
        self.flush(hits);
        self.send(message);
    }

    fn health(&mut self, timestamp_ms: u64, health: HealthRecord, hits: &mut Vec<Hit>) {
        if let Some(boss) = self.bosses.get_mut(&health.actor_id) {
            boss.hp = u64::from(health.hp);
            let message = FeedMessage::BossHealth {
                timestamp_ms,
                id: boss.id,
                hp: boss.hp,
            };
            self.emit(hits, message);
        } else if self.local == Some(health.actor_id) {
            self.vital(timestamp_ms, health.actor_id, health.hp > 0, true, hits);
        } else if health.hp > 0 && self.is_player(health.actor_id) {
            // Only a revive: another player's death is told by its effects and its party health.
            self.vital(timestamp_ms, health.actor_id, true, true, hits);
        }
    }

    fn party_health(&mut self, timestamp_ms: u64, health: PartyHealthRecord, hits: &mut Vec<Hit>) {
        if self.party_actors.insert(health.actor_id) {
            log::info!(
                "combat: party member actor={} name={:?} hp={}/{}",
                health.actor_id,
                self.actors.get(&health.actor_id).map(|actor| &actor.name),
                health.hp,
                health.max_hp
            );
        }
        self.vital(timestamp_ms, health.actor_id, health.hp > 0, false, hits);
    }

    fn buff(&mut self, timestamp_ms: u64, buff: BuffRecord, hits: &mut Vec<Hit>) {
        self.wear(timestamp_ms, &buff);
        let tracked = ledger::shown_effect(buff.buff_id)
            || neha_catalog::control_effect(buff.buff_id).is_some();
        if self.tracks_effects_on(buff.target_id) && tracked {
            let effect = EffectChange {
                timestamp_ms,
                target: u64::from(buff.target_id),
                slot: buff.instance,
                id: buff.buff_id,
                by: self.label(buff.caster_id),
                duration_ms: buff.duration_ms,
                change: buff.change,
            };
            self.emit(hits, FeedMessage::Effect(effect));
        }
        if self.local != Some(buff.target_id) {
            return;
        }
        if self.is_another_player(buff.caster_id) {
            log::debug!(
                "combat: effect {} on the local player cast by actor={} slot={} duration_ms={}",
                buff.buff_id,
                buff.caster_id,
                buff.instance,
                buff.duration_ms
            );
            self.outside_buffs
                .insert(buff.instance, timestamp_ms.saturating_add(buff.duration_ms));
        } else {
            self.outside_buffs.remove(&buff.instance);
        }
        self.tell_outside_buffs(timestamp_ms, hits);
    }

    // A summon stands for its owner; an actor that is neither a known player nor a summon
    // is taken as the world's, so a run is not called buffed for an effect of the place.
    fn is_another_player(&self, actor_id: u32) -> bool {
        match self.summons.get(&actor_id) {
            Some(owner) => self.actor_named(owner) != self.local,
            None => {
                self.local != Some(actor_id)
                    && (self.actors.contains_key(&actor_id)
                        || self.party_actors.contains(&actor_id))
            }
        }
    }

    fn tell_outside_buffs(&mut self, timestamp_ms: u64, hits: &mut Vec<Hit>) {
        self.outside_buffs.retain(|_, until| *until > timestamp_ms);
        let on = !self.outside_buffs.is_empty();
        if on != self.outside_buffed {
            self.outside_buffed = on;
            self.emit(hits, FeedMessage::OutsideBuff { timestamp_ms, on });
        }
    }

    fn wear(&mut self, timestamp_ms: u64, buff: &BuffRecord) {
        if timestamp_ms.saturating_sub(self.worn_swept_ms) >= WORN_SWEEP_MS {
            self.worn_swept_ms = timestamp_ms;
            for slots in self.worn.values_mut() {
                slots.retain(|_, worn| worn.until_ms.is_none_or(|until| until >= timestamp_ms));
            }
            self.worn.retain(|_, slots| !slots.is_empty());
        }
        let caster = match self.summons.get(&buff.caster_id) {
            Some(owner) => self.actor_named(owner).unwrap_or(buff.caster_id),
            None => buff.caster_id,
        };
        let slots = self.worn.entry(buff.target_id).or_default();
        let current = slots
            .get(&buff.instance)
            .filter(|worn| worn.buff_id == buff.buff_id && worn.on_at(timestamp_ms))
            .copied();
        let from_ms = match (buff.change, current) {
            (BuffChange::Applied, _) | (_, None) => timestamp_ms,
            (_, Some(worn)) => worn.from_ms,
        };
        let until_ms = match buff.change {
            _ if buff.duration_ms == u64::MAX => None,
            BuffChange::Extended => Some(from_ms.saturating_add(buff.duration_ms)),
            BuffChange::Applied | BuffChange::Renewed => {
                Some(timestamp_ms.saturating_add(buff.duration_ms))
            }
        };
        slots.insert(
            buff.instance,
            Worn {
                buff_id: buff.buff_id,
                caster,
                from_ms,
                until_ms,
            },
        );
    }

    /// The effects on the hitter and on the target when a hit landed. `hitter` is who the
    /// hit counts for: the summoner of a summon.
    fn boosts(&self, timestamp_ms: u64, damage: &DamageRecord, hitter: u32) -> Vec<Boost> {
        let mut boosts = Vec::new();
        for (actor, holder) in [
            (damage.actor_id, Holder::Hitter),
            (damage.target_id, Holder::Target),
        ] {
            let Some(slots) = self.worn.get(&actor) else {
                continue;
            };
            for worn in slots.values().filter(|worn| worn.on_at(timestamp_ms)) {
                let creditable = worn.caster != hitter
                    && self.is_player(worn.caster)
                    && self.counts(worn.caster, self.actors.get(&worn.caster));
                boosts.push(Boost {
                    effect: HitEffect {
                        buff_id: worn.buff_id,
                        caster_id: worn.caster,
                        holder,
                    },
                    caster: creditable.then(|| self.player(worn.caster)),
                });
            }
        }
        boosts
    }

    /// The local player's casts however they ended, and the enemies' that were
    /// interrupted. The frame never says who interrupted.
    fn cast_end(&self, timestamp_ms: u64, end: &CastEndRecord) -> Option<CastEnd> {
        let own = self.local == Some(end.actor_id);
        let enemy = !own
            && !self.summons.contains_key(&end.actor_id)
            && !self.is_player(end.actor_id)
            && !self.party_actors.contains(&end.actor_id);
        let skill = if own {
            named_skill(end.skill_id, end.raw_skill_id)
        } else if enemy && end.reason == CastEndReason::Interrupted {
            raw_skill(end.raw_skill_id)
        } else {
            return None;
        };
        Some(CastEnd {
            timestamp_ms,
            actor: u64::from(end.actor_id),
            source: self
                .label(end.actor_id)
                .unwrap_or_else(|| format!("#{}", end.actor_id)),
            skill,
            own,
            reason: end.reason,
        })
    }

    fn buff_end(&mut self, timestamp_ms: u64, end: BuffEndRecord, hits: &mut Vec<Hit>) {
        if let Some(worn) = self
            .worn
            .get_mut(&end.target_id)
            .and_then(|slots| slots.get_mut(&end.instance))
        {
            worn.until_ms = Some(
                worn.until_ms
                    .map_or(timestamp_ms, |until| until.min(timestamp_ms)),
            );
        }
        if self.tracks_effects_on(end.target_id) {
            let message = FeedMessage::EffectEnd {
                timestamp_ms,
                target: u64::from(end.target_id),
                slot: end.instance,
            };
            self.emit(hits, message);
        }
        if self.local == Some(end.target_id) && self.outside_buffs.remove(&end.instance).is_some() {
            self.tell_outside_buffs(timestamp_ms, hits);
        }
        let player = self.is_player(end.target_id) || self.party_actors.contains(&end.target_id);
        if end.reason == BUFF_END_DIED && player {
            self.vital(timestamp_ms, end.target_id, false, true, hits);
        }
    }

    /// Notes whether a player is alive; `direct` when the player's own frames say so
    /// rather than the party's view of it.
    fn vital(
        &mut self,
        timestamp_ms: u64,
        actor_id: u32,
        alive: bool,
        direct: bool,
        hits: &mut Vec<Hit>,
    ) {
        let vital = self.vitals.entry(actor_id).or_default();
        let lagging = !direct
            && vital
                .direct_ms
                .is_some_and(|at| timestamp_ms.saturating_sub(at) < PARTY_HEALTH_LAG_MS);
        if lagging || vital.dead != alive {
            return;
        }
        vital.dead = !alive;
        if direct {
            vital.direct_ms = Some(timestamp_ms);
        }
        let name = self.actors.get(&actor_id).map(|actor| actor.name.as_str());
        let id = u64::from(actor_id);
        if alive {
            log::info!("combat: revive actor={actor_id} name={name:?}");
            self.emit(hits, FeedMessage::Revive { timestamp_ms, id });
            return;
        }
        log::info!(
            "combat: death actor={actor_id} name={name:?} from {}",
            if direct {
                "its own frames"
            } else {
                "party health"
            }
        );
        self.emit(hits, FeedMessage::Death { timestamp_ms, id });
        if self.wiped() {
            log::info!(
                "combat: wipe, the local player and {} party members are dead",
                self.party_actors.len()
            );
            self.emit(hits, FeedMessage::Wipe { timestamp_ms });
        }
    }

    fn wiped(&self) -> bool {
        let dead = |actor_id: &u32| self.vitals.get(actor_id).is_some_and(|vital| vital.dead);
        self.local.is_some_and(|local| dead(&local)) && self.party_actors.iter().all(dead)
    }

    // A player leaves combat a few seconds after its last hit and comes back on the next,
    // so only a boss's own flag marks a fight.
    fn battle(&mut self, timestamp_ms: u64, battle: BattleRecord, hits: &mut Vec<Hit>) {
        let Some(boss) = self
            .bosses
            .get(&battle.actor_id)
            .filter(|boss| !boss.dummy)
            .cloned()
        else {
            return;
        };
        // A boss can be put back in combat by a frame that follows its death.
        if battle.in_combat && boss.hp == 0 {
            log::info!(
                "combat: boss actor={} name={} entered combat dead, ignored",
                boss.id,
                boss.name
            );
            return;
        }
        log::info!(
            "combat: boss actor={} name={} in_combat={} hp={}/{}",
            boss.id,
            boss.name,
            battle.in_combat,
            boss.hp,
            boss.max_hp
        );
        self.emit(
            hits,
            FeedMessage::BossCombat {
                timestamp_ms,
                boss,
                in_combat: battle.in_combat,
            },
        );
    }

    fn stagger(&mut self, timestamp_ms: u64, record: StaggerRecord, hits: &mut Vec<Hit>) {
        let (actor_id, gauge) = match record {
            StaggerRecord::Gauge {
                actor_id,
                left,
                max,
                locked,
            } => (
                actor_id,
                StaggerGauge {
                    left,
                    max,
                    locked,
                    broken: false,
                },
            ),
            StaggerRecord::Broken { actor_id } => {
                let max = self
                    .bosses
                    .get(&actor_id)
                    .and_then(|boss| boss.stagger)
                    .map_or(0, |gauge| gauge.max);
                (
                    actor_id,
                    StaggerGauge {
                        left: 0,
                        max,
                        locked: false,
                        broken: true,
                    },
                )
            }
        };
        let Some(boss) = self.bosses.get_mut(&actor_id) else {
            return;
        };
        // A gauge seen for the first time is taken as full before it.
        let before = boss.stagger.map_or(gauge.max, |previous| previous.left);
        let drop = u64::from(before.saturating_sub(gauge.left));
        boss.stagger = Some(gauge);
        let id = boss.id;
        if gauge.broken {
            log::info!("combat: boss actor={id} name={} staggered", boss.name);
        }
        let by = (drop > 0)
            .then(|| self.stagger_cause(timestamp_ms, actor_id, drop))
            .flatten();
        self.emit(
            hits,
            FeedMessage::Stagger {
                timestamp_ms,
                id,
                gauge,
                drop,
                by: by.map(u64::from),
            },
        );
    }

    /// The actor of the hit a drop of the gauge came with: the only actor that hit the
    /// boss in that instant, or the only one whose skill is known to take that much.
    fn stagger_cause(&mut self, timestamp_ms: u64, boss: u32, drop: u64) -> Option<u32> {
        if self.stagger_hits_ms != timestamp_ms {
            return None;
        }
        let on_boss: Vec<usize> = (0..self.stagger_hits.len())
            .filter(|&index| self.stagger_hits[index].boss == boss)
            .collect();
        let one_actor = |indices: &[usize]| {
            let first = indices
                .first()
                .map(|&index| self.stagger_hits[index].actor)?;
            indices
                .iter()
                .all(|&index| self.stagger_hits[index].actor == first)
                .then_some(indices[0])
        };
        let chosen = one_actor(&on_boss).or_else(|| {
            let sized: Vec<usize> = on_boss
                .iter()
                .copied()
                .filter(|&index| {
                    self.stagger_sizes
                        .get(&self.stagger_hits[index].raw_skill_id)
                        == Some(&drop)
                })
                .collect();
            one_actor(&sized)
        })?;
        let hit = self.stagger_hits.remove(chosen);
        if on_boss.len() == 1 {
            self.stagger_sizes.insert(hit.raw_skill_id, drop);
        }
        Some(hit.actor)
    }

    fn flush(&mut self, hits: &mut Vec<Hit>) {
        if !hits.is_empty() {
            self.send(FeedMessage::Hits(std::mem::take(hits)));
        }
    }

    fn send(&mut self, message: FeedMessage) {
        if let Some(sink) = &self.sink
            && sink.send(message).is_err()
        {
            log::warn!("combat: meter feed is gone, events are no longer forwarded");
            self.sink = None;
        }
    }

    fn send_power(&mut self, actor_id: u32, combat_power: Option<u64>) {
        let had = match combat_power {
            Some(_) => !self.powered.insert(actor_id),
            None => self.powered.remove(&actor_id),
        };
        if combat_power.is_none() && !had {
            return;
        }
        self.send(FeedMessage::CombatPower {
            id: u64::from(actor_id),
            combat_power,
        });
    }

    fn profile(&mut self, profile: &PartyProfileRecord) {
        let combat_power = u64::from(profile.combat_power);
        log::info!(
            "combat: profile name={} actor={:?} combat_power={combat_power}",
            profile.name,
            profile.actor_id
        );
        self.update_power(&profile.name, profile.actor_id, combat_power);
    }

    fn update_power(&mut self, name: &str, actor_id: Option<u32>, combat_power: u64) {
        self.member_power.insert(name.to_owned(), combat_power);
        let mut actors: Vec<u32> = self
            .actors
            .iter()
            .filter(|(_, actor)| actor.name == name)
            .map(|(actor_id, _)| *actor_id)
            .chain(actor_id)
            .collect();
        actors.sort_unstable();
        actors.dedup();
        for actor_id in actors {
            self.send_power(actor_id, Some(combat_power));
        }
    }

    fn identify(&mut self, identity: IdentityRecord) {
        let actor = Actor {
            name: identity.name,
            job: identity.job,
            local: identity.local,
        };
        if self.actors.get(&identity.actor_id) != Some(&actor) {
            log::info!(
                "combat: identity actor={} name={} job={:?} local={}",
                identity.actor_id,
                actor.name,
                actor.job,
                actor.local
            );
            if actor.local {
                self.local = Some(identity.actor_id);
                self.send(FeedMessage::LocalPlayer(actor.name.clone()));
            }
            // An id is given to someone else after a despawn, so a power it had goes too.
            let combat_power = actor
                .local
                .then_some(self.local_power)
                .flatten()
                .or_else(|| self.member_power.get(&actor.name).copied());
            self.send_power(identity.actor_id, combat_power);
            self.actors.insert(identity.actor_id, actor);
        }
    }

    fn join(&mut self, record: PartyRecord) {
        match record {
            PartyRecord::Roster(members) => {
                for member in &members {
                    if member.combat_power > 0 {
                        self.update_power(&member.name, None, member.combat_power);
                    }
                }
                let party: HashSet<String> =
                    members.into_iter().map(|member| member.name).collect();
                if party != self.party {
                    self.party = party;
                    self.log_party();
                    self.drop_departed();
                }
            }
            PartyRecord::Member(member) => {
                if member.combat_power > 0 {
                    self.update_power(&member.name, None, member.combat_power);
                }
                if self.party.insert(member.name.clone()) {
                    log::info!("combat: party member joined: {}", member.name);
                    self.log_party();
                }
            }
            PartyRecord::Left => {
                if !self.party.is_empty() || !self.party_actors.is_empty() {
                    log::info!("combat: party left");
                    self.party.clear();
                    self.party_actors.clear();
                }
            }
        }
    }

    // A member whose name the roster no longer lists left; one never named stays, so a
    // wipe is missed rather than called while somebody is still up.
    fn drop_departed(&mut self) {
        let actors = &self.actors;
        let party = &self.party;
        self.party_actors.retain(|actor_id| {
            let stays = actors
                .get(actor_id)
                .is_none_or(|actor| party.contains(&actor.name));
            if !stays {
                log::info!("combat: party member actor={actor_id} left");
            }
            stays
        });
    }

    fn log_party(&self) {
        let mut names: Vec<&str> = self.party.iter().map(String::as_str).collect();
        names.sort_unstable();
        let unseen: Vec<&str> = names
            .iter()
            .copied()
            .filter(|name| !self.actors.values().any(|actor| actor.name == *name))
            .collect();
        log::info!(
            "combat: party [{}], no identity frame yet for [{}]",
            names.join(", "),
            unseen.join(", ")
        );
    }

    fn spawn(&mut self, timestamp_ms: u64, spawn: &SpawnRecord) {
        let owner = spawn.owner.clone().or_else(|| {
            let owner_id = spawn.owner_id?;
            self.actors
                .get(&owner_id)
                .map(|actor| actor.name.clone())
                .or_else(|| {
                    (self.local == Some(owner_id))
                        .then(|| self.local_name.clone())
                        .flatten()
                })
        });
        match &owner {
            Some(owner) => {
                let unnamed_local = self
                    .local
                    .is_some_and(|local| !self.actors.contains_key(&local));
                let cast_now = self.last_local_use_ms == Some(timestamp_ms);
                if unnamed_local
                    && cast_now
                    && self.local_name.is_none()
                    && self.actor_named(owner).is_none()
                {
                    log::info!("combat: local player is {owner}, owner of a summon it just cast");
                    self.local_name = Some(owner.clone());
                }
                self.summons.insert(spawn.actor_id, owner.clone());
                self.npcs.remove(&spawn.actor_id);
            }
            None => {
                self.summons.remove(&spawn.actor_id);
                self.npcs.insert(spawn.actor_id);
                match neha_catalog::npc(spawn.npc_code) {
                    Some(npc) => self.npc_names.insert(spawn.actor_id, npc.name.to_owned()),
                    None => self.npc_names.remove(&spawn.actor_id),
                };
            }
        }
        let unowned = spawn.owner.is_none() && spawn.owner_id.is_none();
        let npc = unowned.then(|| neha_catalog::npc(spawn.npc_code)).flatten();
        let dummy = unowned && neha_catalog::training_dummy(spawn.npc_code);
        let name = match npc {
            Some(npc) if npc.boss || spawn.boss || dummy => npc.name,
            _ => {
                // The id may have belonged to a boss of a zone left behind.
                self.bosses.remove(&spawn.actor_id);
                return;
            }
        };
        log::info!(
            "combat: boss spawn actor={} npc={} name={} hp={}/{} listed={} graded={} dummy={}",
            spawn.actor_id,
            spawn.npc_code,
            name,
            spawn.hp,
            spawn.max_hp,
            npc.is_some_and(|npc| npc.boss),
            spawn.boss,
            dummy
        );
        let boss = Boss {
            id: u64::from(spawn.actor_id),
            name: name.to_owned(),
            hp: u64::from(spawn.hp),
            max_hp: u64::from(spawn.max_hp),
            npc_code: spawn.npc_code,
            dummy,
            stagger: None,
        };
        self.bosses.insert(spawn.actor_id, boss);
    }

    /// Forgets the actor, whose id the next spawn may give to something else. Returns the
    /// id of a known NPC so the encounter can apply its death or disappearance.
    fn despawn(&mut self, despawn: DespawnRecord) -> Option<u64> {
        let id = despawn.actor_id;
        // Its own character's identity only comes again with the next zone load.
        if self.local == Some(id) {
            log::info!("combat: local actor={id} despawned, died={}", despawn.died);
            return None;
        }
        self.skill_classes.remove(&id);
        self.summons.remove(&id);
        let was_npc = self.npcs.remove(&id);
        self.npc_names.remove(&id);
        self.worn.remove(&id);
        if let Some(actor) = self.actors.remove(&id) {
            log::info!(
                "combat: despawn actor={id} name={} died={}",
                actor.name,
                despawn.died
            );
        }
        let boss = self.bosses.remove(&id);
        if let Some(boss) = &boss {
            log::info!(
                "combat: boss despawn actor={id} name={} hp={}/{} died={}",
                boss.name,
                boss.hp,
                boss.max_hp,
                despawn.died
            );
        }
        (was_npc || boss.is_some()).then_some(u64::from(id))
    }

    /// What a counted player gave to a player. Nothing for an amount of zero, which is
    /// also what a hit the target avoided comes with.
    fn heal(&self, timestamp_ms: u64, damage: &DamageRecord) -> Option<FeedMessage> {
        let healer = match self.summons.get(&damage.actor_id) {
            Some(owner) => self.actor_named(owner)?,
            None => damage.actor_id,
        };
        let counted = damage.damage > 0
            && !damage.evaded
            && self.is_player(healer)
            && self.counts(healer, self.actors.get(&healer));
        counted.then(|| FeedMessage::Heal {
            timestamp_ms,
            player: self.player(healer),
            amount: u64::from(damage.damage),
            own: self.local == Some(healer),
            mend: Mend {
                healer: u64::from(healer),
                target: u64::from(damage.target_id),
                skill: skill(damage),
                amount: u64::from(damage.damage),
                critical: damage.critical,
                over_time: damage.over_time,
            },
        })
    }

    /// What an enemy did to a counted player: a hit, or the share of one a barrier took,
    /// which comes as a tick of the barrier's class skill.
    fn taken(&self, timestamp_ms: u64, damage: &DamageRecord) -> Option<FeedMessage> {
        let enemy = !self.summons.contains_key(&damage.actor_id)
            && !self.is_player(damage.actor_id)
            && !self.party_actors.contains(&damage.actor_id);
        let target = self.actors.get(&damage.target_id);
        if !enemy || !self.counts(damage.target_id, target) {
            return None;
        }
        let target = u64::from(damage.target_id);
        if damage.over_time && class_of_skill(damage.raw_skill_id).is_some() {
            // The tick names the barrier's slot on the target, and the slot its caster.
            let caster = damage
                .buff_instance
                .and_then(|slot| self.worn.get(&damage.target_id)?.get(&slot))
                .map(|worn| worn.caster)
                .filter(|caster| self.is_player(*caster));
            return (damage.damage > 0).then(|| {
                FeedMessage::Absorbed(Absorbed {
                    timestamp_ms,
                    target,
                    target_name: self.label(damage.target_id),
                    skill: skill(damage),
                    amount: u64::from(damage.damage),
                    effect_id: damage.effect_id,
                    caster: caster.map(u64::from),
                    by: caster.and_then(|caster| self.label(caster)),
                })
            });
        }
        Some(FeedMessage::Taken(Taken {
            timestamp_ms,
            target,
            source: self
                .label(damage.actor_id)
                .unwrap_or_else(|| format!("#{}", damage.actor_id)),
            skill: enemy_skill(damage),
            damage: u64::from(damage.damage),
            over_time: damage.over_time,
            evaded: damage.evaded,
            parried: damage.parried || damage.blocked || damage.perfect_block,
            absorbed_by: damage.absorbed_by.clone(),
        }))
    }

    /// The name an actor goes by on the meter: a player's, a summoner's for its summon,
    /// a boss's or a monster's.
    fn label(&self, actor_id: u32) -> Option<String> {
        if let Some(owner) = self.summons.get(&actor_id) {
            return Some(owner.clone());
        }
        self.actors
            .get(&actor_id)
            .map(|actor| actor.name.clone())
            .or_else(|| self.bosses.get(&actor_id).map(|boss| boss.name.clone()))
            .or_else(|| self.npc_names.get(&actor_id).cloned())
    }

    fn tracks_effects_on(&self, actor_id: u32) -> bool {
        self.is_player(actor_id)
            || self.party_actors.contains(&actor_id)
            || self.bosses.contains_key(&actor_id)
    }

    fn hit(&mut self, timestamp_ms: u64, damage: &DamageRecord) -> Option<Hit> {
        let source = match self.summons.get(&damage.actor_id) {
            Some(owner) => self.actor_named(owner),
            None => self
                .may_be_a_player(damage.actor_id, damage.raw_skill_id)
                .then_some(damage.actor_id),
        };
        let own = source.is_some() && source == self.local;
        let boss = self
            .bosses
            .get(&damage.target_id)
            // A dead boss still takes the ticks that were under way, and what a boss
            // does to itself is not an attack on it.
            .filter(|boss| (boss.hp > 0 || boss.dummy) && damage.actor_id != damage.target_id)
            // Scarecrows stand side by side with other players on them: only the one the
            // local player hits is its target, and theirs keep no fight of its open.
            .filter(|boss| !boss.dummy || own)
            .cloned();
        if boss.is_some() && !damage.over_time && !damage.evaded {
            if self.stagger_hits_ms != timestamp_ms {
                self.stagger_hits.clear();
                self.stagger_hits_ms = timestamp_ms;
            }
            self.stagger_hits.push(StaggerHit {
                boss: damage.target_id,
                actor: damage.actor_id,
                raw_skill_id: damage.raw_skill_id,
            });
        }
        let event = source
            .and_then(|source| self.damage_event(timestamp_ms, damage, source, boss.is_some()));
        let boosts = match (source, &event) {
            (Some(source), Some(event)) if !event.evaded && event.damage > 0 => {
                self.boosts(timestamp_ms, damage, source)
            }
            _ => Vec::new(),
        };
        // A hit the target avoided shows no fight going on: uncounted, it tells nothing.
        let told = event.is_some() || (boss.is_some() && !damage.evaded);
        told.then_some(Hit {
            timestamp_ms,
            boss,
            own,
            event,
            boosts,
        })
    }

    // Not the skill line: a tick of a barrier names the monster whose hit it took as
    // the actor of the caster's skill.
    fn is_player(&self, actor_id: u32) -> bool {
        self.local == Some(actor_id) || self.actors.contains_key(&actor_id)
    }

    // Identity frames only come with a zone load, so a player met later has none: it is
    // told from a monster by the skill of a class it uses, and by not having been spawned
    // by the zone.
    fn may_be_a_player(&self, actor_id: u32, raw_skill_id: u32) -> bool {
        if self.is_player(actor_id) || self.party_actors.contains(&actor_id) {
            return true;
        }
        !self.npcs.contains(&actor_id)
            && !self.bosses.contains_key(&actor_id)
            && (self.skill_classes.contains_key(&actor_id)
                || class_of_skill(raw_skill_id).is_some())
    }

    // The local player first: two characters of other servers may share a name.
    // Actor ids are handed out again in the next map. The local player and the party's
    // names stay: they are the same people, and their identities come again with the map.
    fn forget_actors(&mut self) {
        let local = self.local;
        let forgotten = self.actors.len();
        self.actors.retain(|actor_id, _| Some(*actor_id) == local);
        self.skill_classes
            .retain(|actor_id, _| Some(*actor_id) == local);
        self.vitals.retain(|actor_id, _| Some(*actor_id) == local);
        self.summons.clear();
        self.npcs.clear();
        self.npc_names.clear();
        self.worn.clear();
        self.party_actors.clear();
        self.powered.retain(|actor_id| Some(*actor_id) == local);
        self.stagger_hits.clear();
        self.outside_buffs.clear();
        log::info!("combat: new map, {forgotten} actor identities and the summon links forgotten");
    }

    fn actor_named(&self, name: &str) -> Option<u32> {
        if self.local_name.as_deref() == Some(name) {
            return self.local;
        }
        let local = self.local.filter(|local| {
            self.actors
                .get(local)
                .is_some_and(|actor| actor.name == name)
        });
        local.or_else(|| {
            self.actors
                .iter()
                .find_map(|(id, actor)| (actor.name == name).then_some(*id))
        })
    }

    fn counts(&self, actor_id: u32, actor: Option<&Actor>) -> bool {
        self.local == Some(actor_id)
            || actor.is_some_and(|actor| self.party.contains(&actor.name))
            || self.show_others.load(Ordering::Relaxed)
    }

    fn damage_event(
        &mut self,
        timestamp_ms: u64,
        damage: &DamageRecord,
        source: u32,
        on_boss: bool,
    ) -> Option<CombatEvent> {
        if !self.counts(source, self.actors.get(&source)) {
            return None;
        }
        if let Some(class) = class_of_skill(damage.raw_skill_id) {
            self.skill_classes.insert(source, class);
        }
        Some(CombatEvent {
            timestamp_ms,
            source: self.player(source),
            skill: skill(damage),
            target_id: u64::from(damage.target_id),
            target_kind: if on_boss {
                TargetKind::Boss
            } else {
                TargetKind::Normal
            },
            damage: u64::from(damage.damage),
            critical: damage.critical,
            position: damage.side.map(|side| match side {
                HitSide::Back => HitPosition::Back,
                HitSide::Front => HitPosition::Front,
            }),
            guaranteed_critical: neha_catalog::guaranteed_critical(damage.raw_skill_id),
            cast_id: damage.cast_id,
            over_time: damage.over_time,
            perfect: damage.perfect,
            double: damage.double,
            parried: damage.parried || damage.blocked || damage.perfect_block,
            evaded: damage.evaded,
            extra_hits: damage.extra_hits,
            extra_damage: u64::from(damage.extra_hit_damage),
        })
    }

    fn player(&self, actor_id: u32) -> Player {
        let actor = self.actors.get(&actor_id);
        let class = actor
            .and_then(|actor| actor.job)
            .and_then(class_of_job)
            .or_else(|| self.skill_classes.get(&actor_id).copied());
        Player {
            id: u64::from(actor_id),
            name: actor.map_or_else(|| format!("#{actor_id}"), |actor| actor.name.clone()),
            class_id: class.map(|(id, _)| id),
            class_name: class.map_or(UNKNOWN_CLASS, |(_, name)| name).to_owned(),
        }
    }
}

const DOTNET_UNIX_EPOCH_MS: i64 = 62_135_596_800_000;
const UNREAL_CLOCK_OFFSET_MS: f64 = 16_777_216_000.0;

fn latency_ms(arrived_at_ms: u64, client_ms: i64) -> Option<u64> {
    let elapsed = if client_ms < DOTNET_UNIX_EPOCH_MS {
        global_clock_ms()? + UNREAL_CLOCK_OFFSET_MS - client_ms as f64
    } else {
        arrived_at_ms as f64 - (client_ms - DOTNET_UNIX_EPOCH_MS) as f64
    };
    (elapsed.is_finite() && (0.0..=2_000.0).contains(&elapsed)).then(|| elapsed.round() as u64)
}

#[cfg(windows)]
fn global_clock_ms() -> Option<f64> {
    use windows_sys::Win32::System::Performance::{
        QueryPerformanceCounter, QueryPerformanceFrequency,
    };

    let mut frequency = 0;
    let mut counter = 0;
    // Both calls only write to valid pointers and do not retain them.
    let valid = unsafe {
        QueryPerformanceFrequency(&mut frequency) != 0 && QueryPerformanceCounter(&mut counter) != 0
    };
    (valid && frequency > 0).then_some(counter as f64 * 1_000.0 / frequency as f64)
}

#[cfg(not(windows))]
fn global_clock_ms() -> Option<f64> {
    None
}

fn local_actor(record: &CombatRecord) -> Option<u32> {
    match record {
        CombatRecord::LocalActor(actor_id) => Some(*actor_id),
        CombatRecord::Identity(identity) if identity.local => Some(identity.actor_id),
        _ => None,
    }
}

// The raw id is what the catalog knows; the decoder's rounded id would merge skills that
// only share a line, such as a class's basic attack and its weapon passive.
fn skill(damage: &DamageRecord) -> Skill {
    named_skill(damage.skill_id, damage.raw_skill_id)
}

fn named_skill(skill_id: u32, raw_skill_id: u32) -> Skill {
    match neha_catalog::skill(raw_skill_id) {
        Some(skill) => Skill {
            id: skill.id,
            name: skill.name.to_owned(),
        },
        None => Skill {
            id: skill_id,
            name: skill_id.to_string(),
        },
    }
}

// A monster's skills share lines with other monsters', so only the raw id tells them apart.
fn enemy_skill(damage: &DamageRecord) -> Skill {
    raw_skill(damage.raw_skill_id)
}

fn raw_skill(raw_skill_id: u32) -> Skill {
    Skill {
        id: raw_skill_id,
        name: neha_catalog::skill(raw_skill_id)
            .map_or_else(|| raw_skill_id.to_string(), |skill| skill.name.to_owned()),
    }
}

// The ids are the frontend's class table.
fn class(id: u32) -> Option<Class> {
    let name = match id {
        11 => "Gladiator",
        12 => "Templar",
        13 => "Assassin",
        14 => "Ranger",
        15 => "Sorcerer",
        16 => "Spiritmaster",
        17 => "Cleric",
        18 => "Chanter",
        19 => "Brawler",
        _ => return None,
    };
    Some((id, name))
}

// Each class owns four consecutive job values.
fn class_of_job(job: u8) -> Option<Class> {
    class(match job {
        5..=8 => 11,
        9..=12 => 12,
        13..=16 => 14,
        17..=20 => 13,
        21..=24 => 16,
        25..=28 => 15,
        29..=32 => 17,
        33..=36 => 18,
        45..=48 => 19,
        _ => return None,
    })
}

// A class skill id is eight digits and opens with the class id.
fn class_of_skill(raw_skill_id: u32) -> Option<Class> {
    class(raw_skill_id / 1_000_000)
}

#[cfg(test)]
mod tests {
    use neha_protocol::{
        BuffRecord, CombatPowerRecord, DespawnRecord, EnergyRecord, HealthRecord, MapRecord,
        PartyMember, PartyProfileRecord, PartyRecord, ResourceStatusRecord, SkillUseRecord,
        SpawnRecord,
    };

    use super::*;
    use crate::encounter::Boss;

    fn identity(actor_id: u32, name: &str, job: u8, local: bool) -> (u64, CombatRecord) {
        (
            1,
            CombatRecord::Identity(IdentityRecord {
                actor_id,
                name: name.to_owned(),
                job: Some(job),
                local,
            }),
        )
    }

    fn hit(timestamp_ms: u64, actor_id: u32, target_id: u32, damage: u32) -> (u64, CombatRecord) {
        (
            timestamp_ms,
            CombatRecord::Damage(DamageRecord {
                target_id,
                actor_id,
                skill_id: 11_020_000,
                raw_skill_id: 11_020_345,
                damage,
                critical: true,
                side: Some(HitSide::Back),
                over_time: false,
                extra_hits: 3,
                extra_hit_damage: 900,
                cast_id: Some(41),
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

    fn skill_hit(actor_id: u32, raw_skill_id: u32) -> (u64, CombatRecord) {
        let (timestamp_ms, record) = hit(10, actor_id, 9_001, 100);
        let CombatRecord::Damage(damage) = record else {
            unreachable!()
        };
        (
            timestamp_ms,
            CombatRecord::Damage(DamageRecord {
                raw_skill_id,
                ..damage
            }),
        )
    }

    fn classes(events: Vec<CombatEvent>) -> Vec<(Option<u32>, String)> {
        events
            .into_iter()
            .map(|event| (event.source.class_id, event.source.class_name))
            .collect()
    }

    const LOCAL: u32 = 1;
    const AULDOR: u32 = 17_953;
    const AULDOR_CODE: u32 = 2_320_218;
    const RAUR_CODE: u32 = 2_320_206;
    const SCARECROW_CODE: u32 = 2_500_075;
    const WIRE_SCARECROW_CODE: u32 = 2_400_035;
    const MINION_CODE: u32 = 2_400_034;
    const UNNAMED_CODE: u32 = 2_400_036;

    fn spawn(actor_id: u32, npc_code: u32, boss: bool) -> (u64, CombatRecord) {
        (
            1,
            CombatRecord::Spawn(SpawnRecord {
                actor_id,
                npc_code,
                boss,
                hp: 1_000,
                max_hp: 1_000,
                owner: None,
                owner_id: None,
            }),
        )
    }

    fn despawn(actor_id: u32, died: bool) -> (u64, CombatRecord) {
        (16, CombatRecord::Despawn(DespawnRecord { actor_id, died }))
    }

    fn health(actor_id: u32, hp: u32) -> (u64, CombatRecord) {
        (15, CombatRecord::Health(HealthRecord { actor_id, hp }))
    }

    fn member(name: &str) -> PartyMember {
        PartyMember {
            slot: 1,
            character_id: 7,
            server: 2_403,
            name: name.to_owned(),
            job: 20,
            level: 45,
            combat_power: 0,
        }
    }

    fn roster(names: &[&str]) -> (u64, CombatRecord) {
        let members = names.iter().map(|name| member(name)).collect();
        (1, CombatRecord::Party(PartyRecord::Roster(members)))
    }

    fn party(record: PartyRecord) -> (u64, CombatRecord) {
        (1, CombatRecord::Party(record))
    }

    fn auldor(hp: u64) -> Boss {
        Boss {
            id: u64::from(AULDOR),
            name: "Divine Auldor".to_owned(),
            hp,
            max_hp: 1_000,
            npc_code: AULDOR_CODE,
            dummy: false,
            stagger: None,
        }
    }

    struct Received(mpsc::Receiver<FeedMessage>);

    impl Received {
        fn next_hits(&self) -> Option<Vec<Hit>> {
            self.0.try_iter().find_map(|message| match message {
                FeedMessage::Hits(hits) => Some(hits),
                _ => None,
            })
        }

        fn next_events(&self) -> Option<Vec<CombatEvent>> {
            self.next_hits()
                .map(|hits| hits.into_iter().filter_map(|hit| hit.event).collect())
        }

        fn sources(&self) -> Vec<u64> {
            self.next_events()
                .unwrap_or_default()
                .iter()
                .map(|event| event.source.id)
                .collect()
        }

        /// Everything but hits and heals, in order.
        fn others(&self) -> Vec<FeedMessage> {
            self.0
                .try_iter()
                .filter(|message| {
                    !matches!(message, FeedMessage::Hits(_) | FeedMessage::Heal { .. })
                })
                .collect()
        }

        /// The boss each reported hit landed on, and whether the hit was counted.
        fn bosses(&self) -> Vec<(Option<Boss>, bool)> {
            self.next_hits()
                .unwrap_or_default()
                .into_iter()
                .map(|hit| (hit.boss, hit.event.is_some()))
                .collect()
        }
    }

    fn party_of_three() -> [(u64, CombatRecord); 3] {
        [
            identity(300, "Neha", 26, true),
            identity(301, "Kael", 7, false),
            identity(302, "Mira", 14, false),
        ]
    }

    fn feed() -> (CombatFeed, Received) {
        feed_showing_others(false)
    }

    /// A feed past the wait for the local player that counts every actor, for tests that
    /// are not about who is counted.
    fn feed_counting_everyone() -> (CombatFeed, Received) {
        let (mut feed, received) = feed_showing_others(true);
        feed.apply([(0, CombatRecord::LocalActor(LOCAL))]);
        (feed, received)
    }

    fn feed_showing_others(show_others: bool) -> (CombatFeed, Received) {
        let (sink, messages) = mpsc::channel();
        let feed = CombatFeed::new(sink, Arc::new(AtomicBool::new(show_others)));
        (feed, Received(messages))
    }

    #[test]
    fn utc_clock_sync_becomes_ping_and_impossible_values_are_dropped() {
        let client_ms: u64 = 1_796_512_618_700;
        let dotnet_ms = DOTNET_UNIX_EPOCH_MS + client_ms as i64;
        assert_eq!(latency_ms(client_ms + 24, dotnet_ms), Some(24));
        assert_eq!(latency_ms(client_ms - 1, dotnet_ms), None);
        assert_eq!(latency_ms(client_ms + 2_001, dotnet_ms), None);
    }

    #[test]
    fn energy_does_not_wait_for_the_local_actor() {
        let (mut feed, events) = feed();
        feed.apply([(
            10,
            CombatRecord::ResourceStatus(ResourceStatusRecord {
                energy: Some(EnergyRecord {
                    base: 600,
                    bonus: 30,
                }),
            }),
        )]);

        assert_eq!(
            events.others(),
            [FeedMessage::Energy {
                timestamp_ms: 10,
                energy: 600,
                energy_bonus: 30,
            }]
        );
    }

    #[test]
    fn known_actor_becomes_a_named_player_with_its_class() {
        let (mut feed, events) = feed();
        feed.apply([identity(300, "Neha", 26, true), hit(50, 300, 9_001, 1_234)]);

        let batch = events.next_events().unwrap();
        assert_eq!(batch.len(), 1);
        let event = &batch[0];
        assert_eq!(event.timestamp_ms, 50);
        assert_eq!(
            event.source,
            Player {
                id: 300,
                name: "Neha".to_owned(),
                class_id: Some(15),
                class_name: "Sorcerer".to_owned(),
            }
        );
        assert_eq!(
            event.skill,
            Skill {
                id: 11_020_000,
                name: "Keen Strike".to_owned(),
            }
        );
        assert_eq!(event.target_id, 9_001);
        // Repeated per-hit values are reported by the decoder but not added.
        assert_eq!(event.damage, 1_234);
        assert!(event.critical);
        assert_eq!(event.position, Some(HitPosition::Back));
    }

    #[test]
    fn hit_carries_its_cast_its_tick_flag_and_whether_it_was_bound_to_crit() {
        let (mut feed, events) = feed_counting_everyone();
        let (_, guaranteed) = skill_hit(300, 11_170_040);
        let (_, CombatRecord::Damage(tick)) = skill_hit(300, 11_020_345) else {
            unreachable!()
        };
        feed.apply([
            (10, guaranteed),
            (
                11,
                CombatRecord::Damage(DamageRecord {
                    over_time: true,
                    cast_id: None,
                    ..tick
                }),
            ),
        ]);

        let flags: Vec<(bool, Option<u32>, bool)> = events
            .next_events()
            .unwrap()
            .into_iter()
            .map(|event| (event.guaranteed_critical, event.cast_id, event.over_time))
            .collect();
        assert_eq!(flags, [(true, Some(41), false), (false, None, true)]);
    }

    #[test]
    fn skill_is_named_from_the_raw_id_and_falls_back_to_the_number() {
        let (mut feed, events) = feed_counting_everyone();
        let with_skill = |skill_id, raw_skill_id| {
            let (timestamp_ms, record) = hit(10, 301, 9_001, 100);
            let CombatRecord::Damage(damage) = record else {
                unreachable!()
            };
            (
                timestamp_ms,
                CombatRecord::Damage(DamageRecord {
                    skill_id,
                    raw_skill_id,
                    ..damage
                }),
            )
        };
        feed.apply([
            with_skill(11_000_000, 11_000_001),
            with_skill(11_010_000, 11_010_020),
            with_skill(299_990_000, 299_990_345),
        ]);

        let skills: Vec<(u32, String)> = events
            .next_events()
            .unwrap()
            .into_iter()
            .map(|event| (event.skill.id, event.skill.name))
            .collect();
        assert_eq!(
            skills,
            [
                (11_000_001, "Basic Attack".to_owned()),
                (11_010_000, "Rending Blow".to_owned()),
                (299_990_000, "299990000".to_owned()),
            ]
        );
    }

    #[test]
    fn unknown_actor_is_dropped_only_when_it_hits_a_known_player() {
        let (mut feed, events) = feed_counting_everyone();
        feed.apply([
            identity(300, "Neha", 26, false),
            hit(10, 777, 300, 500),
            hit(11, 778, 9_001, 800),
        ]);

        let batch = events.next_events().unwrap();
        assert_eq!(batch.len(), 1);
        assert_eq!(batch[0].source.id, 778);
        assert_eq!(batch[0].source.name, "#778");
    }

    #[test]
    fn nobody_is_counted_until_the_local_player_is_known_and_strangers_never() {
        let (mut feed, events) = feed();
        feed.apply([
            spawn(AULDOR, SCARECROW_CODE, false),
            identity(14_055, "Nyla", 8, false),
            hit(10, 14_055, AULDOR, 900),
            hit(11, 300, AULDOR, 500),
            hit(12, AULDOR, AULDOR, 851),
        ]);
        assert!(events.next_hits().is_none(), "nothing is decided before");

        feed.apply([
            (13, CombatRecord::LocalActor(300)),
            hit(14, 300, AULDOR, 700),
        ]);
        let hits = events.next_hits().unwrap();
        let counted: Vec<(u64, u64, u64)> = hits
            .iter()
            .filter_map(|hit| hit.event.as_ref())
            .map(|event| (event.timestamp_ms, event.source.id, event.damage))
            .collect();
        assert_eq!(counted, [(11, 300, 500), (14, 300, 700)]);
        // The stranger's hit on a dummy tells nothing about the local player's target.
        let observed: Vec<(u64, bool, bool)> = hits
            .iter()
            .map(|hit| (hit.timestamp_ms, hit.boss.is_some(), hit.own))
            .collect();
        assert_eq!(observed, [(11, true, true), (14, true, true)]);
    }

    fn with_outcome(
        (timestamp_ms, record): (u64, CombatRecord),
        change: impl FnOnce(&mut DamageRecord),
    ) -> (u64, CombatRecord) {
        let CombatRecord::Damage(mut damage) = record else {
            unreachable!()
        };
        change(&mut damage);
        (timestamp_ms, CombatRecord::Damage(damage))
    }

    fn avoided(timestamp_ms: u64, actor_id: u32, target_id: u32) -> (u64, CombatRecord) {
        with_outcome(hit(timestamp_ms, actor_id, target_id, 0), |damage| {
            damage.evaded = true;
        })
    }

    #[test]
    fn heal_on_a_player_is_no_hit_and_is_told_with_its_healer() {
        let (mut feed, events) = feed();
        feed.apply(party_of_three());
        feed.apply([
            roster(&["Neha", "Kael", "Mira"]),
            hit(10, 301, 300, 4_000),
            hit(11, 302, 302, 1_500),
            with_outcome(hit(12, 301, 302, 700), |heal| heal.over_time = true),
            hit(13, 777, 300, 900),
            // A barrier tick names the monster it held off with the caster's skill.
            skill_hit(5_076, 18_010_000),
            hit(14, 300, 5_076, 100),
            hit(15, 300, 301, 250),
            // Nothing was given: an effect put on a player, and a hit one of them avoided.
            hit(16, 301, 302, 0),
            avoided(17, 301, 302),
        ]);

        let mut heals = Vec::new();
        let mut counted = Vec::new();
        let mut blows = Vec::new();
        for message in events.0.try_iter() {
            match message {
                FeedMessage::Heal {
                    timestamp_ms,
                    player,
                    amount,
                    own,
                    ..
                } => heals.push((timestamp_ms, player.name, amount, own)),
                FeedMessage::Hits(hits) => counted.extend(
                    hits.into_iter()
                        .filter_map(|hit| hit.event)
                        .map(|event| (event.source.id, event.target_id)),
                ),
                FeedMessage::Taken(taken) => {
                    blows.push((taken.timestamp_ms, taken.target, taken.source, taken.damage))
                }
                FeedMessage::LocalPlayer(_) => {}
                other => panic!("unexpected message: {other:?}"),
            }
        }
        // What a stranger outside the party does to a player is a hit taken.
        assert_eq!(blows, [(13, 300, "#777".to_owned(), 900)]);
        assert_eq!(
            heals,
            [
                (10, "Kael".to_owned(), 4_000, false),
                (11, "Mira".to_owned(), 1_500, false),
                (12, "Kael".to_owned(), 700, false),
                (15, "Neha".to_owned(), 250, true),
            ]
        );
        assert_eq!(counted, [(300, 5_076)]);
    }

    #[test]
    fn what_enemies_do_to_players_and_effects_on_them_are_told_by_name() {
        let (mut feed, events) = feed();
        feed.apply(party_of_three());
        feed.apply([
            roster(&["Neha", "Kael", "Mira"]),
            spawn(AULDOR, AULDOR_CODE, true),
            spawn(9_002, MINION_CODE, false),
            with_outcome(hit(20, AULDOR, 302, 4_449), |hit| {
                hit.raw_skill_id = 1_600_990;
                hit.skill_id = 1_600_000;
            }),
            // The share a barrier took comes as a tick of the barrier's class skill.
            with_outcome(hit(20, AULDOR, 302, 2_502), |tick| {
                tick.raw_skill_id = 17_770_001;
                tick.over_time = true;
            }),
            with_outcome(hit(21, 9_002, 300, 0), |miss| miss.evaded = true),
            // A player's hit on another is none of this.
            hit(22, 301, 302, 0),
            (
                23,
                CombatRecord::Buff(BuffRecord {
                    target_id: AULDOR,
                    instance: 5,
                    buff_id: 12_000_001,
                    caster_id: 301,
                    skill_id: None,
                    duration_ms: 2_000,
                    ends_at_ms: 0,
                    change: neha_protocol::BuffChange::Applied,
                }),
            ),
            (
                24,
                CombatRecord::BuffEnd(BuffEndRecord {
                    target_id: AULDOR,
                    instance: 5,
                    reason: 1,
                    remover_id: None,
                    remover_skill_id: None,
                }),
            ),
        ]);

        let told: Vec<String> = events
            .0
            .try_iter()
            .filter_map(|message| match message {
                FeedMessage::Taken(taken) => Some(format!(
                    "taken {} {} {} {} {} evaded={}",
                    taken.timestamp_ms,
                    taken.target,
                    taken.source,
                    taken.skill.id,
                    taken.damage,
                    taken.evaded
                )),
                FeedMessage::Absorbed(absorbed) => Some(format!(
                    "absorbed {} {} {} {}",
                    absorbed.timestamp_ms, absorbed.target, absorbed.skill.id, absorbed.amount
                )),
                FeedMessage::Effect(effect) => Some(format!(
                    "effect {} {} {} {} {:?} {}",
                    effect.timestamp_ms,
                    effect.target,
                    effect.slot,
                    effect.id,
                    effect.by,
                    effect.duration_ms
                )),
                FeedMessage::EffectEnd {
                    timestamp_ms,
                    target,
                    slot,
                } => Some(format!("end {timestamp_ms} {target} {slot}")),
                _ => None,
            })
            .collect();
        let minion = neha_catalog::npc(MINION_CODE).unwrap().name;
        assert_eq!(
            told,
            [
                "taken 20 302 Divine Auldor 1600990 4449 evaded=false".to_owned(),
                "absorbed 20 302 17770000 2502".to_owned(),
                format!("taken 21 300 {minion} 11020345 0 evaded=true"),
                format!("effect 23 {AULDOR} 5 12000001 Some(\"Kael\") 2000"),
                format!("end 24 {AULDOR} 5"),
            ]
        );
    }

    fn effect_on(
        timestamp_ms: u64,
        target_id: u32,
        instance: u32,
        buff_id: u32,
        caster_id: u32,
    ) -> (u64, CombatRecord) {
        (
            timestamp_ms,
            CombatRecord::Buff(BuffRecord {
                target_id,
                instance,
                buff_id,
                caster_id,
                skill_id: None,
                duration_ms: 10_000,
                ends_at_ms: 0,
                change: neha_protocol::BuffChange::Applied,
            }),
        )
    }

    fn cast_end(
        timestamp_ms: u64,
        actor_id: u32,
        raw_skill_id: u32,
        reason: CastEndReason,
    ) -> (u64, CombatRecord) {
        (
            timestamp_ms,
            CombatRecord::CastEnd(CastEndRecord {
                actor_id,
                skill_id: raw_skill_id / 1_000 * 1_000,
                raw_skill_id,
                cast_id: 1,
                reason,
            }),
        )
    }

    // Debilitating Mark, a debuff that raises the damage its bearer takes.
    const MARK: u32 = 170_802_401;
    const MANTRA: u32 = 181_900_411;
    const YUSTIEL: u32 = 174_200_101;

    #[test]
    fn a_hit_carries_the_effects_on_its_hitter_and_target_with_who_may_be_credited() {
        let (mut feed, events) = feed();
        feed.apply(party_of_three());
        feed.apply([
            roster(&["Neha", "Kael", "Mira"]),
            spawn(AULDOR, AULDOR_CODE, true),
            effect_on(10, AULDOR, 5, MARK, 301),
            effect_on(10, 300, 6, MANTRA, 300),
            effect_on(10, AULDOR, 7, 10_000_008, AULDOR),
            hit(20, 300, AULDOR, 1_000),
            (
                30,
                CombatRecord::BuffEnd(BuffEndRecord {
                    target_id: AULDOR,
                    instance: 5,
                    reason: 1,
                    remover_id: None,
                    remover_skill_id: None,
                }),
            ),
            hit(31, 300, AULDOR, 1_000),
        ]);
        type Told = (u32, u32, Holder, Option<String>);
        let boosts: Vec<Vec<Told>> = events
            .0
            .try_iter()
            .filter_map(|message| match message {
                FeedMessage::Hits(hits) => Some(hits),
                _ => None,
            })
            .flatten()
            .map(|hit| {
                let mut boosts: Vec<_> = hit
                    .boosts
                    .into_iter()
                    .map(|boost| {
                        (
                            boost.effect.buff_id,
                            boost.effect.caster_id,
                            boost.effect.holder,
                            boost.caster.map(|caster| caster.name),
                        )
                    })
                    .collect();
                boosts.sort_by_key(|boost| boost.0);
                boosts
            })
            .collect();
        assert_eq!(
            boosts,
            [
                vec![
                    (10_000_008, AULDOR, Holder::Target, None),
                    (MARK, 301, Holder::Target, Some("Kael".to_owned())),
                    (MANTRA, 300, Holder::Hitter, None),
                ],
                // The mark was taken off before the second hit.
                vec![
                    (10_000_008, AULDOR, Holder::Target, None),
                    (MANTRA, 300, Holder::Hitter, None),
                ],
            ]
        );
    }

    #[test]
    fn a_barrier_tick_names_its_caster_through_the_slot_and_the_hit_lists_it() {
        let (mut feed, events) = feed();
        feed.apply(party_of_three());
        feed.apply([
            roster(&["Neha", "Kael", "Mira"]),
            spawn(AULDOR, AULDOR_CODE, true),
            effect_on(10, 302, 100, YUSTIEL, 301),
            // The barrier broke: its end may come ahead of the tick of the same instant.
            (
                40,
                CombatRecord::BuffEnd(BuffEndRecord {
                    target_id: 302,
                    instance: 100,
                    reason: 1,
                    remover_id: None,
                    remover_skill_id: None,
                }),
            ),
            with_outcome(hit(40, AULDOR, 302, 2_502), |tick| {
                tick.raw_skill_id = 17_420_040;
                tick.over_time = true;
                tick.buff_instance = Some(100);
                tick.effect_id = Some(1_742_001_011);
            }),
            with_outcome(hit(40, AULDOR, 302, 4_449), |hit| {
                hit.raw_skill_id = 1_600_990;
                hit.absorbed_by = vec![1_742_001_011];
            }),
        ]);
        let mut absorbed = None;
        let mut taken = None;
        for message in events.0.try_iter() {
            match message {
                FeedMessage::Absorbed(share) => absorbed = Some(share),
                FeedMessage::Taken(hit) => taken = Some(hit),
                _ => {}
            }
        }
        let absorbed = absorbed.unwrap();
        assert_eq!(
            (
                absorbed.amount,
                absorbed.effect_id,
                absorbed.caster,
                absorbed.by.as_deref(),
                absorbed.target_name.as_deref()
            ),
            (
                2_502,
                Some(1_742_001_011),
                Some(301),
                Some("Kael"),
                Some("Mira")
            )
        );
        assert_eq!(taken.unwrap().absorbed_by, [1_742_001_011]);
    }

    #[test]
    fn the_local_players_cast_ends_and_enemy_interrupts_are_told_and_no_one_else_s() {
        let (mut feed, events) = feed();
        feed.apply(party_of_three());
        feed.apply([
            roster(&["Neha", "Kael", "Mira"]),
            spawn(AULDOR, AULDOR_CODE, true),
            cast_end(50, 300, 11_020_345, CastEndReason::Replaced),
            cast_end(51, AULDOR, 1_601_005, CastEndReason::Interrupted),
            cast_end(52, AULDOR, 1_601_000, CastEndReason::Finished),
            cast_end(53, 301, 11_020_345, CastEndReason::Interrupted),
        ]);
        let told: Vec<(u64, u64, String, u32, bool, CastEndReason)> = events
            .0
            .try_iter()
            .filter_map(|message| match message {
                FeedMessage::CastEnd(cast) => Some((
                    cast.timestamp_ms,
                    cast.actor,
                    cast.source,
                    cast.skill.id,
                    cast.own,
                    cast.reason,
                )),
                _ => None,
            })
            .collect();
        let local_skill = named_skill(11_020_000, 11_020_345).id;
        assert_eq!(
            told,
            [
                (
                    50,
                    300,
                    "Neha".to_owned(),
                    local_skill,
                    true,
                    CastEndReason::Replaced
                ),
                (
                    51,
                    u64::from(AULDOR),
                    "Divine Auldor".to_owned(),
                    1_601_005,
                    false,
                    CastEndReason::Interrupted
                ),
            ]
        );
    }

    #[test]
    fn heal_of_a_player_that_is_not_counted_is_not_told() {
        let (mut feed, events) = feed();
        feed.apply(party_of_three());
        feed.apply([hit(10, 301, 300, 4_000)]);

        assert!(
            events
                .0
                .try_iter()
                .all(|message| !matches!(message, FeedMessage::Heal { .. }))
        );
    }

    #[test]
    fn heal_comes_after_the_hits_decoded_before_it() {
        let (mut feed, events) = feed();
        feed.apply([
            identity(300, "Neha", 26, true),
            hit(10, 300, 9_001, 100),
            hit(11, 300, 300, 500),
            hit(12, 300, 9_001, 100),
        ]);

        let order: Vec<&str> = events
            .0
            .try_iter()
            .filter_map(|message| match message {
                FeedMessage::Hits(_) => Some("hits"),
                FeedMessage::Heal { .. } => Some("heal"),
                _ => None,
            })
            .collect();
        assert_eq!(order, ["hits", "heal", "hits"]);
    }

    #[test]
    fn hit_carries_how_it_landed() {
        let (mut feed, events) = feed_counting_everyone();
        feed.apply([
            hit(10, 300, 9_001, 100),
            with_outcome(hit(11, 300, 9_001, 100), |damage| {
                damage.perfect = true;
                damage.double = true;
            }),
            with_outcome(hit(12, 300, 9_001, 100), |damage| damage.parried = true),
            with_outcome(hit(13, 300, 9_001, 100), |damage| damage.blocked = true),
            with_outcome(hit(14, 300, 9_001, 1), |damage| {
                damage.perfect_block = true;
            }),
        ]);

        let landed: Vec<(bool, bool, bool, bool)> = events
            .next_events()
            .unwrap()
            .into_iter()
            .map(|event| {
                assert_eq!((event.extra_hits, event.extra_damage), (3, 900));
                (event.perfect, event.double, event.parried, event.evaded)
            })
            .collect();
        assert_eq!(
            landed,
            [
                (false, false, false, false),
                (true, true, false, false),
                (false, false, true, false),
                (false, false, true, false),
                (false, false, true, false),
            ]
        );
    }

    #[test]
    fn avoided_hit_is_told_only_when_it_is_counted() {
        let (mut feed, events) = feed();
        feed.apply([
            identity(300, "Neha", 26, true),
            identity(301, "Kael", 7, false),
            spawn(AULDOR, AULDOR_CODE, true),
            avoided(10, 301, AULDOR),
            avoided(11, 300, AULDOR),
            avoided(12, 300, 9_001),
        ]);

        let told: Vec<(u64, bool, bool, u64)> = events
            .next_hits()
            .unwrap()
            .into_iter()
            .map(|hit| {
                let event = hit.event.expect("an avoided hit is told for its event");
                (
                    hit.timestamp_ms,
                    hit.boss.is_some(),
                    event.evaded,
                    event.damage,
                )
            })
            .collect();
        assert_eq!(told, [(11, true, true, 0), (12, false, true, 0)]);
    }

    #[test]
    fn avoided_hit_takes_nothing_off_the_stagger_gauge() {
        let (mut feed, events) = feed();
        feed.apply(party_of_three());
        feed.apply([
            spawn(AULDOR, AULDOR_CODE, true),
            avoided(20, 300, AULDOR),
            gauge(20, AULDOR, 1_790),
            avoided(30, 300, AULDOR),
            hit(30, 301, AULDOR, 100),
            gauge(30, AULDOR, 1_780),
        ]);

        assert_eq!(
            staggers(&events.others()),
            [(10, None), (10, Some(301))],
            "the hit that was avoided is no cause of a drop"
        );
    }

    #[test]
    fn other_players_are_left_out_once_the_local_player_is_known() {
        let (mut feed, events) = feed();
        feed.apply([
            identity(300, "Neha", 26, true),
            identity(301, "Kael", 7, false),
            hit(10, 301, 9_001, 500),
            hit(11, 778, 9_001, 800),
            hit(12, 300, 9_001, 100),
        ]);

        let sources: Vec<u64> = events
            .next_events()
            .unwrap()
            .iter()
            .map(|event| event.source.id)
            .collect();
        assert_eq!(sources, [300]);
    }

    #[test]
    fn local_actor_known_without_a_name_keeps_strangers_out() {
        let (mut feed, events) = feed();
        feed.apply([
            (1, CombatRecord::LocalActor(5_076)),
            skill_hit(778, 16_001_101),
            skill_hit(5_076, 13_043_450),
        ]);

        let batch = events.next_events().unwrap();
        assert_eq!(batch.len(), 1);
        assert_eq!(
            (batch[0].source.id, batch[0].source.class_name.as_str()),
            (5_076, "Assassin")
        );
    }

    #[test]
    fn identity_frame_decides_the_local_actor_over_the_stats_frame() {
        let (mut feed, events) = feed();
        feed.apply([
            identity(300, "Neha", 26, true),
            (1, CombatRecord::LocalActor(5_076)),
            hit(10, 5_076, 9_001, 500),
            hit(11, 300, 9_001, 100),
        ]);

        let batch = events.next_events().unwrap();
        assert_eq!(batch.len(), 1);
        assert_eq!(batch[0].source.id, 300);
    }

    #[test]
    fn other_players_count_when_they_are_asked_for() {
        let (mut feed, events) = feed_showing_others(true);
        feed.apply([
            identity(300, "Neha", 26, true),
            identity(301, "Kael", 7, false),
            hit(10, 301, 9_001, 500),
            hit(11, 300, 9_001, 100),
        ]);

        let sources: Vec<u64> = events
            .next_events()
            .unwrap()
            .iter()
            .map(|event| event.source.id)
            .collect();
        assert_eq!(sources, [301, 300]);
    }

    #[test]
    fn party_members_count_and_strangers_do_not() {
        let (mut feed, events) = feed();
        feed.apply(party_of_three());
        feed.apply([
            roster(&["Neha", "Kael"]),
            hit(10, 301, 9_001, 500),
            hit(11, 302, 9_001, 800),
            hit(12, 300, 9_001, 100),
        ]);

        assert_eq!(events.sources(), [301, 300]);
    }

    #[test]
    fn member_who_joins_counts_from_then_on() {
        let (mut feed, events) = feed();
        feed.apply(party_of_three());
        feed.apply([
            roster(&["Neha"]),
            hit(10, 301, 9_001, 500),
            party(PartyRecord::Member(member("Kael"))),
            hit(11, 301, 9_001, 800),
            hit(12, 302, 9_001, 100),
        ]);

        let counted: Vec<u64> = events
            .next_events()
            .unwrap()
            .iter()
            .map(|event| event.damage)
            .collect();
        assert_eq!(counted, [800]);
    }

    #[test]
    fn new_roster_replaces_the_party() {
        let (mut feed, events) = feed();
        feed.apply(party_of_three());
        feed.apply([
            roster(&["Neha", "Kael"]),
            roster(&["Neha", "Mira"]),
            hit(10, 301, 9_001, 500),
            hit(11, 302, 9_001, 800),
        ]);

        assert_eq!(events.sources(), [302]);
    }

    #[test]
    fn leaving_the_party_keeps_only_the_local_player() {
        let (mut feed, events) = feed();
        feed.apply(party_of_three());
        feed.apply([
            roster(&["Neha", "Kael"]),
            party(PartyRecord::Left),
            hit(10, 301, 9_001, 500),
            hit(11, 300, 9_001, 100),
        ]);

        assert_eq!(events.sources(), [300]);
    }

    #[test]
    fn hit_on_a_boss_names_it_and_counts_as_boss_damage() {
        let (mut feed, events) = feed();
        feed.apply([
            identity(300, "Neha", 26, true),
            spawn(AULDOR, AULDOR_CODE, true),
            hit(10, 300, AULDOR, 100),
            hit(11, 300, 9_001, 100),
        ]);

        let hits = events.next_hits().unwrap();
        assert_eq!(hits[0].boss, Some(auldor(1_000)));
        assert_eq!(
            hits[0].event.as_ref().map(|event| event.target_kind),
            Some(TargetKind::Boss)
        );
        assert_eq!(hits[1].boss, None);
        assert_eq!(
            hits[1].event.as_ref().map(|event| event.target_kind),
            Some(TargetKind::Normal)
        );
    }

    #[test]
    fn stranger_hitting_a_boss_is_reported_without_being_counted() {
        let (mut feed, events) = feed();
        feed.apply([
            identity(300, "Neha", 26, true),
            spawn(AULDOR, AULDOR_CODE, true),
            hit(10, 778, 9_001, 500),
            hit(11, 778, AULDOR, 500),
        ]);

        assert_eq!(events.bosses(), [(Some(auldor(1_000)), false)]);
    }

    #[test]
    fn boss_health_is_sent_between_the_hits_around_it() {
        let (mut feed, events) = feed_counting_everyone();
        feed.apply([
            spawn(AULDOR, AULDOR_CODE, true),
            hit(10, 300, AULDOR, 100),
            health(AULDOR, 640),
            health(9_001, 5),
            hit(20, 300, AULDOR, 100),
        ]);

        let messages: Vec<FeedMessage> = events.0.try_iter().collect();
        let [
            FeedMessage::Hits(before),
            FeedMessage::BossHealth {
                timestamp_ms: 15,
                id,
                hp: 640,
            },
            FeedMessage::Hits(after),
        ] = messages.as_slice()
        else {
            panic!("unexpected messages: {messages:?}");
        };
        assert_eq!(*id, u64::from(AULDOR));
        assert_eq!(before[0].boss, Some(auldor(1_000)));
        assert_eq!(after[0].boss, Some(auldor(640)));
    }

    #[test]
    fn dead_boss_takes_no_more_boss_hits() {
        let (mut feed, events) = feed_counting_everyone();
        feed.apply([
            spawn(AULDOR, AULDOR_CODE, true),
            health(AULDOR, 0),
            hit(20, 300, AULDOR, 100),
        ]);

        assert_eq!(events.bosses(), [(None, true)]);
    }

    #[test]
    fn boss_is_decided_by_the_table_or_by_the_grade_of_a_named_npc() {
        let expected = [
            (RAUR_CODE, false, true),
            (MINION_CODE, true, true),
            (MINION_CODE, false, false),
            (UNNAMED_CODE, true, false),
        ];
        for (npc_code, grade, boss) in expected {
            let (mut feed, events) = feed_counting_everyone();
            feed.apply([spawn(500, npc_code, grade), hit(10, 300, 500, 100)]);
            assert_eq!(
                events.bosses()[0].0.is_some(),
                boss,
                "npc {npc_code} grade {grade}"
            );
        }
    }

    #[test]
    fn training_dummy_is_named_where_a_boss_would_be() {
        for (npc_code, name) in [
            (SCARECROW_CODE, "Training Scarecrow"),
            (WIRE_SCARECROW_CODE, "Melee Training Scarecrow"),
        ] {
            let (mut feed, events) = feed_counting_everyone();
            feed.apply([spawn(500, npc_code, false), hit(10, LOCAL, 500, 100)]);
            let bosses = events.bosses();
            let [(Some(dummy), true)] = bosses.as_slice() else {
                panic!("npc {npc_code} is not a named target: {bosses:?}");
            };
            assert!(dummy.dummy, "npc {npc_code}");
            assert_eq!(dummy.name, name);
            assert_eq!(dummy.npc_code, npc_code);
        }
    }

    #[test]
    fn dummy_is_named_only_for_the_local_player_and_its_summon() {
        let (mut feed, events) = feed_counting_everyone();
        feed.apply([
            identity(LOCAL, "Neha", 26, true),
            identity(301, "Kael", 7, false),
            spawn(500, SCARECROW_CODE, false),
            summon(600, "Neha"),
            summon(601, "Kael"),
            hit(10, 301, 500, 100),
            hit(11, 601, 500, 100),
            hit(12, 600, 500, 100),
            hit(13, LOCAL, 9_001, 100),
        ]);

        let seen: Vec<(u64, bool, bool)> = events
            .next_hits()
            .unwrap()
            .into_iter()
            .map(|hit| (hit.timestamp_ms, hit.boss.is_some(), hit.own))
            .collect();
        assert_eq!(
            seen,
            [
                (10, false, false),
                (11, false, false),
                (12, true, true),
                (13, false, true)
            ]
        );
    }

    #[test]
    fn dummy_at_no_health_is_still_the_local_player_target() {
        let (mut feed, events) = feed_counting_everyone();
        feed.apply([
            spawn(500, SCARECROW_CODE, false),
            health(500, 0),
            hit(20, LOCAL, 500, 100),
        ]);

        assert!(matches!(
            events.bosses().as_slice(),
            [(Some(dummy), true)] if dummy.dummy
        ));
    }

    fn buff(
        timestamp_ms: u64,
        caster_id: u32,
        instance: u32,
        duration_ms: u64,
    ) -> (u64, CombatRecord) {
        (
            timestamp_ms,
            CombatRecord::Buff(BuffRecord {
                target_id: LOCAL,
                instance,
                buff_id: 77,
                caster_id,
                skill_id: None,
                duration_ms,
                ends_at_ms: 0,
                change: neha_protocol::BuffChange::Applied,
            }),
        )
    }

    fn buff_ended(timestamp_ms: u64, instance: u32) -> (u64, CombatRecord) {
        (
            timestamp_ms,
            CombatRecord::BuffEnd(BuffEndRecord {
                target_id: LOCAL,
                instance,
                reason: 1,
                remover_id: None,
                remover_skill_id: None,
            }),
        )
    }

    fn outside_buffs(events: &Received) -> Vec<(u64, bool)> {
        events
            .others()
            .into_iter()
            .filter_map(|message| match message {
                FeedMessage::OutsideBuff { timestamp_ms, on } => Some((timestamp_ms, on)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn effect_cast_by_another_player_on_the_local_one_is_told_while_it_lasts() {
        let (mut feed, events) = feed_counting_everyone();
        feed.apply([
            identity(301, "Kael", 7, false),
            summon(600, "Kael"),
            // Its own effects and those of the place are no one else's.
            buff(10, LOCAL, 1, 5_000),
            buff(11, 9_001, 2, 5_000),
            buff(20, 301, 3, 5_000),
            buff(21, 600, 4, 5_000),
            buff_ended(30, 3),
            buff_ended(40, 4),
        ]);
        assert_eq!(outside_buffs(&events), [(20, true), (40, false)]);
    }

    #[test]
    fn effect_whose_end_frame_never_came_is_over_when_its_time_is_up() {
        let (mut feed, events) = feed_counting_everyone();
        feed.apply([
            identity(301, "Kael", 7, false),
            buff(100, 301, 3, 5_000),
            hit(5_099, LOCAL, 9_001, 10),
            hit(5_100, LOCAL, 9_001, 10),
        ]);
        assert_eq!(outside_buffs(&events), [(100, true), (5_100, false)]);
    }

    #[test]
    fn summoned_actor_is_never_a_boss() {
        let (mut feed, events) = feed_counting_everyone();
        let (timestamp_ms, CombatRecord::Spawn(summon)) = spawn(500, AULDOR_CODE, true) else {
            unreachable!()
        };
        feed.apply([
            (
                timestamp_ms,
                CombatRecord::Spawn(SpawnRecord {
                    owner: Some("Kael".to_owned()),
                    ..summon
                }),
            ),
            hit(10, 300, 500, 100),
        ]);

        assert_eq!(events.bosses(), [(None, true)]);
    }

    fn summon(actor_id: u32, owner: &str) -> (u64, CombatRecord) {
        let (timestamp_ms, CombatRecord::Spawn(spawn)) = spawn(actor_id, MINION_CODE, false) else {
            unreachable!()
        };
        (
            timestamp_ms,
            CombatRecord::Spawn(SpawnRecord {
                owner: Some(owner.to_owned()),
                ..spawn
            }),
        )
    }

    fn summon_by_id(actor_id: u32, owner_id: u32) -> (u64, CombatRecord) {
        let (timestamp_ms, CombatRecord::Spawn(spawn)) = summon(actor_id, "unused") else {
            unreachable!()
        };
        (
            timestamp_ms,
            CombatRecord::Spawn(SpawnRecord {
                owner: None,
                owner_id: Some(owner_id),
                ..spawn
            }),
        )
    }

    #[test]
    fn summon_owner_actor_id_resolves_to_the_known_player_not_a_stranger() {
        let (mut feed, events) = feed();
        feed.apply(party_of_three());
        feed.apply([
            roster(&["Neha", "Kael"]),
            summon_by_id(600, 301),
            summon_by_id(601, 999),
            hit(10, 600, 9_001, 100),
            hit(11, 601, 9_001, 400),
        ]);

        let sources: Vec<(u64, String, u64)> = events
            .next_events()
            .unwrap()
            .into_iter()
            .map(|event| (event.source.id, event.source.name, event.damage))
            .collect();
        assert_eq!(sources, [(301, "Kael".to_owned(), 100)]);
    }

    #[test]
    fn summon_hits_belong_to_its_owner_and_a_stranger_summon_is_not_counted() {
        let (mut feed, events) = feed();
        feed.apply(party_of_three());
        feed.apply([
            roster(&["Neha", "Kael"]),
            identity(700, "Nyla", 8, false),
            summon(600, "Kael"),
            summon(601, "Neha"),
            summon(602, "Nyla"),
            hit(10, 600, 9_001, 100),
            hit(11, 601, 9_001, 200),
            hit(12, 602, 9_001, 400),
        ]);

        let sources: Vec<(u64, String, u64)> = events
            .next_events()
            .unwrap()
            .into_iter()
            .map(|event| (event.source.id, event.source.name, event.damage))
            .collect();
        assert_eq!(
            sources,
            [(301, "Kael".to_owned(), 100), (300, "Neha".to_owned(), 200)]
        );
    }

    #[test]
    fn heal_of_a_summon_is_its_owner_s_and_a_monster_s_is_no_one_s() {
        let (mut feed, events) = feed();
        feed.apply(party_of_three());
        feed.apply([
            roster(&["Neha", "Kael"]),
            summon(600, "Kael"),
            summon(601, "Nyla"),
            spawn(602, MINION_CODE, false),
            hit(10, 600, 300, 70),
            hit(11, 601, 300, 80),
            hit(12, 602, 300, 90),
        ]);

        let heals: Vec<(u64, u64, bool)> = events
            .0
            .try_iter()
            .filter_map(|message| match message {
                FeedMessage::Heal {
                    player,
                    amount,
                    own,
                    ..
                } => Some((player.id, amount, own)),
                _ => None,
            })
            .collect();
        assert_eq!(heals, [(301, 70, false)]);
    }

    #[test]
    fn despawned_summon_frees_its_id() {
        let (mut feed, events) = feed();
        feed.apply(party_of_three());
        feed.apply([
            summon(600, "Neha"),
            despawn(600, false),
            spawn(600, MINION_CODE, false),
            hit(10, 600, 9_001, 100),
        ]);

        assert_eq!(events.sources(), Vec::<u64>::new());
    }

    #[test]
    fn actor_id_taken_by_a_common_spawn_stops_being_a_boss() {
        let (mut feed, events) = feed_counting_everyone();
        feed.apply([
            spawn(AULDOR, AULDOR_CODE, true),
            spawn(AULDOR, UNNAMED_CODE, false),
            hit(10, 300, AULDOR, 100),
        ]);

        assert_eq!(events.bosses(), [(None, true)]);
    }

    #[test]
    fn boss_acting_on_itself_is_not_a_hit_on_it() {
        let (mut feed, events) = feed();
        feed.apply([
            identity(300, "Neha", 26, true),
            spawn(AULDOR, AULDOR_CODE, true),
            hit(10, AULDOR, AULDOR, 100),
        ]);

        assert_eq!(events.next_hits(), None);
    }

    #[test]
    fn despawn_forgets_the_actor_so_its_id_can_name_another() {
        let (mut feed, events) = feed();
        feed.apply(party_of_three());
        feed.apply([
            roster(&["Neha", "Kael"]),
            skill_hit(5_076, 13_043_450),
            despawn(301, false),
            despawn(5_076, false),
            despawn(300, true),
            hit(20, 301, 9_001, 500),
            hit(21, 300, 301, 200),
        ]);
        feed.apply([skill_hit(5_076, 300_111_511)]);

        let counted: Vec<(u64, String, u64)> = events
            .next_events()
            .unwrap()
            .into_iter()
            .map(|event| (event.source.id, event.source.name, event.target_id))
            .collect();
        assert_eq!(counted, [(300, "Neha".to_owned(), 301)]);
        assert_eq!(feed.actors.get(&301), None);
        assert_eq!(feed.skill_classes.get(&5_076), None);
    }

    #[test]
    fn boss_despawn_follows_the_hits_before_it_and_frees_the_id() {
        let (mut feed, events) = feed_counting_everyone();
        feed.apply([
            spawn(AULDOR, AULDOR_CODE, true),
            hit(10, 300, AULDOR, 100),
            despawn(AULDOR, true),
            hit(20, 300, AULDOR, 100),
        ]);

        let messages: Vec<FeedMessage> = events.0.try_iter().collect();
        let [
            FeedMessage::Hits(before),
            FeedMessage::BossDespawn {
                timestamp_ms: 16,
                id,
                died: true,
            },
            FeedMessage::Hits(after),
        ] = messages.as_slice()
        else {
            panic!("unexpected messages: {messages:?}");
        };
        assert_eq!(*id, u64::from(AULDOR));
        assert_eq!(before[0].boss, Some(auldor(1_000)));
        assert_eq!(after[0].boss, None);
    }

    #[test]
    fn despawn_of_a_common_actor_sends_nothing() {
        let (mut feed, events) = feed();
        feed.apply([despawn(9_001, true)]);

        assert!(events.0.try_recv().is_err());
    }

    #[test]
    fn despawn_of_a_spawned_common_npc_is_sent() {
        let (mut feed, events) = feed_counting_everyone();
        feed.apply([spawn(9_001, 1, false), despawn(9_001, true)]);

        let messages: Vec<FeedMessage> = events.0.try_iter().collect();
        assert_eq!(
            messages,
            [FeedMessage::BossDespawn {
                timestamp_ms: 16,
                id: 9_001,
                died: true,
            }]
        );
    }

    #[test]
    fn unidentified_actor_takes_the_class_of_its_skill_line() {
        let (mut feed, events) = feed_counting_everyone();
        feed.apply([skill_hit(5_076, 13_043_450)]);

        let source = &events.next_events().unwrap()[0].source;
        assert_eq!(source.name, "#5076");
        assert_eq!(
            (source.class_id, source.class_name.as_str()),
            (Some(13), "Assassin")
        );
    }

    #[test]
    fn class_taken_from_a_skill_survives_hits_that_carry_no_class() {
        let (mut feed, events) = feed_counting_everyone();
        feed.apply([
            skill_hit(5_076, 300_111_511),
            skill_hit(5_076, 13_043_450),
            skill_hit(5_076, 1_373_000_712),
        ]);

        // The first hit is no one's yet: nothing but a skill of a class tells a player.
        assert_eq!(
            classes(events.next_events().unwrap()),
            [
                (Some(13), "Assassin".to_owned()),
                (Some(13), "Assassin".to_owned()),
            ]
        );
    }

    #[test]
    fn reused_actor_id_follows_the_skills_of_its_new_owner() {
        let (mut feed, events) = feed_counting_everyone();
        feed.apply([skill_hit(5_076, 13_043_450), skill_hit(5_076, 17_010_000)]);

        assert_eq!(
            classes(events.next_events().unwrap()),
            [
                (Some(13), "Assassin".to_owned()),
                (Some(17), "Cleric".to_owned()),
            ]
        );
    }

    #[test]
    fn identified_actor_without_a_known_job_takes_the_class_of_its_skill_line() {
        let (mut feed, events) = feed_counting_everyone();
        feed.apply([identity(301, "Kael", 0, false), skill_hit(301, 18_010_000)]);

        let source = &events.next_events().unwrap()[0].source;
        assert_eq!(source.name, "Kael");
        assert_eq!(
            (source.class_id, source.class_name.as_str()),
            (Some(18), "Chanter")
        );
    }

    #[test]
    fn job_from_the_identity_frame_wins_over_the_skill_line() {
        let (mut feed, events) = feed_counting_everyone();
        feed.apply([skill_hit(301, 11_020_345)]);
        feed.apply([identity(301, "Kael", 26, false), skill_hit(301, 11_020_345)]);

        assert_eq!(
            classes(events.next_events().unwrap()),
            [(Some(11), "Gladiator".to_owned())]
        );
        assert_eq!(
            classes(events.next_events().unwrap()),
            [(Some(15), "Sorcerer".to_owned())]
        );
    }

    #[test]
    fn skill_lines_map_to_frontend_classes() {
        let expected = [
            (11_000_001, Some(11)),
            (12_010_000, Some(12)),
            (13_043_450, Some(13)),
            (14_010_000, Some(14)),
            (15_000_000, Some(15)),
            (16_001_101, Some(16)),
            (17_010_000, Some(17)),
            (18_010_000, Some(18)),
            (19_999_999, Some(19)),
            (1, None),
            (10_999_999, None),
            (20_000_000, None),
            (30_000_000, None),
            (300_111_511, None),
            (1_373_000_712, None),
        ];
        for (actor_id, (raw_skill_id, class_id)) in (1..).zip(expected) {
            let (mut feed, events) = feed_counting_everyone();
            feed.apply([skill_hit(actor_id, raw_skill_id)]);
            let counted = events.next_events().unwrap_or_default();
            let classes: Vec<Option<u32>> =
                counted.iter().map(|event| event.source.class_id).collect();
            let expected: Vec<Option<u32>> = class_id.map(Some).into_iter().collect();
            assert_eq!(classes, expected, "skill {raw_skill_id}");
        }
    }

    #[test]
    fn identity_that_arrives_late_names_the_following_hits() {
        let (mut feed, events) = feed_counting_everyone();
        feed.apply([hit(10, 301, 9_001, 100)]);
        feed.apply([identity(301, "Kael", 7, false), hit(20, 301, 9_001, 200)]);

        assert_eq!(events.next_events().unwrap()[0].source.name, "#301");
        let named = &events.next_events().unwrap()[0].source;
        assert_eq!((named.id, named.name.as_str()), (301, "Kael"));
        assert_eq!(named.class_name, "Gladiator");
    }

    #[test]
    fn local_identity_is_announced_once_and_other_players_never() {
        let (mut feed, events) = feed();
        feed.apply([
            identity(300, "Neha", 26, true),
            identity(301, "Kael", 7, false),
            identity(300, "Neha", 26, true),
        ]);
        let messages: Vec<FeedMessage> = events.0.try_iter().collect();
        assert_eq!(messages, [FeedMessage::LocalPlayer("Neha".to_owned())]);
    }

    #[test]
    fn job_ranges_map_to_frontend_classes() {
        let expected = [
            (5, 11),
            (8, 11),
            (9, 12),
            (16, 14),
            (17, 13),
            (24, 16),
            (25, 15),
            (32, 17),
            (36, 18),
            (45, 19),
            (48, 19),
        ];
        for (job, class_id) in expected {
            assert_eq!(
                class_of_job(job).map(|(id, _)| id),
                Some(class_id),
                "job {job}"
            );
        }
        for job in [0, 4, 37, 44, 49, 255] {
            assert_eq!(class_of_job(job), None, "job {job}");
        }
    }

    #[test]
    fn closed_meter_feed_does_not_stop_decoding() {
        let (mut feed, events) = feed();
        drop(events);
        feed.apply([identity(300, "Neha", 26, true)]);
        feed.apply([hit(10, 301, 9_001, 100)]);
        feed.apply([hit(11, 301, 9_001, 100)]);
        assert!(feed.sink.is_none());
    }

    fn battle(timestamp_ms: u64, actor_id: u32, in_combat: bool) -> (u64, CombatRecord) {
        (
            timestamp_ms,
            CombatRecord::Battle(BattleRecord {
                actor_id,
                in_combat,
                timer_ends_at_ms: None,
            }),
        )
    }

    fn party_health(timestamp_ms: u64, actor_id: u32, hp: u32) -> (u64, CombatRecord) {
        (
            timestamp_ms,
            CombatRecord::PartyHealth(PartyHealthRecord {
                actor_id,
                hp,
                max_hp: 30_000,
            }),
        )
    }

    fn health_at(timestamp_ms: u64, actor_id: u32, hp: u32) -> (u64, CombatRecord) {
        (
            timestamp_ms,
            CombatRecord::Health(HealthRecord { actor_id, hp }),
        )
    }

    fn died(timestamp_ms: u64, target_id: u32) -> (u64, CombatRecord) {
        (
            timestamp_ms,
            CombatRecord::BuffEnd(BuffEndRecord {
                target_id,
                instance: 3,
                reason: BUFF_END_DIED,
                remover_id: None,
                remover_skill_id: None,
            }),
        )
    }

    fn gauge(timestamp_ms: u64, actor_id: u32, left: u32) -> (u64, CombatRecord) {
        (
            timestamp_ms,
            CombatRecord::Stagger(StaggerRecord::Gauge {
                actor_id,
                left,
                max: 1_800,
                locked: false,
            }),
        )
    }

    fn deaths(messages: &[FeedMessage]) -> Vec<(u64, bool)> {
        messages
            .iter()
            .filter_map(|message| match message {
                FeedMessage::Death { id, .. } => Some((*id, true)),
                FeedMessage::Revive { id, .. } => Some((*id, false)),
                _ => None,
            })
            .collect()
    }

    fn staggers(messages: &[FeedMessage]) -> Vec<(u64, Option<u64>)> {
        messages
            .iter()
            .filter_map(|message| match message {
                FeedMessage::Stagger { drop, by, .. } => Some((*drop, *by)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn only_a_boss_flag_is_sent_and_a_dead_boss_entering_combat_is_ignored() {
        let (mut feed, events) = feed();
        feed.apply(party_of_three());
        feed.apply([
            spawn(AULDOR, AULDOR_CODE, true),
            battle(2, 300, true),
            battle(3, AULDOR, true),
            health(AULDOR, 0),
            battle(16, AULDOR, false),
            battle(17, AULDOR, true),
        ]);

        let flags: Vec<(u64, bool, u64)> = events
            .others()
            .into_iter()
            .filter_map(|message| match message {
                FeedMessage::BossCombat {
                    boss, in_combat, ..
                } => Some((boss.id, in_combat, boss.hp)),
                _ => None,
            })
            .collect();
        assert_eq!(
            flags,
            [
                (u64::from(AULDOR), true, 1_000),
                (u64::from(AULDOR), false, 0)
            ]
        );
    }

    #[test]
    fn training_dummy_flags_are_not_sent() {
        let (mut feed, events) = feed();
        feed.apply([spawn(500, SCARECROW_CODE, false), battle(2, 500, true)]);
        assert!(events.others().is_empty());
    }

    #[test]
    fn map_is_sent_only_when_it_changes() {
        let (mut feed, events) = feed();
        let map = |timestamp_ms, map_id| (timestamp_ms, CombatRecord::Map(MapRecord { map_id }));
        feed.apply([
            identity(300, "Neha", 26, true),
            map(1, 600_013),
            map(2, 600_013),
            map(3, 1),
        ]);

        let maps: Vec<u32> = events
            .others()
            .into_iter()
            .filter_map(|message| match message {
                FeedMessage::Map { id, .. } => Some(id),
                _ => None,
            })
            .collect();
        assert_eq!(maps, [600_013, 1]);
    }

    #[test]
    fn one_death_is_one_death_whichever_frame_tells_it() {
        let (mut feed, events) = feed();
        feed.apply(party_of_three());
        feed.apply([
            party_health(10, 301, 20_000),
            party_health(10, 302, 20_000),
            // The local player: its own health, then the effects its death ends.
            health_at(100, 300, 0),
            died(150, 300),
            // A member: its effects first, its party health half a second behind.
            died(200, 301),
            party_health(300, 301, 15_000),
            party_health(800, 301, 0),
            health_at(3_000, 300, 9_000),
            health_at(3_400, 301, 26_000),
            party_health(3_700, 301, 26_000),
        ]);

        assert_eq!(
            deaths(&events.others()),
            [(300, true), (301, true), (300, false), (301, false)]
        );
    }

    #[test]
    fn member_out_of_sight_dies_and_comes_back_by_its_party_health() {
        let (mut feed, events) = feed();
        feed.apply(party_of_three());
        feed.apply([
            party_health(10, 302, 20_000),
            party_health(1_000, 302, 0),
            party_health(5_000, 302, 12_000),
        ]);

        assert_eq!(deaths(&events.others()), [(302, true), (302, false)]);
    }

    #[test]
    fn effect_ending_by_death_on_a_monster_is_not_a_death() {
        let (mut feed, events) = feed();
        feed.apply(party_of_three());
        feed.apply([
            spawn(AULDOR, AULDOR_CODE, true),
            died(100, AULDOR),
            died(100, 9_001),
        ]);

        assert!(deaths(&events.others()).is_empty());
    }

    #[test]
    fn wipe_when_the_local_player_and_every_member_are_dead() {
        let (mut feed, events) = feed();
        feed.apply(party_of_three());
        feed.apply([
            party_health(10, 301, 20_000),
            party_health(10, 302, 20_000),
            died(100, 301),
            health_at(200, 300, 0),
        ]);
        let wiped = |messages: &[FeedMessage]| {
            messages
                .iter()
                .any(|message| matches!(message, FeedMessage::Wipe { .. }))
        };
        assert!(!wiped(&events.others()), "Mira is still up");

        feed.apply([died(300, 302)]);
        assert!(wiped(&events.others()));
    }

    #[test]
    fn member_who_left_the_party_does_not_hold_off_a_wipe() {
        let (mut feed, events) = feed();
        feed.apply(party_of_three());
        feed.apply([
            roster(&["Neha", "Kael", "Mira"]),
            party_health(10, 301, 20_000),
            party_health(10, 302, 20_000),
            roster(&["Neha", "Kael"]),
            died(100, 301),
            health_at(200, 300, 0),
        ]);

        assert!(
            events
                .others()
                .iter()
                .any(|message| matches!(message, FeedMessage::Wipe { .. }))
        );
    }

    #[test]
    fn solo_player_dying_is_a_wipe() {
        let (mut feed, events) = feed();
        feed.apply([identity(300, "Neha", 26, true), health_at(100, 300, 0)]);

        assert!(
            events
                .others()
                .iter()
                .any(|message| matches!(message, FeedMessage::Wipe { .. }))
        );
    }

    #[test]
    fn stagger_drop_goes_to_the_only_actor_that_hit_in_that_instant() {
        let (mut feed, events) = feed();
        feed.apply(party_of_three());
        feed.apply([
            spawn(AULDOR, AULDOR_CODE, true),
            hit(20, 300, AULDOR, 100),
            hit(20, 300, AULDOR, 100),
            gauge(20, AULDOR, 1_790),
            gauge(20, AULDOR, 1_780),
            gauge(30, AULDOR, 1_770),
        ]);

        assert_eq!(
            staggers(&events.others()),
            [(10, Some(300)), (10, Some(300)), (10, None)],
            "a drop with no hit in its instant has no cause"
        );
    }

    #[test]
    fn stagger_drop_of_several_actors_goes_by_the_size_a_skill_is_known_to_take() {
        let (mut feed, events) = feed();
        feed.apply(party_of_three());
        let with_skill = |timestamp_ms, actor_id, raw_skill_id| {
            let (_, CombatRecord::Damage(damage)) = hit(timestamp_ms, actor_id, AULDOR, 100) else {
                unreachable!()
            };
            (
                timestamp_ms,
                CombatRecord::Damage(DamageRecord {
                    raw_skill_id,
                    ..damage
                }),
            )
        };
        feed.apply([
            spawn(AULDOR, AULDOR_CODE, true),
            with_skill(20, 301, 11_020_345),
            gauge(20, AULDOR, 1_785),
            with_skill(30, 302, 14_010_000),
            gauge(30, AULDOR, 1_780),
            with_skill(40, 301, 11_020_345),
            with_skill(40, 302, 14_010_000),
            gauge(40, AULDOR, 1_775),
            gauge(40, AULDOR, 1_760),
            with_skill(50, 301, 11_000_001),
            with_skill(50, 302, 14_000_001),
            gauge(50, AULDOR, 1_750),
        ]);

        assert_eq!(
            staggers(&events.others()),
            [
                (15, Some(301)),
                (5, Some(302)),
                (5, Some(302)),
                (15, Some(301)),
                (10, None)
            ]
        );
    }

    #[test]
    fn broken_gauge_drops_what_was_left_and_shows_the_stagger() {
        let (mut feed, events) = feed();
        feed.apply(party_of_three());
        feed.apply([
            spawn(AULDOR, AULDOR_CODE, true),
            gauge(20, AULDOR, 30),
            hit(30, 300, AULDOR, 100),
            (
                30,
                CombatRecord::Stagger(StaggerRecord::Broken { actor_id: AULDOR }),
            ),
        ]);

        let last = events.others().into_iter().last();
        let Some(FeedMessage::Stagger {
            gauge, drop, by, ..
        }) = last
        else {
            panic!("no stagger message: {last:?}");
        };
        assert_eq!((drop, by), (30, Some(300)));
        assert_eq!(
            gauge,
            StaggerGauge {
                left: 0,
                max: 1_800,
                locked: false,
                broken: true
            }
        );
    }

    fn powers(messages: &[FeedMessage]) -> Vec<(u64, Option<u64>)> {
        messages
            .iter()
            .filter_map(|message| match message {
                FeedMessage::CombatPower { id, combat_power } => Some((*id, *combat_power)),
                _ => None,
            })
            .collect()
    }

    fn own_power(combat_power: u32) -> (u64, CombatRecord) {
        (
            1,
            CombatRecord::CombatPower(CombatPowerRecord { combat_power }),
        )
    }

    fn profile(name: &str, actor_id: Option<u32>, combat_power: u32) -> (u64, CombatRecord) {
        (
            1,
            CombatRecord::PartyProfile(PartyProfileRecord {
                character_id: 7,
                server: 2_403,
                name: name.to_owned(),
                job: 20,
                level: 45,
                combat_power,
                actor_id,
            }),
        )
    }

    #[test]
    fn local_combat_power_is_the_last_of_its_own_frames() {
        let (mut feed, events) = feed();
        feed.apply([
            own_power(196_751),
            own_power(217_749),
            own_power(257_757),
            identity(300, "Neha", 26, true),
        ]);
        let sent = powers(&events.others());
        assert_eq!(sent.last(), Some(&(300, Some(257_757))), "{sent:?}");

        feed.apply([own_power(258_000)]);
        assert_eq!(powers(&events.others()), [(300, Some(258_000))]);
    }

    #[test]
    fn member_combat_power_comes_from_the_profile_by_actor_or_by_name() {
        let (mut feed, events) = feed();
        feed.apply(party_of_three());
        let _ = events.others();
        feed.apply([
            profile("Kael", Some(301), 241_310),
            profile("Rin", None, 198_455),
            identity(304, "Rin", 30, false),
            identity(305, "Stranger", 7, false),
            identity(301, "Stranger", 7, false),
        ]);

        assert_eq!(
            powers(&events.others()),
            [(301, Some(241_310)), (304, Some(198_455)), (301, None)],
            "an id given to someone else loses the power it had"
        );
    }

    #[test]
    fn profile_of_a_member_already_named_reaches_its_actor() {
        let (mut feed, events) = feed();
        feed.apply(party_of_three());
        let _ = events.others();
        feed.apply([profile("Mira", None, 236_902)]);

        assert_eq!(powers(&events.others()), [(302, Some(236_902))]);
    }

    #[test]
    fn party_updates_replace_a_members_loading_combat_power() {
        let (mut feed, events) = feed();
        feed.apply(party_of_three());
        let _ = events.others();
        feed.apply([profile("Mira", Some(302), 213_000)]);
        assert_eq!(powers(&events.others()), [(302, Some(213_000))]);

        let mut mira = member("Mira");
        mira.combat_power = 283_000;
        feed.apply([party(PartyRecord::Member(mira.clone()))]);
        assert_eq!(powers(&events.others()), [(302, Some(283_000))]);

        mira.combat_power = 284_000;
        feed.apply([party(PartyRecord::Roster(vec![
            member("Neha"),
            mira.clone(),
        ]))]);
        assert_eq!(powers(&events.others()), [(302, Some(284_000))]);

        mira.combat_power = 0;
        feed.apply([party(PartyRecord::Member(mira))]);
        assert!(
            powers(&events.others()).is_empty(),
            "zero must not erase a known CP"
        );
    }

    fn local_skill_use(timestamp_ms: u64, actor_id: u32) -> (u64, CombatRecord) {
        (
            timestamp_ms,
            CombatRecord::SkillUse(SkillUseRecord {
                actor_id,
                skill_id: 16_120_000,
                raw_skill_id: 16_120_010,
                cast_id: 9,
                target_id: 0,
            }),
        )
    }

    #[test]
    fn summon_cast_by_a_local_player_known_only_by_its_stats_frame_is_its_own() {
        let (mut feed, events) = feed();
        let (_, summoned) = summon(600, "Neha");
        let (_, stranger) = summon(601, "Nyla");
        feed.apply([
            (5, CombatRecord::LocalActor(300)),
            local_skill_use(10, 300),
            (10, summoned),
            (20, stranger),
            hit(30, 600, 9_001, 120),
            hit(30, 601, 9_001, 130),
        ]);

        assert_eq!(events.sources(), [300]);
    }

    #[test]
    fn change_of_map_forgets_who_an_actor_id_was() {
        let (mut feed, events) = feed();
        let map = |timestamp_ms, map_id| (timestamp_ms, CombatRecord::Map(MapRecord { map_id }));
        feed.apply(party_of_three());
        feed.apply([
            roster(&["Neha", "Kael"]),
            summon(600, "Kael"),
            map(5, 600_013),
            map(6, 1),
            hit(10, 301, 9_001, 100),
            hit(10, 600, 9_001, 100),
            hit(10, 300, 9_001, 100),
        ]);

        assert_eq!(
            events.sources(),
            [300],
            "the ids of the last map name nobody in this one"
        );
    }
}
