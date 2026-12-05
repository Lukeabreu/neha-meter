export interface NehaPlayer {
  id: number;
  name: string;
  class_id: number | null;
  class_name: string;
}

export interface NehaSkill {
  id: number;
  name: string;
}

// Counters of how hits landed. All optional: older backends and saved encounters do not send them.
// extra_damage and dot_damage are already inside damage.
export interface NehaHitOutcomes {
  perfect_hits?: number;
  double_hits?: number;
  parried_hits?: number;
  evaded_hits?: number;
  multi_hits?: number;
  extra_hits?: number;
  extra_damage?: number;
  dot_hits?: number;
  dot_damage?: number;
}

export interface NehaSkillSnapshot extends NehaHitOutcomes {
  skill: NehaSkill;
  damage: number;
  hits: number;
  critical_hits: number;
  critical_damage: number;
  back_hits: number;
  back_damage: number;
  front_hits: number;
  front_damage: number;
  max_hit: number;
  guaranteed_critical_hits?: number;
  uses?: number;
  average_interval_ms?: number | null;
}

export interface NehaPlayerSnapshot extends NehaHitOutcomes {
  player: NehaPlayer;
  damage: number;
  boss_damage: number;
  dps: number;
  damage_share: number;
  hits: number;
  critical_hits: number;
  crit_rate: number;
  critical_damage: number;
  back_hits: number;
  back_damage: number;
  front_hits: number;
  front_damage: number;
  skills: NehaSkillSnapshot[];
  guaranteed_critical_hits?: number;
  rolled_crit_rate?: number;
  deaths?: number;
  dead?: boolean;
  dead_since_ms?: number | null;
  stagger?: number;
  combat_power?: number | null;
  healing?: number;
  hps?: number;
  // What the fight did to the player. Fights saved before these were sent lack them all.
  damage_taken?: number;
  hits_taken?: number;
  evaded_hits_taken?: number;
  parried_hits_taken?: number;
  /** The part of damage_taken that barriers took; HP lost is the difference. */
  absorbed_damage?: number;
  healing_received?: number;
  taken_skills?: NehaTakenSkill[];
  shields?: NehaShield[];
  heal_skills?: NehaHealSkill[];
  effects?: NehaEffect[];
}

/** An enemy skill that reached a player; source is the enemy's name, or #actor when unknown. */
export interface NehaTakenSkill {
  source: string;
  skill: NehaSkill;
  damage: number;
  hits: number;
  dot_hits: number;
  evaded_hits: number;
  max_hit: number;
}

/** Same as NehaTakenSkill, for the whole fight; targets counts the players it reached. */
export interface NehaEnemySkill extends NehaTakenSkill {
  targets: number;
}

/** A barrier skill that took shares of hits on a player; its caster is not known. */
export interface NehaShield {
  skill: NehaSkill;
  absorbed: number;
  hits: number;
}

export interface NehaHealSkill {
  skill: NehaSkill;
  healing: number;
  hits: number;
  critical_hits: number;
  dot_hits: number;
  max_heal: number;
}

/** A timed effect on a player or the boss, merged over its stacks. */
export interface NehaEffect {
  id: number;
  name: string;
  kind: "buff" | "debuff" | null;
  icon: string | null;
  /** The caster's name: a player, a summoner, the boss or a monster. */
  by: string | null;
  uptime_ms: number;
  /** Stacks that were on during the fight, not new applications inside it. */
  applied: number;
}

export interface NehaDeathHit {
  before_ms: number;
  source: string;
  skill: NehaSkill;
  damage: number;
  absorbed: number;
  over_time: boolean;
}

/** id is the player's id; at_ms is on the clock of duration_ms; recap holds the last 10 s, oldest first. */
export interface NehaDeath {
  id: number;
  at_ms: number;
  killer: string | null;
  skill: NehaSkill | null;
  recap: NehaDeathHit[];
}

