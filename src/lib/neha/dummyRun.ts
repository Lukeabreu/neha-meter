import type { NehaDummyCancelReason, NehaDummyLength, NehaDummyRun, NehaSnapshot } from "./types";

export const dummyRunLengths: { seconds: NehaDummyLength; label: string }[] = [
  { seconds: 60, label: "1 min" },
  { seconds: 120, label: "2 min" },
  { seconds: 180, label: "3 min" },
  { seconds: 300, label: "5 min" },
  { seconds: null, label: "No limit" }
];

export const cleanRunTooltip =
  "Nobody else buffed you during this run, so it compares fairly with your other clean runs.";
export const buffedRunTooltip =
  "Another player buffed you during this run, so its DPS does not compare fairly with clean runs.";

export type DummyTone = "ahead" | "behind" | "muted";

export interface DummyComparison {
  text: string;
  /** For the mini meter; empty when there is nothing worth the room. */
  short: string;
  tone: DummyTone;
}

export interface DummyRunView {
  state: NehaDummyRun["state"];
  clock: string;
  /** Share of the run length that has passed, 0 to 1; null for a run without a limit. */
  progress: number | null;
  /** Against the best run: the pace while running, the result once finished. */
  best: DummyComparison | null;
  /** Against the previous run, once finished. */
  previous: DummyComparison | null;
  newBest: boolean;
  tag: { text: string; tooltip: string; clean: boolean } | null;
  /** Why a cancelled run was cancelled. */
  notice: string | null;
  /** Why the run is not kept; null when it is, or when the backend does not say. */
  unsaved: string | null;
}

export function runLengthLabel(seconds: number | null): string {
  return seconds == null ? "No limit" : `${Math.round(seconds / 60)} min`;
}

export function runClock(seconds: number): string {
  const whole = Math.max(0, Math.floor(seconds));
  return `${Math.floor(whole / 60)}:${String(whole % 60).padStart(2, "0")}`;
}

function isBehind(percent: number): boolean {
  return percent < 0 && Math.abs(percent).toFixed(1) !== "0.0";
}

export function signedPercent(percent: number): string {
  return `${isBehind(percent) ? "−" : "+"}${Math.abs(percent).toFixed(1)}%`;
}

function comparison(percent: number | null, against: string, short: string): DummyComparison | null {
  if (percent == null) return null;
  const value = signedPercent(percent);
  return { text: `${value} vs ${against}`, short: `${value} ${short}`, tone: isBehind(percent) ? "behind" : "ahead" };
}

const cancelNotices: Record<NehaDummyCancelReason, string> = {
  idle: "Run cancelled: the hits stopped before the time was up.",
  too_short: "Run cancelled: it was over in less than 10 seconds.",
  map_change: "Run cancelled: you left the map.",
  turned_off: "Run cancelled: Scarecrow runs were turned off."
};

function cancelNotice(run: NehaDummyRun): string {
  const told = run.cancel_reason ? cancelNotices[run.cancel_reason] : undefined;
  if (told) return told;
  // A backend that gives no reason leaves the run length as the only hint.
  return run.length_s == null ? cancelNotices.too_short : cancelNotices.idle;
}

function unsavedNotice(run: NehaDummyRun, origin: NehaSnapshot["origin"] | undefined): string | null {
  if (run.stored !== false) return null;
  if (origin === "replay") return "Not saved: the meter is replaying a recording.";
  if (origin === "demo") return "Not saved: the meter is in demo mode.";
  return "Not saved: your character is not known yet. It is known after the next map load.";
}

export function dummyRunView(run: NehaDummyRun, origin?: NehaSnapshot["origin"]): DummyRunView {
  const finished = run.state === "finished";
  const cancelled = run.state === "cancelled";
  return {
    state: run.state,
    clock: run.length_s == null ? runClock(run.elapsed_s) : `${runClock(run.elapsed_s)} / ${runClock(run.length_s)}`,
    progress: run.length_s ? Math.min(Math.max(run.elapsed_s / run.length_s, 0), 1) : null,
    best: finished
      ? comparison(run.vs_best_pct, "best", "best")
      : cancelled
        ? null
        : comparison(run.pace_pct, "best", "pace"),
    previous: finished
      ? (comparison(run.vs_last_pct, "previous", "prev") ?? { text: "No previous run", short: "", tone: "muted" })
      : null,
    newBest: finished && run.new_best,
    tag: cancelled
      ? null
      : run.clean
        ? { text: "Clean run", tooltip: cleanRunTooltip, clean: true }
        : { text: "Buffed", tooltip: buffedRunTooltip, clean: false },
    notice: cancelled ? cancelNotice(run) : null,
    unsaved: unsavedNotice(run, origin)
  };
}
