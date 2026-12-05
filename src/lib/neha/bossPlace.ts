/** Dungeon and difficulty of a boss as one label; undefined when the backend names neither. */
export function bossPlaceLabel(
  boss: { dungeon?: string | null; difficulty?: string | null } | null | undefined
): string | undefined {
  const parts = [boss?.dungeon, boss?.difficulty].map((part) => part?.trim()).filter(Boolean);
  return parts.length ? parts.join(" · ") : undefined;
}
