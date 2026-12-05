const TIME_CONSTANT_MS = 70;
const MAX_STEP_MS = 250;

/**
 * One animation step of a displayed number toward its target: it covers 1 - e^(-dt / 70) of the
 * remaining distance, with dt capped at 250 ms, and lands on the target once within `snap` of it.
 */
export function easeToward(current: number, target: number, elapsedMs: number, snap: number): number {
  const dt = Math.min(elapsedMs, MAX_STEP_MS);
  if (dt <= 0) return current;
  const distance = target - current;
  if (Math.abs(distance) <= snap) return target;
  const next = current + distance * (1 - Math.exp(-dt / TIME_CONSTANT_MS));
  return Math.abs(target - next) <= snap ? target : next;
}
