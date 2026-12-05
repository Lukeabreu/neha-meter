//! Turns decoded protocol records into meter events, naming actors from the identity
//! frames seen so far.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
};

use neha_core::{CombatEvent, HitPosition, Player, Skill, TargetKind};
use neha_protocol::{
    CombatRecord, DamageRecord, DespawnRecord, HitSide, IdentityRecord, PartyRecord, SpawnRecord,
};

use crate::encounter::{Boss, Hit};

const UNKNOWN_CLASS: &str = "Unknown";
// The wire codes of some training dummies have no entry in the NPC table.
const DUMMY_NAME: &str = "Training Scarecrow";
// Records held while the local player is unknown; a few seconds of a crowded area fit.
const HELD_LIMIT: usize = 50_000;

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
    /// The boss left the world; `died` when it had reached zero health.
    BossDespawn {
        timestamp_ms: u64,
        id: u64,
        died: bool,
    },
    /// What counted players gave to players since the last message: heals, never damage.
    HealsLeftOut(u64),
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
    // Until the local player is known nobody can be told apart from a stranger, so
    // nothing is decided: the records wait and are replayed in order once it is known.
    held: VecDeque<(u64, CombatRecord)>,
    held_dropped: u64,
    healed: u64,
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
            held: VecDeque::new(),
            held_dropped: 0,
            healed: 0,
            show_others,
            sink: Some(sink),
        }
    }

    pub fn apply(&mut self, records: impl IntoIterator<Item = (u64, CombatRecord)>) {
        let mut ready = Vec::new();
        for (timestamp_ms, record) in records {
            if self.local.is_none() {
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
                    let hit = self.hit(timestamp_ms, &damage);
                    log::debug!(
                        "combat: damage actor={} target={} skill={} raw_skill={} damage={} crit={} side={:?} dot={} extra_hits={} extra_hit_damage={} cast={:?} actor_heal={} on_player={} counted={} boss={}",
                        damage.actor_id,
                        damage.target_id,
                        damage.skill_id,
                        damage.raw_skill_id,
                        damage.damage,
                        damage.critical,
                        damage.side,
                        damage.over_time,
                        damage.extra_hits,
                        damage.extra_hit_damage,
                        damage.cast_id,
                        damage.actor_heal,
                        self.is_player(damage.target_id),
                        hit.as_ref().is_some_and(|hit| hit.event.is_some()),
                        hit.as_ref().is_some_and(|hit| hit.boss.is_some())
                    );
                    hits.extend(hit);
                }
                CombatRecord::Spawn(spawn) => self.spawn(&spawn),
                CombatRecord::Health(health) => {
                    if let Some(boss) = self.bosses.get_mut(&health.actor_id) {
                        boss.hp = u64::from(health.hp);
                        let message = FeedMessage::BossHealth {
                            timestamp_ms,
                            id: boss.id,
                            hp: boss.hp,
                        };
                        // The hit that kills comes ahead of the health it leaves, and the
                        // meter has to count it before the fight is closed.
                        self.flush(&mut hits);
                        self.send(message);
                    }
                }
                CombatRecord::Party(party) => self.join(party),
                CombatRecord::Despawn(despawn) => {
                    if let Some(boss) = self.despawn(despawn) {
                        self.flush(&mut hits);
                        self.send(FeedMessage::BossDespawn {
                            timestamp_ms,
                            id: boss.id,
                            died: despawn.died,
                        });
                    }
                }
            }
        }
        self.flush(&mut hits);
    }

    fn flush(&mut self, hits: &mut Vec<Hit>) {
        if !hits.is_empty() {
            self.send(FeedMessage::Hits(std::mem::take(hits)));
        }
        if self.healed > 0 {
            let healed = std::mem::take(&mut self.healed);
            self.send(FeedMessage::HealsLeftOut(healed));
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
            self.actors.insert(identity.actor_id, actor);
        }
    }

    fn join(&mut self, record: PartyRecord) {
        match record {
            PartyRecord::Roster(members) => {
                let party: HashSet<String> =
                    members.into_iter().map(|member| member.name).collect();
                if party != self.party {
                    self.party = party;
                    self.log_party();
                }
            }
            PartyRecord::Member(member) => {
                if self.party.insert(member.name.clone()) {
                    log::info!("combat: party member joined: {}", member.name);
                    self.log_party();
                }
            }
            PartyRecord::Left => {
                if !self.party.is_empty() {
                    log::info!("combat: party left");
                    self.party.clear();
                }
            }
        }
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

    fn spawn(&mut self, spawn: &SpawnRecord) {
        match &spawn.owner {
            Some(owner) => {
                self.summons.insert(spawn.actor_id, owner.clone());
            }
            None => {
                self.summons.remove(&spawn.actor_id);
            }
        }
        let unowned = spawn.owner.is_none();
        let npc = unowned.then(|| neha_catalog::npc(spawn.npc_code)).flatten();
        let dummy = unowned && neha_catalog::training_dummy(spawn.npc_code);
        let name = match npc {
            Some(npc) if npc.boss || spawn.boss || dummy => npc.name,
            None if dummy => DUMMY_NAME,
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
        };
        self.bosses.insert(spawn.actor_id, boss);
    }

    /// Forgets the actor, whose id the next spawn may give to something else. Returns the
    /// boss it was.
    fn despawn(&mut self, despawn: DespawnRecord) -> Option<Boss> {
        let id = despawn.actor_id;
        // Its own character's identity only comes again with the next zone load.
        if self.local == Some(id) {
            log::info!("combat: local actor={id} despawned, died={}", despawn.died);
            return None;
        }
        self.skill_classes.remove(&id);
        self.summons.remove(&id);
        if let Some(actor) = self.actors.remove(&id) {
            log::info!(
                "combat: despawn actor={id} name={} died={}",
                actor.name,
                despawn.died
            );
        }
        let boss = self.bosses.remove(&id)?;
        log::info!(
            "combat: boss despawn actor={id} name={} hp={}/{} died={}",
            boss.name,
            boss.hp,
            boss.max_hp,
            despawn.died
        );
        Some(boss)
    }

    fn hit(&mut self, timestamp_ms: u64, damage: &DamageRecord) -> Option<Hit> {
        // The wire does not tell a heal from a hit: what lands on a player is a heal, or
        // the share of a monster's hit that a barrier took.
        if self.is_player(damage.target_id) {
            if self.is_player(damage.actor_id)
                && self.counts(damage.actor_id, self.actors.get(&damage.actor_id))
            {
                self.healed += u64::from(damage.damage);
            }
            return None;
        }
        let boss = self
            .bosses
            .get(&damage.target_id)
            // A dead boss still takes the ticks that were under way, and what a boss
            // does to itself is not an attack on it.
            .filter(|boss| boss.hp > 0 && damage.actor_id != damage.target_id)
            .cloned();
        let event = self.damage_event(timestamp_ms, damage, boss.is_some());
        (boss.is_some() || event.is_some()).then_some(Hit {
            timestamp_ms,
            boss,
            event,
        })
    }

    // Not the skill line: a tick of a barrier names the monster whose hit it took as
    // the actor of the caster's skill.
    fn is_player(&self, actor_id: u32) -> bool {
        self.local == Some(actor_id) || self.actors.contains_key(&actor_id)
    }

    // The local player first: two characters of other servers may share a name.
    fn actor_named(&self, name: &str) -> Option<u32> {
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
        on_boss: bool,
    ) -> Option<CombatEvent> {
        let source = match self.summons.get(&damage.actor_id) {
            Some(owner) => self.actor_named(owner)?,
            None => damage.actor_id,
        };
        let actor = self.actors.get(&source);
        if !self.counts(source, actor) {
            return None;
        }
        if let Some(class) = class_of_skill(damage.raw_skill_id) {
            self.skill_classes.insert(source, class);
        }
        let class = actor
            .and_then(|actor| actor.job)
            .and_then(class_of_job)
            .or_else(|| self.skill_classes.get(&source).copied());
        Some(CombatEvent {
            timestamp_ms,
            source: Player {
                id: u64::from(source),
                name: actor.map_or_else(|| format!("#{source}"), |actor| actor.name.clone()),
                class_id: class.map(|(id, _)| id),
                class_name: class.map_or(UNKNOWN_CLASS, |(_, name)| name).to_owned(),
            },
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
        })
    }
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
    match neha_catalog::skill(damage.raw_skill_id) {
        Some(skill) => Skill {
            id: skill.id,
            name: skill.name.to_owned(),
        },
        None => Skill {
            id: damage.skill_id,
            name: damage.skill_id.to_string(),
        },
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
    use neha_protocol::{DespawnRecord, HealthRecord, PartyMember, PartyRecord, SpawnRecord};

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
        // The stranger's hit is not counted but still shows the dummy is being fought.
        let observed: Vec<(u64, bool)> = hits
            .iter()
            .map(|hit| (hit.timestamp_ms, hit.boss.is_some()))
            .collect();
        assert_eq!(observed, [(10, true), (11, true), (14, true)]);
    }

    #[test]
    fn heal_on_a_player_adds_nothing_and_is_reported_apart() {
        let (mut feed, events) = feed();
        feed.apply(party_of_three());
        let (_, CombatRecord::Damage(heal)) = hit(12, 301, 302, 700) else {
            unreachable!()
        };
        feed.apply([
            roster(&["Neha", "Kael", "Mira"]),
            hit(10, 301, 300, 4_000),
            hit(11, 302, 302, 1_500),
            (
                12,
                CombatRecord::Damage(DamageRecord {
                    over_time: true,
                    ..heal
                }),
            ),
            hit(13, 777, 300, 900),
            // A barrier tick names the monster it held off with the caster's skill.
            skill_hit(5_076, 18_010_000),
            hit(14, 300, 5_076, 100),
        ]);

        let messages: Vec<FeedMessage> = events
            .0
            .try_iter()
            .filter(|message| !matches!(message, FeedMessage::LocalPlayer(_)))
            .collect();
        let [FeedMessage::Hits(hits), FeedMessage::HealsLeftOut(healed)] = messages.as_slice()
        else {
            panic!("unexpected messages: {messages:?}");
        };
        let counted: Vec<(u64, u64)> = hits
            .iter()
            .filter_map(|hit| hit.event.as_ref())
            .map(|event| (event.source.id, event.target_id))
            .collect();
        assert_eq!(counted, [(300, 5_076)]);
        assert_eq!(*healed, 4_000 + 1_500 + 700);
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
        for npc_code in [SCARECROW_CODE, WIRE_SCARECROW_CODE] {
            let (mut feed, events) = feed_counting_everyone();
            feed.apply([spawn(500, npc_code, false), hit(10, 300, 500, 100)]);
            let bosses = events.bosses();
            let [(Some(dummy), true)] = bosses.as_slice() else {
                panic!("npc {npc_code} is not a named target: {bosses:?}");
            };
            assert!(dummy.dummy, "npc {npc_code}");
            assert_eq!(dummy.name, "Training Scarecrow");
            assert_eq!(dummy.npc_code, npc_code);
        }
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

        assert_eq!(
            classes(events.next_events().unwrap()),
            [
                (None, "Unknown".to_owned()),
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
            assert_eq!(
                events.next_events().unwrap()[0].source.class_id,
                class_id,
                "skill {raw_skill_id}"
            );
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
}
