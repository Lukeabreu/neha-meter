//! Turns decoded protocol records into meter events, naming actors from the identity
//! frames seen so far.

use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
};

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

type Class = (u32, &'static str);

pub struct CombatFeed {
    actors: HashMap<u32, Actor>,
    // Identity frames only come with a zone load, so an actor met mid-zone has no job.
    // Damage ticks carry ids outside the class lines, hence the class is remembered.
    skill_classes: HashMap<u32, Class>,
    local: Option<u32>,
    show_others: Arc<AtomicBool>,
    sink: Option<mpsc::Sender<FeedMessage>>,
}

impl CombatFeed {
    pub fn new(sink: mpsc::Sender<FeedMessage>, show_others: Arc<AtomicBool>) -> Self {
        Self {
            actors: HashMap::new(),
            skill_classes: HashMap::new(),
            local: None,
            show_others,
            sink: Some(sink),
        }
    }

    pub fn apply(&mut self, records: impl IntoIterator<Item = (u64, CombatRecord)>) {
        let mut events = Vec::new();
        for (timestamp_ms, record) in records {
            match record {
                CombatRecord::Identity(identity) => self.identify(identity),
                // An identity frame names the same actor and more, so it is never overruled.
                CombatRecord::LocalActor(actor_id) => {
                    if self.local.is_none() {
                        log::info!("combat: local actor={actor_id} from its stats frame");
                        self.local = Some(actor_id);
                    }
                }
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
                self.local = Some(identity.actor_id);
                self.send(FeedMessage::LocalPlayer(actor.name.clone()));
            }
            self.actors.insert(identity.actor_id, actor);
        }
    }

    fn damage_event(&mut self, timestamp_ms: u64, damage: &DamageRecord) -> Option<CombatEvent> {
        // Party membership is not decoded, so nobody but the local player can be told
        // apart from a stranger hitting the same target.
        if self.local.is_some_and(|local| local != damage.actor_id)
            && !self.show_others.load(Ordering::Relaxed)
        {
            return None;
        }
        let actor = self.actors.get(&damage.actor_id);
        // An unnamed actor hitting a known player is a monster. Against any other
        // target it may be a player whose identity frame has not arrived yet.
        if actor.is_none() && self.actors.contains_key(&damage.target_id) {
            return None;
        }
        if let Some(class) = class_of_skill(damage.raw_skill_id) {
            self.skill_classes.insert(damage.actor_id, class);
        }
        let class = actor
            .and_then(|actor| actor.job)
            .and_then(class_of_job)
            .or_else(|| self.skill_classes.get(&damage.actor_id).copied());
        Some(CombatEvent {
            timestamp_ms,
            source: Player {
                id: u64::from(damage.actor_id),
                name: actor.map_or_else(
                    || format!("#{}", damage.actor_id),
                    |actor| actor.name.clone(),
                ),
                class_id: class.map(|(id, _)| id),
                class_name: class.map_or(UNKNOWN_CLASS, |(_, name)| name).to_owned(),
            },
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
        feed_showing_others(false)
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
    fn unidentified_actor_takes_the_class_of_its_skill_line() {
        let (mut feed, events) = feed();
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
        let (mut feed, events) = feed();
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
        let (mut feed, events) = feed();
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
        let (mut feed, events) = feed();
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
        let (mut feed, events) = feed();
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
            let (mut feed, events) = feed();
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
