//! Turns decoded protocol records into meter events, naming actors from the identity
//! frames seen so far.

use std::{collections::HashMap, sync::mpsc};

use neha_core::{CombatEvent, HitPosition, Player, Skill, TargetKind};
use neha_protocol::{CombatRecord, DamageRecord, HitSide, IdentityRecord};

const UNKNOWN_CLASS: &str = "Unknown";

#[derive(Debug, Clone, PartialEq, Eq)]
struct Actor {
    name: String,
    job: Option<u8>,
    local: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FeedMessage {
    LocalPlayer(String),
    Events(Vec<CombatEvent>),
}

pub struct CombatFeed {
    actors: HashMap<u32, Actor>,
    sink: Option<mpsc::Sender<FeedMessage>>,
}

impl CombatFeed {
    pub fn new(sink: mpsc::Sender<FeedMessage>) -> Self {
        Self {
            actors: HashMap::new(),
            sink: Some(sink),
        }
    }

    pub fn apply(&mut self, records: impl IntoIterator<Item = (u64, CombatRecord)>) {
        let mut events = Vec::new();
        for (timestamp_ms, record) in records {
            match record {
                CombatRecord::Identity(identity) => self.identify(identity),
                CombatRecord::Damage(damage) => {
                    let event = self.damage_event(timestamp_ms, &damage);
                    log::debug!(
                        "combat: damage actor={} target={} skill={} raw_skill={} damage={} crit={} side={:?} dot={} extra_hits={} extra_hit_damage={} counted={}",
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
                        event.is_some()
                    );
                    events.extend(event);
                }
            }
        }
        if !events.is_empty() {
            self.send(FeedMessage::Events(events));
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
                self.send(FeedMessage::LocalPlayer(actor.name.clone()));
            }
            self.actors.insert(identity.actor_id, actor);
        }
    }

    fn damage_event(&self, timestamp_ms: u64, damage: &DamageRecord) -> Option<CombatEvent> {
        let source = match self.actors.get(&damage.actor_id) {
            Some(actor) => player(damage.actor_id, actor),
            // An unnamed actor hitting a known player is a monster. Against any other
            // target it may be a player whose identity frame has not arrived yet.
            None if self.actors.contains_key(&damage.target_id) => return None,
            None => Player {
                id: u64::from(damage.actor_id),
                name: format!("#{}", damage.actor_id),
                class_id: None,
                class_name: UNKNOWN_CLASS.to_owned(),
            },
        };
        Some(CombatEvent {
            timestamp_ms,
            source,
            skill: skill(damage),
            target_id: u64::from(damage.target_id),
            target_kind: TargetKind::Normal,
            damage: u64::from(damage.damage),
            critical: damage.critical,
            position: damage.side.map(|side| match side {
                HitSide::Back => HitPosition::Back,
                HitSide::Front => HitPosition::Front,
            }),
        })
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

fn player(actor_id: u32, actor: &Actor) -> Player {
    let class = actor.job.and_then(class_of_job);
    Player {
        id: u64::from(actor_id),
        name: actor.name.clone(),
        class_id: class.map(|(id, _)| id),
        class_name: class.map_or(UNKNOWN_CLASS, |(_, name)| name).to_owned(),
    }
}

// Each class owns four consecutive job values; the ids are the frontend's class table.
fn class_of_job(job: u8) -> Option<(u32, &'static str)> {
    Some(match job {
        5..=8 => (11, "Gladiator"),
        9..=12 => (12, "Templar"),
        13..=16 => (14, "Ranger"),
        17..=20 => (13, "Assassin"),
        21..=24 => (16, "Elementalist"),
        25..=28 => (15, "Sorcerer"),
        29..=32 => (17, "Cleric"),
        33..=36 => (18, "Chanter"),
        45..=48 => (19, "Fighter"),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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
            }),
        )
    }

    struct Received(mpsc::Receiver<FeedMessage>);

    impl Received {
        fn next_events(&self) -> Option<Vec<CombatEvent>> {
            self.0.try_iter().find_map(|message| match message {
                FeedMessage::Events(events) => Some(events),
                FeedMessage::LocalPlayer(_) => None,
            })
        }
    }

    fn feed() -> (CombatFeed, Received) {
        let (sink, messages) = mpsc::channel();
        (CombatFeed::new(sink), Received(messages))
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
    fn skill_is_named_from_the_raw_id_and_falls_back_to_the_number() {
        let (mut feed, events) = feed();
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
        let (mut feed, events) = feed();
        feed.apply([
            identity(300, "Neha", 26, true),
            hit(10, 777, 300, 500),
            hit(11, 778, 9_001, 800),
        ]);

        let batch = events.next_events().unwrap();
        assert_eq!(batch.len(), 1);
        assert_eq!(batch[0].source.id, 778);
        assert_eq!(batch[0].source.name, "#778");
        assert_eq!(batch[0].source.class_id, None);
    }

    #[test]
    fn identity_that_arrives_late_names_the_following_hits() {
        let (mut feed, events) = feed();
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
