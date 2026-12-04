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

export interface NehaSkillSnapshot {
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
}

export interface NehaPlayerSnapshot {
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
}

export interface NehaBoss {
  id: number;
  name: string;
  hp: number;
  max_hp: number;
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
}
