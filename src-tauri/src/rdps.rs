//! What the effects players cast on each other added to their hits: the part of a hit a
//! buff on the hitter or a debuff on the target raised, credited to whoever cast it.

use std::collections::{HashMap, HashSet};

use neha_catalog::{Basis, DamageEffect};
use neha_core::{CombatEvent, HitEffect, Player, Skill, split_hit};
use serde::Serialize;

/// An effect on the hitter or on the target when a hit landed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Boost {
    pub effect: HitEffect,
    /// Set when another counted player cast it: only then can its share be credited.
    pub caster: Option<Player>,
}

/// One effect between two players, from either side.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BoostRow {
    pub id: u32,
    pub name: Option<String>,
    pub icon: Option<String>,
    /// How its damage value is known: `measured`, `assumed`, `unmeasured`, `none` or `unknown`.
    pub basis: &'static str,
    /// The other player: the hitter on a row given, the caster on a row received.
    pub player: u64,
    pub player_name: String,
    pub damage: u64,
    pub hits: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SkillReceived {
    pub skill: Skill,
    pub damage_received: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct PlayerRdps {
    /// Damage of others' hits credited to this player's effects.
    pub rdps_damage_given: u64,
    /// Damage of this player's hits credited to others' effects.
    pub rdps_damage_received: u64,
    /// Damage of this player's hits that carried another player's effect of no known value.
    pub rdps_unvalued_damage: u64,
    pub rdps_given: Vec<BoostRow>,
    pub rdps_received: Vec<BoostRow>,
    /// Effects of others on this player's hits whose value is not measured; `damage` is
    /// that of the hits they were on, none of it credited.
    pub rdps_unvalued: Vec<BoostRow>,
    pub rdps_skills: Vec<SkillReceived>,
}

#[derive(Debug, Clone, Copy, Default)]
struct Part {
    damage: u64,
    hits: u64,
}

impl Part {
    fn add(&mut self, damage: u64) {
        self.damage = self.damage.saturating_add(damage);
        self.hits += 1;
    }
}

#[derive(Debug, Clone, Default)]
struct Credit {
    given: HashMap<(u32, u64), Part>,
    received: HashMap<(u32, u64), Part>,
    unvalued: HashMap<(u32, u64), Part>,
    unvalued_damage: u64,
    skills: HashMap<u32, (Skill, u64)>,
}

#[derive(Debug, Clone, Default)]
pub struct Rdps {
    players: HashMap<u64, Credit>,
    names: HashMap<u64, String>,
}

impl Rdps {
    pub fn clear(&mut self) {
        self.players.clear();
        self.names.clear();
    }

    /// Splits a counted hit among the effects on it, measured values only. Returns the
    /// players it credited, who must have a row for the shares to add up to the fight.
    pub fn add(
        &mut self,
        event: &CombatEvent,
        boosts: &[Boost],
        credit_others: bool,
    ) -> Vec<Player> {
        if event.evaded || event.damage == 0 || boosts.is_empty() {
            return Vec::new();
        }
        let (Ok(hitter_id), Ok(target_id)) = (
            u32::try_from(event.source.id),
            u32::try_from(event.target_id),
        ) else {
            return Vec::new();
        };
        let creditable: HashMap<u32, &Player> = boosts
            .iter()
            .filter(|_| credit_others)
            .filter_map(|boost| {
                boost
                    .caster
                    .as_ref()
                    .map(|caster| (boost.effect.caster_id, caster))
            })
            .collect();
        let effects: Vec<HitEffect> = boosts.iter().map(|boost| boost.effect).collect();
        let hit = neha_core::Hit {
            hitter_id,
            target_id,
            damage: event.damage,
        };
        let split = split_hit(hit, &effects, Basis::Measured, |id| {
            creditable.contains_key(&id)
        });
        if split.shares.is_empty() && split.unvalued.is_empty() {
            return Vec::new();
        }
        let hitter = event.source.id;
        self.names.insert(hitter, event.source.name.clone());
        let mut credited = Vec::new();
        let mut seen = HashSet::new();
        for share in &split.shares {
            let caster = u64::from(share.caster_id);
            if let Some(player) = creditable.get(&share.caster_id) {
                self.names.insert(caster, player.name.clone());
                if seen.insert(caster) {
                    credited.push((*player).clone());
                }
            }
            self.players
                .entry(caster)
                .or_default()
                .given
                .entry((share.buff_id, hitter))
                .or_default()
                .add(share.damage);
            self.players
                .entry(hitter)
                .or_default()
                .received
                .entry((share.buff_id, caster))
                .or_default()
                .add(share.damage);
        }
        let own = self.players.entry(hitter).or_default();
        let received = split.credited();
        if received > 0 {
            let (_, skill_received) = own
                .skills
                .entry(event.skill.id)
                .or_insert_with(|| (event.skill.clone(), 0));
            *skill_received = skill_received.saturating_add(received);
        }
        if !split.unvalued.is_empty() {
            own.unvalued_damage = own.unvalued_damage.saturating_add(event.damage);
        }
        for effect in &split.unvalued {
            own.unvalued
                .entry((effect.buff_id, u64::from(effect.caster_id)))
                .or_default()
                .add(event.damage);
        }
        for effect in &split.unvalued {
            if let Some(player) = creditable.get(&effect.caster_id) {
                self.names
                    .insert(u64::from(effect.caster_id), player.name.clone());
            }
        }
        credited
    }

    pub fn view(&self) -> HashMap<u64, PlayerRdps> {
        self.players
            .iter()
            .map(|(id, credit)| {
                let rows = |parts: &HashMap<(u32, u64), Part>| {
                    let mut rows: Vec<BoostRow> = parts
                        .iter()
                        .map(|((effect, player), part)| self.row(*effect, *player, *part))
                        .collect();
                    rows.sort_by_key(|row| (std::cmp::Reverse(row.damage), row.id, row.player));
                    rows
                };
                let mut skills: Vec<SkillReceived> = credit
                    .skills
                    .values()
                    .map(|(skill, damage)| SkillReceived {
                        skill: skill.clone(),
                        damage_received: *damage,
                    })
                    .collect();
                skills.sort_by_key(|row| (std::cmp::Reverse(row.damage_received), row.skill.id));
                let view = PlayerRdps {
                    rdps_damage_given: credit.given.values().map(|part| part.damage).sum(),
                    rdps_damage_received: credit.received.values().map(|part| part.damage).sum(),
                    rdps_unvalued_damage: credit.unvalued_damage,
                    rdps_given: rows(&credit.given),
                    rdps_received: rows(&credit.received),
                    rdps_unvalued: rows(&credit.unvalued),
                    rdps_skills: skills,
                };
                (*id, view)
            })
            .collect()
    }

    fn row(&self, effect: u32, player: u64, part: Part) -> BoostRow {
        let listed = neha_catalog::buff(effect);
        BoostRow {
            id: effect,
            name: listed.and_then(|buff| buff.name).map(str::to_owned),
            icon: listed.and_then(|buff| buff.icon).map(str::to_owned),
            basis: basis(effect),
            player,
            player_name: self
                .names
                .get(&player)
                .cloned()
                .unwrap_or_else(|| format!("#{player}")),
            damage: part.damage,
            hits: part.hits,
        }
    }
}

pub fn basis(effect: u32) -> &'static str {
    match neha_catalog::damage_effect(effect) {
        DamageEffect::Bonus(bonus) if bonus.basis == Basis::Measured => "measured",
        DamageEffect::Bonus(_) => "assumed",
        DamageEffect::Unmeasured(_) => "unmeasured",
        DamageEffect::NoBonus => "none",
        DamageEffect::Unknown => "unknown",
    }
}

