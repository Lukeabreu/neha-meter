//! What a fight did to the players and what they did besides damage: the hits enemies
//! landed on them, the share of those hits barriers took, their heals by skill, the timed
//! effects on them and on the boss, and the hits that came before each death.

use std::collections::{HashMap, HashSet, VecDeque};

use neha_core::Skill;
use neha_protocol::BuffChange;
use serde::Serialize;

// How far back the hits before a death are kept, and how many of them.
const RECAP_WINDOW_MS: u64 = 10_000;
const RECAP_MAX_HITS: usize = 20;
// Open effects whose time ran out with no end frame are closed this often.
const SWEEP_INTERVAL_MS: u64 = 5_000;

/// A hit an enemy landed on a player, or one the player avoided.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Taken {
    pub timestamp_ms: u64,
    pub target: u64,
    /// The enemy's name, or `#<actor id>` when the meter does not know it.
    pub source: String,
    pub skill: Skill,
    /// Everything the hit dealt, the share a barrier took included.
    pub damage: u64,
    pub over_time: bool,
    pub evaded: bool,
    /// The player parried or blocked it.
    pub parried: bool,
}

/// The share of an enemy's hit that a barrier on the player took.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Absorbed {
    pub timestamp_ms: u64,
    pub target: u64,
    /// The barrier's skill.
    pub skill: Skill,
    pub amount: u64,
}

/// A heal a counted player gave a player.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mend {
    pub healer: u64,
    pub target: u64,
    pub skill: Skill,
    pub amount: u64,
    pub critical: bool,
    pub over_time: bool,
}

