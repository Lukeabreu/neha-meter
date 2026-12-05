import type { DownloadEvent } from "@tauri-apps/plugin-updater";

export type UpdateCheck<T> = { status: "available"; update: T } | { status: "none" } | { status: "failed"; error: unknown };

// "none" only means the check succeeded and found nothing: an unreachable endpoint or a broken
// manifest is a failed check, never "no update".
export async function runUpdateCheck<T>(check: () => Promise<T | null>): Promise<UpdateCheck<T>> {
  try {
    const update = await check();
    return update ? { status: "available", update } : { status: "none" };
  } catch (error) {
    return { status: "failed", error };
  }
}

export interface DownloadState {
  received: number;
  total: number | null;
  finished: boolean;
}

export const downloadStart: DownloadState = { received: 0, total: null, finished: false };

export function nextDownloadState(state: DownloadState, event: DownloadEvent): DownloadState {
  switch (event.event) {
    case "Started":
      return { received: 0, total: event.data.contentLength ?? null, finished: false };
    case "Progress":
      return { ...state, received: state.received + event.data.chunkLength };
    case "Finished":
      return { ...state, finished: true };
  }
}

// The server may not announce the size, and then there is no percentage to show.
export function downloadPercent(state: DownloadState): number | null {
  if (state.finished) return 100;
  if (!state.total) return null;
  return Math.min(100, Math.floor((state.received / state.total) * 100));
}
