import {
  EntityType,
  type Encounter,
  type Entity,
  type Skill,
  type SkillStats
} from "#lib/types.ts";
import { unknownAion2Class } from "./classes";
import { fightLedger, hasBuffCredit, playerLedger, skillRdpsReceived, unvaluedByCaster } from "./ledger";
import { skillIconFile } from "./skillIcons";
import type {
  NehaBoss,
  NehaHitOutcomes,
  NehaPlayerSnapshot,
  NehaSavedFight,
  NehaSkillSnapshot,
  NehaSnapshot
} from "./types";

const outcomeKeys = [
  "perfect_hits",
  "double_hits",
  "parried_hits",
  "evaded_hits",
  "multi_hits",
  "extra_hits",
  "extra_damage",
  "dot_hits",
  "dot_damage"
] as const satisfies readonly (keyof NehaHitOutcomes)[];

// A counter the backend left out stays absent, so the tables can tell "not sent" from zero.
function hitOutcomes(source: NehaHitOutcomes): NehaHitOutcomes {
  const outcomes: NehaHitOutcomes = {};
  for (const key of outcomeKeys) {
    const value = source[key];
    if (value != null) outcomes[key] = value;
  }
  return outcomes;
}

function skillStats(player: NehaPlayerSnapshot): SkillStats {
  return {
    casts: player.skills.reduce((sum, skill) => sum + (skill.uses ?? 0), 0),
    hits: player.hits,
    crits: player.critical_hits,
    backAttacks: player.back_hits,
    frontAttacks: player.front_hits,
    counters: 0
  };
}

function convertSkill(skill: NehaSkillSnapshot, durationMs: number, rdpsReceived: number): Skill {
  return {
    id: skill.skill.id,
    name: skill.skill.name,
    icon: skillIconFile(skill.skill.id),
    totalDamage: skill.damage,
    maxDamage: skill.max_hit,
    maxDamageCast: 0,
    buffedBy: {},
    debuffedBy: {},
    buffedBySupport: 0,
    buffedByIdentity: 0,
    buffedByHat: 0,
    debuffedBySupport: 0,
    casts: skill.uses ?? 0,
    hits: skill.hits,
    crits: skill.critical_hits,
    critDamage: skill.critical_damage,
    backAttacks: skill.back_hits,
    frontAttacks: skill.front_hits,
    backAttackDamage: skill.back_damage,
    frontAttackDamage: skill.front_damage,
    dps: (skill.damage / Math.max(durationMs, 1000)) * 1000,
    castLog: [],
    skillCastLog: [],
    stagger: 0,
    rdpsReceived: {},
    rdpsContributed: {},
    rdpsDamageReceived: rdpsReceived,
    rdpsDamageReceivedSupport: 0,
    neha: {
      guaranteedCrits: skill.guaranteed_critical_hits ?? 0,
      averageIntervalMs: skill.average_interval_ms ?? null,
      outcomes: hitOutcomes(skill)
    }
  };
}

function convertPlayer(player: NehaPlayerSnapshot, snapshot: NehaSnapshot, unvaluedGiven: number): Entity {
  const entity = emptyEntity(snapshot);
  const ledger = playerLedger(player, unvaluedGiven);
  const skillReceived = skillRdpsReceived(player);
  return {
    ...entity,
    id: player.player.id,
    name: player.player.name,
    characterId: String(player.player.id),
    entityType: EntityType.PLAYER,
    classId: player.player.class_id ?? unknownAion2Class.id,
    class: player.player.class_name,
    gearScore: player.combat_power ?? 0,
    combatPower: player.combat_power ?? undefined,
    isDead: player.dead ?? false,
    skills: Object.fromEntries(
      player.skills.map((skill) => [
        skill.skill.id,
        convertSkill(skill, snapshot.duration_ms, skillReceived.get(skill.skill.id) ?? 0)
      ])
    ),
    damageStats: {
      ...entity.damageStats,
      damageDealt: player.damage,
      damageTaken: ledger.taken.damage,
      damageAbsorbed: ledger.taken.absorbed,
      backAttackDamage: player.back_damage,
      frontAttackDamage: player.front_damage,
      critDamage: player.critical_damage,
      dps: player.dps,
      deaths: player.deaths ?? 0,
      deathTime: player.dead ? (snapshot.started_at_ms ?? 0) + (player.dead_since_ms ?? snapshot.duration_ms) : 0,
      stagger: player.stagger ?? 0,
      rdpsDamageGiven: ledger.rdps.given,
      rdpsDamageReceived: ledger.rdps.received
    },
    skillStats: skillStats(player),
    neha: {
      guaranteedCrits: player.guaranteed_critical_hits ?? 0,
      rolledCritRate: player.rolled_crit_rate ?? null,
      stagger: null,
      outcomes: hitOutcomes(player),
      healing: player.healing ?? undefined,
      hps: player.hps ?? undefined,
      ...ledger
    }
  };
}

