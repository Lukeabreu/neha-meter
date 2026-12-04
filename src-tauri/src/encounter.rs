//! Splits the stream of hits into encounters: one is over after a quiet spell, and the
//! next hit starts a fresh one.

use std::time::Duration;

use neha_core::{CombatEvent, EncounterOrigin, EncounterSnapshot, Meter};

// Boss mechanics can stop all damage for longer than 30 s, so the window is generous.
pub const IDLE: Duration = Duration::from_secs(60);

pub struct Encounter {
    meter: Meter,
    last_hit_ms: Option<u64>,
    ended: bool,
}

impl Encounter {
    pub fn new(origin: EncounterOrigin) -> Self {
        Self {
            meter: Meter::new(origin),
            last_hit_ms: None,
            ended: false,
        }
    }

    /// Notes when a hit happened, whether or not it ends up counted. Returns true when
    /// the hit belongs to a new encounter, in which case the previous one was cleared.
    pub fn observe(&mut self, timestamp_ms: u64) -> bool {
        let quiet = self
            .last_hit_ms
            .is_some_and(|last| u128::from(timestamp_ms.saturating_sub(last)) >= IDLE.as_millis());
        self.last_hit_ms = Some(
            self.last_hit_ms
                .map_or(timestamp_ms, |last| last.max(timestamp_ms)),
        );
        let stale = (self.ended || quiet) && self.has_hits();
        if stale {
            self.reset();
        }
        stale
    }

    pub fn apply(&mut self, event: CombatEvent) {
        self.meter.apply(event);
    }

    /// Closes the running encounter. Returns false when there was nothing left to close.
    pub fn end(&mut self) -> bool {
        let closing = !self.ended && self.has_hits();
        self.ended |= closing;
        closing
    }

    pub fn reset(&mut self) {
        self.meter.reset();
        self.ended = false;
    }

    pub fn ended(&self) -> bool {
        self.ended
    }

    pub fn snapshot(&self, now_ms: u64) -> EncounterSnapshot {
        // A snapshot taken at time zero stops at the last hit, so a finished encounter
        // keeps its length instead of growing with the clock.
        self.meter.snapshot(if self.ended { 0 } else { now_ms })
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
        }
    }

    fn feed(encounter: &mut Encounter, timestamp_ms: u64, damage: u64) -> bool {
        let fresh = encounter.observe(timestamp_ms);
        encounter.apply(hit(timestamp_ms, damage));
        fresh
    }

    #[test]
    fn hits_closer_than_the_idle_window_share_an_encounter() {
        let mut encounter = Encounter::new(EncounterOrigin::Live);
        assert!(!feed(&mut encounter, 1_000, 100));
        assert!(!feed(&mut encounter, 1_000 + IDLE_MS - 1, 50));

        assert_eq!(encounter.snapshot(NOW_MS).total_damage, 150);
    }

    #[test]
    fn hit_after_the_idle_window_starts_a_new_encounter() {
        let mut encounter = Encounter::new(EncounterOrigin::Replay);
        feed(&mut encounter, 1_000, 100);
        assert!(feed(&mut encounter, 1_000 + IDLE_MS, 7));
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

        assert!(feed(&mut encounter, 2_000, 7));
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
        assert!(
            !encounter.observe(1_000 + 2 * IDLE_MS),
            "a manual reset already cleared the meter"
        );
    }

    #[test]
    fn hits_that_are_seen_but_not_counted_keep_the_encounter_open() {
        let mut encounter = Encounter::new(EncounterOrigin::Live);
        feed(&mut encounter, 1_000, 100);
        assert!(!encounter.observe(1_000 + IDLE_MS - 1));
        assert!(!feed(&mut encounter, 1_000 + 2 * IDLE_MS - 2, 50));

        assert_eq!(encounter.snapshot(NOW_MS).total_damage, 150);
    }
}