/// A timed effect put on an actor, or one already on it that was renewed or extended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffectChange {
    pub timestamp_ms: u64,
    pub target: u64,
    /// The effect's slot on the target: one per stack.
    pub slot: u32,
    pub id: u32,
    /// Who put it there: a player, the summoner of a summon, or a monster.
    pub by: Option<String>,
    /// `u64::MAX` for an effect without a time limit.
    pub duration_ms: u64,
    pub change: BuffChange,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TakenSkill {
    pub source: String,
    pub skill: Skill,
    pub damage: u64,
    /// Hits that landed, ticks included.
    pub hits: u64,
    pub dot_hits: u64,
    pub evaded_hits: u64,
    pub max_hit: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EnemySkill {
    pub source: String,
    pub skill: Skill,
    pub damage: u64,
    pub hits: u64,
    pub dot_hits: u64,
    pub evaded_hits: u64,
    pub max_hit: u64,
    /// Players it landed on or was avoided by.
    pub targets: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ShieldSkill {
    pub skill: Skill,
    pub absorbed: u64,
    pub hits: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HealSkill {
    pub skill: Skill,
    pub healing: u64,
    pub hits: u64,
    pub critical_hits: u64,
    pub dot_hits: u64,
    pub max_heal: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EffectUptime {
    pub id: u32,
    pub name: Option<String>,
    /// `buff` or `debuff`, as the effect table files it; `None` when it does not list it.
    pub kind: Option<String>,
    pub icon: Option<String>,
    pub by: Option<String>,
    /// Time inside the fight with at least one stack of it on.
    pub uptime_ms: u64,
    /// Stacks that were on during the fight, counted once each however often renewed.
    pub applied: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RecapHit {
    /// How long before the death it landed.
    pub before_ms: u64,
    pub source: String,
    pub skill: Skill,
    pub damage: u64,
    /// The share of `damage` a barrier took.
    pub absorbed: u64,
    pub over_time: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DeathView {
    pub id: u64,
    /// On the clock of the fight's `duration_ms`.
    pub at_ms: u64,
    /// The source and skill of the last hit before it.
    pub killer: Option<String>,
    pub skill: Option<Skill>,
    /// The hits of the last seconds before it, oldest first.
    pub recap: Vec<RecapHit>,
}

/// What the fight did to one player and what the player healed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct PlayerLedger {
    /// Damage enemies dealt to the player, the share barriers took included.
    pub damage_taken: u64,
    /// Hits that landed, ticks included.
    pub hits_taken: u64,
    pub evaded_hits_taken: u64,
    pub parried_hits_taken: u64,
    /// The share of `damage_taken` barriers took: health lost is the difference.
    pub absorbed_damage: u64,
    pub healing_received: u64,
    pub taken_skills: Vec<TakenSkill>,
    pub shields: Vec<ShieldSkill>,
    pub heal_skills: Vec<HealSkill>,
    pub effects: Vec<EffectUptime>,
}

/// The ledger of a fight as the windows get it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LedgerView {
    pub players: HashMap<u64, PlayerLedger>,
    pub enemy_skills: Vec<EnemySkill>,
    pub boss_effects: Vec<EffectUptime>,
    pub deaths: Vec<DeathView>,
}

#[derive(Debug, Clone, Default)]
struct Tally {
    damage: u64,
    hits: u64,
    dot_hits: u64,
    evaded_hits: u64,
    critical_hits: u64,
    max: u64,
}

impl Tally {
    fn add(&mut self, amount: u64, over_time: bool, evaded: bool, critical: bool) {
        if evaded {
            self.evaded_hits += 1;
            return;
        }
        self.damage = self.damage.saturating_add(amount);
        self.hits += 1;
        self.dot_hits += u64::from(over_time);
        self.critical_hits += u64::from(critical);
        self.max = self.max.max(amount);
    }
}

#[derive(Debug, Clone, Default)]
struct Received {
    parried_hits: u64,
    absorbed: u64,
    healing: u64,
    // By source and skill id, with the skill as first seen.
    taken: HashMap<(String, u32), (Skill, Tally)>,
    shields: HashMap<u32, (Skill, Tally)>,
}

#[derive(Debug, Clone)]
struct Slot {
    id: u32,
    by: Option<String>,
    from_ms: u64,
    // `None` for an effect without a time limit.
    until_ms: Option<u64>,
}

#[derive(Debug, Clone)]
struct Span {
    target: u64,
    id: u32,
    by: Option<String>,
    from_ms: u64,
    to_ms: u64,
}

#[derive(Debug, Clone)]
struct RecapEntry {
    timestamp_ms: u64,
    source: String,
    skill: Skill,
    damage: u64,
    absorbed: u64,
    over_time: bool,
}

#[derive(Debug, Default)]
pub struct Ledger {
    received: HashMap<u64, Received>,
    // By enemy and skill id, with the players it reached.
    enemy: HashMap<(String, u32), (Skill, Tally, HashSet<u64>)>,
    heals: HashMap<(u64, u32), (Skill, Tally)>,
    deaths: Vec<(u64, u64, Vec<RecapEntry>)>,
    // Effects that ended, kept only while a fight may still count them.
    spans: Vec<Span>,
    // These outlive a fight: an effect put on before the pull counts from the pull, and
    // the hits before a death may come before the fight's first hit.
    slots: HashMap<(u64, u32), Slot>,
    swept_ms: u64,
    recap: HashMap<u64, VecDeque<RecapEntry>>,
    // A barrier's share comes in its own frame, in the same instant as the hit.
    pending_absorbed: HashMap<u64, (u64, u64)>,
}

impl Ledger {
    /// Starts a new fight; what is on the players and the last hits on them stay.
    pub fn clear(&mut self) {
        self.received.clear();
        self.enemy.clear();
        self.heals.clear();
        self.deaths.clear();
        self.spans.clear();
    }

    /// Notes a hit an enemy dealt; `counted` when the fight under way counts it.
    pub fn taken(&mut self, taken: &Taken, counted: bool) {
        if !taken.evaded {
            self.remember(taken);
        }
        if !counted {
            return;
        }
        let received = self.received.entry(taken.target).or_default();
        received.parried_hits += u64::from(taken.parried && !taken.evaded);
        received
            .taken
            .entry((taken.source.clone(), taken.skill.id))
            .or_insert_with(|| (taken.skill.clone(), Tally::default()))
            .1
            .add(taken.damage, taken.over_time, taken.evaded, false);
        let (_, tally, targets) = self
            .enemy
            .entry((taken.source.clone(), taken.skill.id))
            .or_insert_with(|| (taken.skill.clone(), Tally::default(), HashSet::new()));
        tally.add(taken.damage, taken.over_time, taken.evaded, false);
        targets.insert(taken.target);
    }

    fn remember(&mut self, taken: &Taken) {
        let absorbed = match self.pending_absorbed.remove(&taken.target) {
            Some((at, amount)) if at == taken.timestamp_ms => amount,
            _ => 0,
        };
        let hits = self.recap.entry(taken.target).or_default();
        hits.push_back(RecapEntry {
            timestamp_ms: taken.timestamp_ms,
            source: taken.source.clone(),
            skill: taken.skill.clone(),
            damage: taken.damage,
            absorbed,
            over_time: taken.over_time,
        });
        while hits.len() > RECAP_MAX_HITS
            || hits.front().is_some_and(|hit| {
                taken.timestamp_ms.saturating_sub(hit.timestamp_ms) > RECAP_WINDOW_MS
            })
        {
            hits.pop_front();
        }
    }

    pub fn absorbed(&mut self, absorbed: &Absorbed, counted: bool) {
        let last = self
            .recap
            .get_mut(&absorbed.target)
            .and_then(VecDeque::back_mut)
            .filter(|hit| hit.timestamp_ms == absorbed.timestamp_ms);
        match last {
            Some(hit) => hit.absorbed = hit.absorbed.saturating_add(absorbed.amount),
            None => {
                let pending = self
                    .pending_absorbed
                    .entry(absorbed.target)
                    .or_insert((absorbed.timestamp_ms, 0));
                if pending.0 != absorbed.timestamp_ms {
                    *pending = (absorbed.timestamp_ms, 0);
                }
                pending.1 = pending.1.saturating_add(absorbed.amount);
            }
        }
        if !counted {
            return;
        }
        let received = self.received.entry(absorbed.target).or_default();
        received.absorbed = received.absorbed.saturating_add(absorbed.amount);
        received
            .shields
            .entry(absorbed.skill.id)
            .or_insert_with(|| (absorbed.skill.clone(), Tally::default()))
            .1
            .add(absorbed.amount, false, false, false);
    }

    /// Counts a heal the fight under way counted.
    pub fn heal(&mut self, mend: &Mend) {
        self.heals
            .entry((mend.healer, mend.skill.id))
            .or_insert_with(|| (mend.skill.clone(), Tally::default()))
            .1
            .add(mend.amount, mend.over_time, false, mend.critical);
        let received = self.received.entry(mend.target).or_default();
        received.healing = received.healing.saturating_add(mend.amount);
    }

    /// Notes a death the fight counts, with the hits that came before it.
    pub fn death(&mut self, id: u64, timestamp_ms: u64) {
        let recap = self
            .recap
            .remove(&id)
            .unwrap_or_default()
            .into_iter()
            .filter(|hit| {
                hit.timestamp_ms <= timestamp_ms
                    && timestamp_ms - hit.timestamp_ms <= RECAP_WINDOW_MS
            })
            .collect();
        self.deaths.push((id, timestamp_ms, recap));
    }

    /// Notes an effect put on, renewed or extended. `keep` tells whether an effect that
    /// ends from `from_ms` on can still count in a fight.
    pub fn effect(&mut self, change: &EffectChange, keep: impl Fn(u64) -> bool) {
        let at = change.timestamp_ms;
        if at.saturating_sub(self.swept_ms) >= SWEEP_INTERVAL_MS {
            self.sweep(at, &keep);
        }
        let key = (change.target, change.slot);
        let current = self
            .slots
            .get(&key)
            .filter(|slot| slot.id == change.id && slot.until_ms.is_none_or(|until| until >= at))
            .cloned();
        let from_ms = match (change.change, &current) {
            (BuffChange::Applied, _) | (_, None) => at,
            (_, Some(slot)) => slot.from_ms,
        };
        let until_ms = match change.change {
            _ if change.duration_ms == u64::MAX => None,
            BuffChange::Extended => Some(from_ms.saturating_add(change.duration_ms)),
            BuffChange::Applied | BuffChange::Renewed => {
                Some(at.saturating_add(change.duration_ms))
            }
        };
        let replaced = if from_ms == at {
            self.slots.remove(&key)
        } else {
            None
        };
        if let Some(slot) = replaced {
            self.close(change.target, slot, at, &keep);
        }
        let by = current
            .and_then(|slot| slot.by)
            .or_else(|| change.by.clone());
        self.slots.insert(
            key,
            Slot {
                id: change.id,
                by,
                from_ms,
                until_ms,
            },
        );
    }

    pub fn effect_end(
        &mut self,
        target: u64,
        slot: u32,
        timestamp_ms: u64,
        keep: impl Fn(u64) -> bool,
    ) {
        if let Some(open) = self.slots.remove(&(target, slot)) {
            self.close(target, open, timestamp_ms, &keep);
        }
    }

    /// Ends every effect: the actors they were on are gone with the map.
    pub fn end_effects(&mut self, timestamp_ms: u64, keep: impl Fn(u64) -> bool) {
        for ((target, _), slot) in std::mem::take(&mut self.slots) {
            self.close(target, slot, timestamp_ms, &keep);
        }
    }

    fn sweep(&mut self, now_ms: u64, keep: &impl Fn(u64) -> bool) {
        self.swept_ms = now_ms;
        let expired: Vec<(u64, u32)> = self
            .slots
            .iter()
            .filter(|(_, slot)| slot.until_ms.is_some_and(|until| until < now_ms))
            .map(|(key, _)| *key)
            .collect();
        for key in expired {
            if let Some(slot) = self.slots.remove(&key) {
                self.close(key.0, slot, now_ms, keep);
            }
        }
    }

    fn close(&mut self, target: u64, slot: Slot, at_ms: u64, keep: &impl Fn(u64) -> bool) {
        let to_ms = slot.until_ms.map_or(at_ms, |until| until.min(at_ms));
        if to_ms > slot.from_ms && keep(slot.from_ms) {
            self.spans.push(Span {
                target,
                id: slot.id,
                by: slot.by,
                from_ms: slot.from_ms,
                to_ms,
            });
        }
    }

    /// The ledger of the fight that runs from `start_ms` for `duration_ms`. `boss` is the
    /// actor whose effects go to `boss_effects`.
    pub fn view(&self, start_ms: Option<u64>, duration_ms: u64, boss: Option<u64>) -> LedgerView {
        let mut players: HashMap<u64, PlayerLedger> = HashMap::new();
        for (id, received) in &self.received {
            let player = players.entry(*id).or_default();
            player.parried_hits_taken = received.parried_hits;
            player.absorbed_damage = received.absorbed;
            player.healing_received = received.healing;
            player.taken_skills = received
                .taken
                .iter()
                .map(|((source, _), (skill, tally))| TakenSkill {
                    source: source.clone(),
                    skill: skill.clone(),
                    damage: tally.damage,
                    hits: tally.hits,
                    dot_hits: tally.dot_hits,
                    evaded_hits: tally.evaded_hits,
                    max_hit: tally.max,
                })
                .collect();
            player
                .taken_skills
                .sort_by_key(|row| (std::cmp::Reverse(row.damage), row.skill.id));
            player.damage_taken = player.taken_skills.iter().map(|row| row.damage).sum();
            player.hits_taken = player.taken_skills.iter().map(|row| row.hits).sum();
            player.evaded_hits_taken = player.taken_skills.iter().map(|row| row.evaded_hits).sum();
            player.shields = received
                .shields
                .values()
                .map(|(skill, tally)| ShieldSkill {
                    skill: skill.clone(),
                    absorbed: tally.damage,
                    hits: tally.hits,
                })
                .collect();
            player
                .shields
                .sort_by_key(|row| (std::cmp::Reverse(row.absorbed), row.skill.id));
        }
        for ((healer, _), (skill, tally)) in &self.heals {
            players
                .entry(*healer)
                .or_default()
                .heal_skills
                .push(HealSkill {
                    skill: skill.clone(),
                    healing: tally.damage,
                    hits: tally.hits,
                    critical_hits: tally.critical_hits,
                    dot_hits: tally.dot_hits,
                    max_heal: tally.max,
                });
        }
        for player in players.values_mut() {
            player
                .heal_skills
                .sort_by_key(|row| (std::cmp::Reverse(row.healing), row.skill.id));
        }
        let mut enemy_skills: Vec<EnemySkill> = self
            .enemy
            .iter()
            .map(|((source, _), (skill, tally, targets))| EnemySkill {
                source: source.clone(),
                skill: skill.clone(),
                damage: tally.damage,
                hits: tally.hits,
                dot_hits: tally.dot_hits,
                evaded_hits: tally.evaded_hits,
                max_hit: tally.max,
                targets: u32::try_from(targets.len()).unwrap_or(u32::MAX),
            })
            .collect();
        enemy_skills.sort_by_key(|row| {
            (
                std::cmp::Reverse(row.damage),
                row.source.clone(),
                row.skill.id,
            )
        });
        let mut boss_effects = Vec::new();
        if let Some(start_ms) = start_ms {
            let end_ms = start_ms.saturating_add(duration_ms);
            for (target, effects) in self.uptimes(start_ms, end_ms) {
                if Some(target) == boss {
                    boss_effects = effects;
                } else {
                    players.entry(target).or_default().effects = effects;
                }
            }
        }
        let deaths = self
            .deaths
            .iter()
            .map(|(id, at, recap)| {
                let last = recap.last();
                DeathView {
                    id: *id,
                    at_ms: at.saturating_sub(start_ms.unwrap_or(*at)),
                    killer: last.map(|hit| hit.source.clone()),
                    skill: last.map(|hit| hit.skill.clone()),
                    recap: recap
                        .iter()
                        .map(|hit| RecapHit {
                            before_ms: at.saturating_sub(hit.timestamp_ms),
                            source: hit.source.clone(),
                            skill: hit.skill.clone(),
                            damage: hit.damage,
                            absorbed: hit.absorbed,
                            over_time: hit.over_time,
                        })
                        .collect(),
                }
            })
            .collect();
        LedgerView {
            players,
            enemy_skills,
            boss_effects,
            deaths,
        }
    }

    fn uptimes(&self, start_ms: u64, end_ms: u64) -> HashMap<u64, Vec<EffectUptime>> {
        type Key<'a> = (u64, u32, Option<&'a str>);
        let mut periods: HashMap<Key<'_>, Vec<(u64, u64)>> = HashMap::new();
        let open = self.slots.iter().map(|((target, _), slot)| {
            let to_ms = slot.until_ms.map_or(end_ms, |until| until.min(end_ms));
            (*target, slot.id, slot.by.as_deref(), slot.from_ms, to_ms)
        });
        let closed = self.spans.iter().map(|span| {
            (
                span.target,
                span.id,
                span.by.as_deref(),
                span.from_ms,
                span.to_ms,
            )
        });
        for (target, id, by, from_ms, to_ms) in open.chain(closed) {
            let (from_ms, to_ms) = (from_ms.max(start_ms), to_ms.min(end_ms));
            if to_ms > from_ms {
                periods
                    .entry((target, id, by))
                    .or_default()
                    .push((from_ms, to_ms));
            }
        }
        let mut uptimes: HashMap<u64, Vec<EffectUptime>> = HashMap::new();
        for ((target, id, by), mut spans) in periods {
            let applied = u32::try_from(spans.len()).unwrap_or(u32::MAX);
            spans.sort_unstable();
            let mut uptime_ms = 0;
            let mut covered_to = 0;
            for (from_ms, to_ms) in spans {
                let from_ms = from_ms.max(covered_to);
                if to_ms > from_ms {
                    uptime_ms += to_ms - from_ms;
                    covered_to = to_ms;
                }
            }
            let listed = neha_catalog::buff(id);
            uptimes.entry(target).or_default().push(EffectUptime {
                id,
                name: listed.and_then(|buff| buff.name).map(str::to_owned),
                kind: listed.and_then(|buff| buff.kind).and_then(effect_kind),
                icon: listed.and_then(|buff| buff.icon).map(str::to_owned),
                by: by.map(str::to_owned),
                uptime_ms,
                applied,
            });
        }
        for effects in uptimes.values_mut() {
            effects.sort_by_key(|row| (std::cmp::Reverse(row.uptime_ms), row.id, row.by.clone()));
        }
        uptimes
    }
}

fn effect_kind(kind: &str) -> Option<String> {
    match kind {
        "Buff" => Some("buff".to_owned()),
        "DeBuff" => Some("debuff".to_owned()),
        _ => None,
    }
}

/// Whether an effect is worth tracking: passives of a character or an item are on for
/// good and only fill the lists.
pub fn shown_effect(id: u32) -> bool {
    neha_catalog::buff(id).is_none_or(|buff| {
        buff.visible != Some(false) && !matches!(buff.kind, Some("Passive" | "ItemPassive"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEEP: fn(u64) -> bool = |_| true;

    fn skill(id: u32, name: &str) -> Skill {
        Skill {
            id,
            name: name.to_owned(),
        }
    }

    fn taken(timestamp_ms: u64, target: u64, damage: u64) -> Taken {
        Taken {
            timestamp_ms,
            target,
            source: "Divine Auldor".to_owned(),
            skill: skill(1_600_930, "Wing Smite"),
            damage,
            over_time: false,
            evaded: false,
            parried: false,
        }
    }

    fn effect(timestamp_ms: u64, slot: u32, duration_ms: u64, change: BuffChange) -> EffectChange {
        EffectChange {
            timestamp_ms,
            target: 7,
            slot,
            id: 181_900_411,
            by: Some("dexpanthenol".to_owned()),
            duration_ms,
            change,
        }
    }

    #[test]
    fn hits_taken_add_up_by_player_and_by_enemy_skill() {
        let mut ledger = Ledger::default();
        ledger.taken(&taken(1_000, 7, 4_449), true);
        ledger.taken(&taken(2_000, 7, 12_814), true);
        ledger.taken(&taken(2_000, 8, 3_000), true);
        ledger.taken(
            &Taken {
                evaded: true,
                damage: 0,
                ..taken(3_000, 8, 0)
            },
            true,
        );
        ledger.taken(
            &Taken {
                parried: true,
                over_time: true,
                ..taken(3_500, 8, 100)
            },
            true,
        );
        ledger.taken(&taken(4_000, 7, 999), false);

        let view = ledger.view(Some(0), 10_000, None);
        let first = &view.players[&7];
        assert_eq!(
            (
                first.damage_taken,
                first.hits_taken,
                first.evaded_hits_taken
            ),
            (17_263, 2, 0)
        );
        assert_eq!(first.taken_skills[0].max_hit, 12_814);
        let second = &view.players[&8];
        assert_eq!(
            (
                second.damage_taken,
                second.hits_taken,
                second.evaded_hits_taken,
                second.parried_hits_taken
            ),
            (3_100, 2, 1, 1)
        );
        assert_eq!(second.taken_skills[0].dot_hits, 1);
        assert_eq!(
            view.enemy_skills,
            [EnemySkill {
                source: "Divine Auldor".to_owned(),
                skill: skill(1_600_930, "Wing Smite"),
                damage: 20_363,
                hits: 4,
                dot_hits: 1,
                evaded_hits: 1,
                max_hit: 12_814,
                targets: 2,
            }]
        );
    }

    #[test]
    fn a_barrier_share_counts_by_shield_and_joins_its_hit_in_the_recap() {
        let mut ledger = Ledger::default();
        let shield = Absorbed {
            timestamp_ms: 5_000,
            target: 7,
            skill: skill(17_770_001, "Prayer of Concentration"),
            amount: 2_502,
        };
        // The barrier's frame comes ahead of the hit it took a share of.
        ledger.absorbed(&shield, true);
        ledger.taken(&taken(5_000, 7, 4_449), true);
        ledger.absorbed(
            &Absorbed {
                amount: 100,
                ..shield.clone()
            },
            true,
        );
        ledger.death(7, 5_500);

        let view = ledger.view(Some(1_000), 10_000, None);
        let player = &view.players[&7];
        assert_eq!(player.absorbed_damage, 2_602);
        assert_eq!(
            player.shields,
            [ShieldSkill {
                skill: skill(17_770_001, "Prayer of Concentration"),
                absorbed: 2_602,
                hits: 2,
            }]
        );
        assert_eq!(view.deaths[0].recap[0].absorbed, 2_602);
    }

    #[test]
    fn a_death_keeps_the_last_hits_and_names_the_killer() {
        let mut ledger = Ledger::default();
        ledger.taken(&taken(1_000, 7, 1), false);
        ledger.taken(&taken(50_000, 7, 4_449), false);
        ledger.taken(
            &Taken {
                source: "#29791".to_owned(),
                skill: skill(1_600_990, "Wind Veil"),
                ..taken(52_000, 7, 2_700)
            },
            false,
        );
        ledger.taken(&taken(52_000, 8, 9_999), false);
        ledger.death(7, 52_050);

        let view = ledger.view(Some(40_000), 20_000, None);
        let death = &view.deaths[0];
        assert_eq!((death.id, death.at_ms), (7, 12_050));
        assert_eq!(death.killer.as_deref(), Some("#29791"));
        assert_eq!(death.skill, Some(skill(1_600_990, "Wind Veil")));
        assert_eq!(
            death
                .recap
                .iter()
                .map(|hit| (hit.before_ms, hit.damage))
                .collect::<Vec<_>>(),
            [(2_050, 4_449), (50, 2_700)]
        );
    }

    #[test]
    fn heals_add_up_by_healer_skill_and_by_who_got_them() {
        let mut ledger = Ledger::default();
        let mend = Mend {
            healer: 3,
            target: 7,
            skill: skill(17_090_230, "Healing Light"),
            amount: 530,
            critical: false,
            over_time: true,
        };
        ledger.heal(&mend);
        ledger.heal(&Mend {
            amount: 1_518,
            critical: true,
            over_time: false,
            target: 3,
            ..mend.clone()
        });

        let view = ledger.view(Some(0), 1_000, None);
        assert_eq!(
            view.players[&3].heal_skills,
            [HealSkill {
                skill: skill(17_090_230, "Healing Light"),
                healing: 2_048,
                hits: 2,
                critical_hits: 1,
                dot_hits: 1,
                max_heal: 1_518,
            }]
        );
        assert_eq!(view.players[&7].healing_received, 530);
        assert_eq!(view.players[&3].healing_received, 1_518);
    }

    #[test]
    fn uptime_merges_stacks_and_clips_to_the_fight() {
        let mut ledger = Ledger::default();
        // On before the pull, renewed, then run out on its own.
        ledger.effect(&effect(0, 1, 2_400, BuffChange::Applied), KEEP);
        ledger.effect(&effect(2_000, 1, 2_400, BuffChange::Renewed), KEEP);
        // A second stack overlapping the first, taken off by an end frame.
        ledger.effect(&effect(3_000, 2, 10_000, BuffChange::Applied), KEEP);
        ledger.effect_end(7, 2, 6_000, KEEP);
        // Later, extended from its start.
        ledger.effect(&effect(8_000, 3, 1_000, BuffChange::Applied), KEEP);
        ledger.effect(&effect(8_500, 3, 1_500, BuffChange::Extended), KEEP);

        let view = ledger.view(Some(1_000), 9_000, None);
        let effects = &view.players[&7].effects;
        assert_eq!(effects.len(), 1);
        // 1 000 to 6 000 from the first two stacks, 8 000 to 9 500 from the third.
        assert_eq!((effects[0].uptime_ms, effects[0].applied), (6_500, 3));
        assert_eq!(effects[0].name.as_deref(), Some("Undefeated Mantra"));
        assert_eq!(effects[0].kind.as_deref(), Some("buff"));
        assert_eq!(effects[0].by.as_deref(), Some("dexpanthenol"));
    }

    #[test]
    fn effects_on_the_boss_go_apart_and_unlimited_ones_last_to_the_end() {
        let mut ledger = Ledger::default();
        ledger.effect(
            &EffectChange {
                target: 99,
                ..effect(500, 1, u64::MAX, BuffChange::Applied)
            },
            KEEP,
        );
        let view = ledger.view(Some(1_000), 4_000, Some(99));
        assert_eq!(view.boss_effects[0].uptime_ms, 4_000);
        assert!(view.players.is_empty());

        ledger.end_effects(3_000, KEEP);
        let view = ledger.view(Some(1_000), 4_000, Some(99));
        assert_eq!(view.boss_effects[0].uptime_ms, 2_000);
    }

    #[test]
    fn spans_a_fight_cannot_count_are_not_kept() {
        let mut ledger = Ledger::default();
        ledger.effect(&effect(0, 1, 1_000, BuffChange::Applied), KEEP);
        ledger.effect_end(7, 1, 500, |_| false);
        assert!(ledger.spans.is_empty());
        // A slot whose time ran out goes at the next sweep.
        ledger.effect(&effect(1_000, 2, 1_000, BuffChange::Applied), KEEP);
        ledger.effect(&effect(9_000, 3, 1_000, BuffChange::Applied), |_| false);
        assert_eq!(ledger.slots.len(), 1);
    }

    #[test]
    fn a_new_fight_keeps_what_is_on_and_drops_the_tallies() {
        let mut ledger = Ledger::default();
        ledger.effect(&effect(0, 1, 60_000, BuffChange::Applied), KEEP);
        ledger.taken(&taken(1_000, 7, 10), true);
        ledger.clear();
        let view = ledger.view(Some(2_000), 1_000, None);
        assert_eq!(view.players[&7].damage_taken, 0);
        assert_eq!(view.players[&7].effects[0].uptime_ms, 1_000);
    }
}