function convertBoss(boss: NehaBoss, snapshot: NehaSnapshot): Entity {
  return {
    ...emptyEntity(snapshot),
    id: boss.id,
    name: boss.name,
    characterId: String(boss.id),
    entityType: EntityType.BOSS,
    currentHp: boss.hp,
    maxHp: boss.max_hp,
    isDead: boss.hp === 0,
    neha: {
      guaranteedCrits: 0,
      rolledCritRate: null,
      stagger: boss.stagger ?? null,
      dungeon: boss.dungeon ?? undefined,
      difficulty: boss.difficulty ?? undefined
    }
  };
}

function emptyEntity(snapshot: NehaSnapshot): Entity {
  return {
    lastUpdate: (snapshot.started_at_ms ?? 0) + snapshot.duration_ms,
    id: 0,
    npcId: 0,
    name: "",
    characterId: "",
    entityType: EntityType.UNKNOWN,
    classId: 0,
    class: "",
    gearScore: 0,
    currentHp: 0,
    maxHp: 0,
    currentShield: 0,
    isDead: false,
    skills: {},
    damageStats: {
      damageDealt: 0,
      damageTaken: 0,
      buffedBy: {},
      debuffedBy: {},
      buffedBySupport: 0,
      buffedByIdentity: 0,
      debuffedBySupport: 0,
      backAttackDamage: 0,
      frontAttackDamage: 0,
      critDamage: 0,
      shieldsGiven: 0,
      shieldsReceived: 0,
      damageAbsorbed: 0,
      damageAbsorbedOnOthers: 0,
      shieldsGivenBy: {},
      shieldsReceivedBy: {},
      damageAbsorbedBy: {},
      damageAbsorbedOnOthersBy: {},
      deaths: 0,
      deathTime: 0,
      dps: 0,
      dpsAverage: [0, 0],
      dpsRolling10sAvg: [0, 0],
      rdpsDamageReceived: 0,
      rdpsDamageReceivedSupport: 0,
      rdpsDamageGiven: 0,
      incapacitations: [],
      stagger: 0,
      unbuffedDamage: 0,
      unbuffedDps: 0
    },
    skillStats: { casts: 0, hits: 0, crits: 0, backAttacks: 0, frontAttacks: 0, counters: 0 }
  };
}

export function toUpstreamEncounter(snapshot: NehaSnapshot): Encounter {
  const ledger = fightLedger(snapshot);
  const unvalued = unvaluedByCaster(snapshot);
  const entities = Object.fromEntries(
    snapshot.players.map((player) => [
      player.player.name,
      convertPlayer(player, snapshot, unvalued.get(player.player.id) ?? 0)
    ])
  );
  const rdpsValid = hasBuffCredit(snapshot);
  return {
    lastCombatPacket: (snapshot.started_at_ms ?? 0) + snapshot.duration_ms,
    fightStart: snapshot.started_at_ms ?? 0,
    localPlayer: snapshot.local_player ?? "",
    entities,
    currentBossName: snapshot.boss?.name ?? "",
    currentBoss: snapshot.boss ? convertBoss(snapshot.boss, snapshot) : null,
    encounterDamageStats: {
      totalDamageDealt: snapshot.total_damage,
      topDamageDealt: Math.max(0, ...snapshot.players.map((player) => player.damage)),
      totalDamageTaken: ledger.totalDamageTaken,
      topDamageTaken: ledger.topDamageTaken,
      dps: snapshot.total_dps,
      mostDamageTakenEntity: ledger.mostDamageTaken,
      buffs: {},
      debuffs: {},
      totalShielding: 0,
      totalEffectiveShielding: 0,
      appliedShieldBuffs: {},
      misc: { rdpsValid },
      bossHpLog: {}
    },
    duration: snapshot.duration_ms,
    reset: false,
    favorite: false,
    cleared: snapshot.cleared,
    bossOnlyDamage: true,
    neha: {
      origin: snapshot.origin,
      ended: snapshot.ended,
      dummy: snapshot.dummy ?? false,
      bossPace: snapshot.boss_pace ?? null,
      timeToKillMs: snapshot.time_to_kill_ms,
      enrage: snapshot.enrage ?? null,
      capture: snapshot.capture ?? null,
      map: snapshot.map ?? null,
      dummyRun: snapshot.dummy_run ?? null,
      enemySkills: ledger.enemySkills,
      bossEffects: ledger.bossEffects,
      deaths: ledger.deaths,
      interrupts: ledger.interrupts,
      localCasts: ledger.localCasts
    }
  };
}

/** A stored fight as the encounter the log tables read; what the store says wins over its snapshot. */
export function toSavedEncounter(saved: NehaSavedFight): Encounter {
  const encounter = toUpstreamEncounter(saved.snapshot);
  const fightStart = saved.fightStart ?? encounter.fightStart;
  const duration = saved.duration ?? encounter.duration;
  return {
    ...encounter,
    fightStart,
    duration,
    lastCombatPacket: fightStart + duration,
    favorite: saved.favorite ?? false,
    cleared: saved.cleared ?? encounter.cleared,
    bossOnlyDamage: saved.bossOnlyDamage ?? encounter.bossOnlyDamage,
    neha: {
      ...encounter.neha!,
      ended: true,
      dummy: saved.dummy ?? encounter.neha!.dummy,
      // A run that is over has no pace or countdown left to show.
      bossPace: null,
      timeToKillMs: null,
      enrage: null,
      bossHpPct: saved.bossHpPct ?? null
    }
  };
}