#[cfg(test)]
mod tests {
    use neha_core::{Holder, TargetKind};

    use super::*;

    const NEHALEM: u64 = 12_252;
    const ALEXIA: u64 = 3_568;
    const ASRATHAELA: u64 = 4_410;
    const BOSS: u64 = 26_799;
    // Debilitating Mark and Chain of Torment act on the target, Shrink too; values measured.
    const MARK: u32 = 170_802_401;
    const CHAIN: u32 = 170_702_401;
    const SHRINK: u32 = 121_200_201;
    // Light of Protection at level 4 has no known value.
    const LIGHT: u32 = 174_100_411;

    fn player(id: u64, name: &str) -> Player {
        Player {
            id,
            name: name.to_owned(),
            class_id: None,
            class_name: "Unknown".to_owned(),
        }
    }

    fn event(source: &Player, damage: u64) -> CombatEvent {
        CombatEvent {
            timestamp_ms: 1_000,
            source: source.clone(),
            skill: Skill {
                id: 13_010_000,
                name: "Quick Slash".to_owned(),
            },
            target_id: BOSS,
            target_kind: TargetKind::Boss,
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

    fn boost(buff_id: u32, caster: &Player, holder: Holder, credited: bool) -> Boost {
        Boost {
            effect: HitEffect {
                buff_id,
                caster_id: u32::try_from(caster.id).unwrap(),
                holder,
            },
            caster: credited.then(|| caster.clone()),
        }
    }

    #[test]
    fn shares_go_to_the_casters_and_add_up_to_the_damage_dealt() {
        let nehalem = player(NEHALEM, "Nehalem");
        let alexia = player(ALEXIA, "Alexia");
        let asrathaela = player(ASRATHAELA, "Asrathaela");
        let mut rdps = Rdps::default();
        let hits = [
            (&nehalem, 11_800, vec![MARK, CHAIN, SHRINK]),
            (&nehalem, 7_000, vec![MARK]),
            (&asrathaela, 5_000, vec![MARK, CHAIN, SHRINK]),
            (&alexia, 900, vec![MARK, CHAIN]),
            (&nehalem, 3_000, vec![]),
        ];
        let mut total = 0;
        let mut damage: HashMap<u64, u64> = HashMap::new();
        for (hitter, amount, effects) in hits {
            let boosts: Vec<Boost> = effects
                .iter()
                .map(|&id| {
                    let caster = if id == SHRINK { &asrathaela } else { &alexia };
                    boost(id, caster, Holder::Target, caster.id != hitter.id)
                })
                .collect();
            rdps.add(&event(hitter, amount), &boosts, true);
            total += amount;
            *damage.entry(hitter.id).or_default() += amount;
        }
        let view = rdps.view();
        let kept: u64 = damage
            .iter()
            .map(|(id, dealt)| {
                let player = view.get(id).cloned().unwrap_or_default();
                dealt - player.rdps_damage_received + player.rdps_damage_given
            })
            .sum();
        assert_eq!(kept, total);

        let alexia_view = &view[&ALEXIA];
        assert!(alexia_view.rdps_damage_given > 0);
        assert_eq!(
            alexia_view.rdps_damage_received, 0,
            "her own debuffs stay with her"
        );
        assert_eq!(
            alexia_view
                .rdps_given
                .iter()
                .map(|row| row.damage)
                .sum::<u64>(),
            alexia_view.rdps_damage_given
        );
        let mark = alexia_view
            .rdps_given
            .iter()
            .find(|row| row.id == MARK && row.player == NEHALEM)
            .unwrap();
        assert_eq!((mark.basis, mark.hits), ("measured", 2));
        assert_eq!(mark.player_name, "Nehalem");
        assert_eq!(mark.name.as_deref(), Some("Debilitating Mark"));

        let nehalem_view = &view[&NEHALEM];
        let from_alexia: u64 = nehalem_view
            .rdps_received
            .iter()
            .filter(|row| row.player == ALEXIA)
            .map(|row| row.damage)
            .sum();
        let to_nehalem: u64 = alexia_view
            .rdps_given
            .iter()
            .filter(|row| row.player == NEHALEM)
            .map(|row| row.damage)
            .sum();
        assert_eq!(from_alexia, to_nehalem);
        assert_eq!(
            nehalem_view.rdps_skills,
            [SkillReceived {
                skill: event(&nehalem, 0).skill,
                damage_received: nehalem_view.rdps_damage_received,
            }]
        );
        // Asrathaela's Shrink on her own hit stays hers.
        assert!(
            view[&ASRATHAELA]
                .rdps_received
                .iter()
                .all(|row| row.player != ASRATHAELA)
        );
    }

    #[test]
    fn an_effect_of_no_known_value_is_listed_but_not_credited() {
        let nehalem = player(NEHALEM, "Nehalem");
        let alexia = player(ALEXIA, "Alexia");
        let mut rdps = Rdps::default();
        let boosts = [boost(LIGHT, &alexia, Holder::Hitter, true)];
        let credited = rdps.add(&event(&nehalem, 10_000), &boosts, true);
        assert!(credited.is_empty());
        let view = rdps.view();
        let nehalem_view = &view[&NEHALEM];
        assert_eq!(nehalem_view.rdps_damage_received, 0);
        assert_eq!(nehalem_view.rdps_unvalued_damage, 10_000);
        assert_eq!(nehalem_view.rdps_unvalued[0].id, LIGHT);
        assert_eq!(nehalem_view.rdps_unvalued[0].basis, "unknown");
        assert_eq!(nehalem_view.rdps_unvalued[0].player_name, "Alexia");
        assert!(!view.contains_key(&ALEXIA));
    }

    #[test]
    fn credited_casters_are_returned_once_and_none_while_others_may_not_be_credited() {
        let nehalem = player(NEHALEM, "Nehalem");
        let alexia = player(ALEXIA, "Alexia");
        let boosts = [
            boost(MARK, &alexia, Holder::Target, true),
            boost(CHAIN, &alexia, Holder::Target, true),
        ];
        let mut rdps = Rdps::default();
        assert_eq!(rdps.add(&event(&nehalem, 10_000), &boosts, true), [alexia]);
        let mut alone = Rdps::default();
        assert!(
            alone
                .add(&event(&nehalem, 10_000), &boosts, false)
                .is_empty()
        );
        assert!(
            alone
                .view()
                .get(&NEHALEM)
                .is_none_or(|view| view.rdps_damage_received == 0)
        );
        // An effect where it does not act adds nothing: a target debuff on the hitter.
        let mut misplaced = Rdps::default();
        let boosts = [boost(MARK, &player(ALEXIA, "Alexia"), Holder::Hitter, true)];
        assert!(
            misplaced
                .add(&event(&nehalem, 10_000), &boosts, true)
                .is_empty()
        );
    }

    #[test]
    fn every_effect_says_how_its_value_is_known() {
        assert_eq!(basis(MARK), "measured");
        assert_eq!(basis(LIGHT), "unknown");
        assert_eq!(basis(1), "unknown");
    }
}