export interface NehaBossStagger {
  left: number;
  max: number;
  locked: boolean;
  broken: boolean;
}

export interface NehaMap {
  id: number;
  name: string | null;
}

export interface NehaBoss {
  id: number;
  name: string;
  hp: number;
  max_hp: number;
  stagger?: NehaBossStagger | null;
  dungeon?: string | null;
  difficulty?: string | null;
}

export interface NehaBossPace {
  recent_dps: number;
  window_ms: number;
  settled: boolean;
  idle: boolean;
}

export interface NehaEnrage {
  total_ms: number;
  remaining_ms: number;
  kills_before_enrage: boolean | null;
  disputed: boolean;
}

export interface NehaCapture {
  lossy: boolean;
  gaps: number;
  gap_bytes: number;
  resyncs: number;
  discarded_bytes: number;
  last_loss_ms: number | null;
}

/** A timed run on a training dummy: only the local player's own hits count. */
export interface NehaDummyRun {
  state: "running" | "finished" | "cancelled";
  run_id: string;
  /** Null for a run without a time limit. */
  length_s: number | null;
  elapsed_s: number;
  left_s: number | null;
  label: string;
  /** False once another player's effect was on the local player during the run. */
  clean: boolean;
  dps: number;
  /** While running: percent ahead of the best run at the same elapsed time. */
  pace_pct: number | null;
  /** Once finished: percent against the best and against the previous run. */
  vs_best_pct: number | null;
  vs_last_pct: number | null;
  new_best: boolean;
  /** The runs this one is compared with, as they stood before it. */
  best_dps: number | null;
  last_dps: number | null;
  /** Why a cancelled run was cancelled; older backends do not say. */
  cancel_reason?: NehaDummyCancelReason | null;
  /** False when the run is not kept: the character is not known yet, or the meter is replaying or in demo mode. */
  stored?: boolean;
}

export type NehaDummyCancelReason = "idle" | "too_short" | "map_change" | "turned_off";

export type NehaDummyLength = 60 | 120 | 180 | 300 | null;

/** Owned and stored by the backend; the label is the one given to runs that start from now on. */
export interface NehaDummySettings {
  auto: boolean;
  length_s: NehaDummyLength;
  label: string;
}

/** Best and previous run of the local character at the chosen length; character is null while unknown. */
export interface NehaDummyRecords {
  character: string | null;
  length_s: NehaDummyLength;
  best_dps: number | null;
  last_dps: number | null;
}

export interface NehaSnapshot {
  origin: "live" | "replay" | "demo";
  status: "idle" | "active";
  started_at_ms: number | null;
  duration_ms: number;
  total_damage: number;
  total_boss_damage: number;
  total_dps: number;
  players: NehaPlayerSnapshot[];
  local_player: string | null;
  ended: boolean;
  boss: NehaBoss | null;
  cleared: boolean;
  boss_pace?: NehaBossPace | null;
  time_to_kill_ms?: number | null;
  enrage?: NehaEnrage | null;
  dummy?: boolean;
  dummy_run?: NehaDummyRun | null;
  capture?: NehaCapture | null;
  map?: NehaMap | null;
  enemy_skills?: NehaEnemySkill[];
  boss_effects?: NehaEffect[];
  deaths?: NehaDeath[];
}

/** A finished fight as the backend stored it; snapshot is the last one of the fight. */
export interface NehaSavedFight {
  id: number;
  favorite: boolean;
  cleared: boolean;
  fightStart: number;
  duration: number;
  /** Health the boss had left, 0 to 100, on a fight that did not end in a kill. */
  bossHpPct?: number | null;
  dummy?: boolean;
  bossOnlyDamage?: boolean;
  snapshot: NehaSnapshot;
}

/** The part of the capture report the meter reads; null when nothing is captured (replay, demo). */
export interface NehaCaptureDiagnostics {
  flows?: { status?: string }[];
}
