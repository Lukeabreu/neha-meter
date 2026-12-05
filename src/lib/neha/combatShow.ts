/** How long a combat-only meter stays up after the fight. */
export const COMBAT_LINGER_MS = 10_000;

/** A fight runs from its first hit until the snapshot says it ended (boss death, wipe or idle). */
export function isFighting(encounter?: { fightStart: number; neha?: { ended: boolean } } | null): boolean {
  return Boolean(encounter?.fightStart) && !encounter?.neha?.ended;
}

/** Milliseconds a combat-only meter stays shown from `now`: Infinity during a fight, 0 when it should hide. */
export function combatShowLeft(fighting: boolean, lastFightAt: number | undefined, now: number): number {
  if (fighting) return Infinity;
  if (lastFightAt === undefined) return 0;
  return Math.max(0, COMBAT_LINGER_MS - (now - lastFightAt));
}
