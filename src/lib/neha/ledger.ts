import type { NehaRdps, NehaTaken } from "../types.ts";
import type {
  NehaControl,
  NehaDeath,
  NehaEffect,
  NehaEnemySkill,
  NehaHealSkill,
  NehaInterrupt,
  NehaLocalCast,
  NehaPlayerSnapshot,
  NehaShieldGiven,
  NehaSnapshot
} from "./types.ts";

export interface PlayerLedger {
  healingReceived: number;
  healSkills: NehaHealSkill[];
  effects: NehaEffect[];
  taken: NehaTaken;
  rdps: NehaRdps;
  absorbedGiven: number;
  shieldsGiven: NehaShieldGiven[];
  controlMs: number;
  controls: NehaControl[];
}

export interface FightLedger {
  enemySkills: NehaEnemySkill[];
  bossEffects: NehaEffect[];
  deaths: NehaDeath[];
  interrupts: NehaInterrupt[];
  localCasts: NehaLocalCast[];
  totalDamageTaken: number;
  topDamageTaken: number;
  mostDamageTaken: { name: string; damageTaken: number };
}

/** A fight from before the backend credited effects has no buff credit at all, not a credit of 0. */
export function hasBuffCredit(snapshot: NehaSnapshot): boolean {
  return snapshot.players.some((player) => player.rdps_damage_given != null);
}

/** Damage others' effects added to each of the player's skills, by skill id. */
export function skillRdpsReceived(player: NehaPlayerSnapshot): Map<number, number> {
  return new Map((player.rdps_skills ?? []).map((row) => [row.skill.id, row.damage_received]));
}

/** Damage others dealt under each caster's effects of no confirmed value, by caster id. */
export function unvaluedByCaster(snapshot: NehaSnapshot): Map<number, number> {
  const byCaster = new Map<number, number>();
  for (const player of snapshot.players) {
    for (const row of player.rdps_unvalued ?? []) {
      byCaster.set(row.player, (byCaster.get(row.player) ?? 0) + row.damage);
    }
  }
  return byCaster;
}

// A fight saved before these fields existed opens with all of them empty.
export function playerLedger(player: NehaPlayerSnapshot, unvaluedGiven = 0): PlayerLedger {
  return {
    healingReceived: player.healing_received ?? 0,
    healSkills: player.heal_skills ?? [],
    effects: player.effects ?? [],
    taken: {
      damage: player.damage_taken ?? 0,
      hits: player.hits_taken ?? 0,
      evaded: player.evaded_hits_taken ?? 0,
      parried: player.parried_hits_taken ?? 0,
      absorbed: player.absorbed_damage ?? 0,
      skills: player.taken_skills ?? [],
      shields: player.shields ?? []
    },
    rdps: {
      given: player.rdps_damage_given ?? 0,
      received: player.rdps_damage_received ?? 0,
      unvaluedDamage: player.rdps_unvalued_damage ?? 0,
      unvaluedGiven,
      givenRows: player.rdps_given ?? [],
      receivedRows: player.rdps_received ?? [],
      unvaluedRows: player.rdps_unvalued ?? []
    },
    absorbedGiven: player.absorbed_given ?? 0,
    shieldsGiven: player.shields_given ?? [],
    controlMs: player.control_ms ?? 0,
    controls: player.controls ?? []
  };
}

export function fightLedger(snapshot: NehaSnapshot): FightLedger {
  let mostDamageTaken = { name: "", damageTaken: 0 };
  let totalDamageTaken = 0;
  for (const player of snapshot.players) {
    const taken = player.damage_taken ?? 0;
    totalDamageTaken += taken;
    if (taken > mostDamageTaken.damageTaken) {
      mostDamageTaken = { name: player.player.name, damageTaken: taken };
    }
  }
  return {
    enemySkills: snapshot.enemy_skills ?? [],
    bossEffects: snapshot.boss_effects ?? [],
    deaths: snapshot.deaths ?? [],
    interrupts: snapshot.interrupts ?? [],
    localCasts: snapshot.local_casts ?? [],
    totalDamageTaken,
    topDamageTaken: mostDamageTaken.damageTaken,
    mostDamageTaken
  };
}
