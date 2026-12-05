import type { NehaHitOutcomes } from "./types";

type Count = number | null | undefined;

/** Hits that can be perfect, double, parried or multi-hit: every hit but the damage-over-time ticks. */
export function directHits(hits: number, outcomes?: NehaHitOutcomes): number {
  return hits - (outcomes?.dot_hits ?? 0);
}

/** Percentage of the direct hits; null when the counter was not sent or no direct hit landed. */
export function outcomeRate(count: Count, hits: number, outcomes?: NehaHitOutcomes): number | null {
  const direct = directHits(hits, outcomes);
  if (count == null || direct <= 0) return null;
  return (count / direct) * 100;
}
