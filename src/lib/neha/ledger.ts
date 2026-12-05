import type { NehaTaken } from "../types.ts";
import type {
  NehaDeath,
  NehaEffect,
  NehaEnemySkill,
  NehaHealSkill,
  NehaPlayerSnapshot,
  NehaSnapshot
} from "./types.ts";

export interface PlayerLedger {
  healingReceived: number;
  healSkills: NehaHealSkill[];
  effects: NehaEffect[];
  taken: NehaTaken;
}

export interface FightLedger {
  enemySkills: NehaEnemySkill[];
  bossEffects: NehaEffect[];
  deaths: NehaDeath[];
  totalDamageTaken: number;
  topDamageTaken: number;
  mostDamageTaken: { name: string; damageTaken: number };
}

// A fight saved before these fields existed opens with all of them empty.
export function playerLedger(player: NehaPlayerSnapshot): PlayerLedger {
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
    }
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
    totalDamageTaken,
    topDamageTaken: mostDamageTaken.damageTaken,
    mostDamageTaken
  };
}
