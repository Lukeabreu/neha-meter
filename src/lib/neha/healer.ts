/** A player listed for healing alone: no damage dealt, some healing done. */
export function isHealOnly(player: { damageStats: { damageDealt: number }; neha?: { healing?: number } }): boolean {
  return player.damageStats.damageDealt <= 0 && (player.neha?.healing ?? 0) > 0;
}
