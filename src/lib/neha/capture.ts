import type { NehaCaptureDiagnostics } from "./types";

const gameFlowStatuses = new Set(["game", "tunnel"]);

/**
 * True when the meter captures live traffic and none of it is the game's. A missing report
 * (replay, demo, a backend that has not answered) is not a missing game.
 */
export function gameFlowMissing(diagnostics: NehaCaptureDiagnostics | null | undefined): boolean {
  if (!diagnostics || !Array.isArray(diagnostics.flows)) return false;
  return !diagnostics.flows.some((flow) => gameFlowStatuses.has(flow?.status ?? ""));
}

export const noGameConnectionTitle = "No game connection found.";
export const noGameConnectionText = "AION 2 is not running, or the meter cannot read its connection yet.";
