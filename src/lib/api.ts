import { getVersion } from "@tauri-apps/api/app";
import { invoke } from "@tauri-apps/api/core";
import { emit, listen } from "@tauri-apps/api/event";
import { relaunch } from "@tauri-apps/plugin-process";

import type { AppSettings } from "./settings";
import type {
  Encounter,
  CharacterStatistics,
  EncounterDbInfo,
  EncounterEvent,
  EncountersOverview,
  IdentityEvent,
  MeterTab,
  PersonalBest,
  RaidProgressionRange,
  RaidProgressionStatistics,
  PartyEvent,
  ZoneChangeEvent
} from "./types";
import { toSavedEncounter, toUpstreamEncounter } from "./neha/adapter";
import { nehaFeatures } from "./neha/features";
import { newestFightCriteria, type FightCriteria } from "./neha/fights";
import type {
  NehaCaptureDiagnostics,
  NehaDummyLength,
  NehaDummyRecords,
  NehaDummySettings,
  NehaSavedFight,
  NehaSnapshot
} from "./neha/types";

export const BETA_MODAL_KEY = "betaPopupShown";

export const NINEVEH_MIGRATION_MODAL_KEY = "ninevehMigrationModalShown";

export const getAppVersion = async (): Promise<string> => `v${await getVersion()}`;

export const openUrl = (url: string): Promise<void> => invoke("open_url", { url });

export enum Window {
  Logs,
  Meter
}

export const toggleWindow = (window: Window): Promise<void> => {
  return invoke(window === Window.Logs ? "toggle_logs_window" : "toggle_meter_window");
};

export const setMeterMode = (mini: boolean): Promise<void> => invoke("set_meter_mode", { mini });

// Opens the newest saved fight, or the list when nothing is saved.
export const openMostRecentEncounter = async (): Promise<void> => {
  let url = "logs";
  try {
    const newest = (await loadEncountersPreview(newestFightCriteria)).encounters[0];
    if (newest) url = `logs/${newest.id}`;
  } catch (error) {
    console.warn("load_encounters_preview failed", error);
  }
  return invoke("open_url", { url });
};

export const checkStartOnBoot = (): Promise<boolean> =>
  nehaFeatures.startOnBoot ? invoke("check_start_on_boot") : Promise.resolve(false);

export const checkLoaRunning = (): Promise<boolean> =>
  nehaFeatures.appUpdate ? invoke("check_loa_running") : Promise.resolve(false);

// Resolves to the new state of the favorite.
export const toggleEncounterFavorite = (id: number): Promise<boolean> =>
  nehaFeatures.savedFights ? invoke("toggle_encounter_favorite", { id }) : Promise.resolve(false);

export const setClickthrough = (set: boolean): Promise<void> => invoke("set_clickthrough", { set });

// The shortcut that locks the meter runs in the logs window; the meter learns of it here.
export const emitClickthrough = (set: boolean): Promise<void> => emit("clickthrough-changed", set);

export const onClickthrough = (handler: (set: boolean) => void) =>
  listen<boolean>("clickthrough-changed", (event) => handler(event.payload));

// Tab shortcuts are registered in the logs window too; the meter switches on this event.
export const emitMeterTab = (tab: MeterTab): Promise<void> => emit("meter-tab", tab);

export const onMeterTab = (handler: (tab: MeterTab) => void) =>
  listen<MeterTab>("meter-tab", (event) => handler(event.payload));

export const saveSettings = (_settings: AppSettings): Promise<void> => Promise.resolve();

// localStorage is the source of truth here; a non-null answer would make the app layout
// overwrite the user's settings on every mount.
export const getSettings = (): Promise<AppSettings | null> => Promise.resolve(null);

export const getDbInfo = (minDuration: number): Promise<EncounterDbInfo> =>
  nehaFeatures.savedFights
    ? invoke("get_db_info", { minDuration })
    : Promise.resolve({ size: "", totalEncounters: 0, totalEncountersFiltered: 0 });

export const openDbPath = (): Promise<void> =>
  nehaFeatures.savedFights ? invoke("open_db_path") : Promise.resolve();

export const setStartOnBoot = (set: boolean): Promise<void> =>
  nehaFeatures.startOnBoot ? invoke("set_start_on_boot", { set }) : Promise.resolve();

export const setAlwaysOnTop = (enabled: boolean): Promise<void> => {
  if (enabled) {
    return invoke("enable_aot");
  }

  return invoke("disable_aot");
};

export const writeLog = (_message: string): Promise<void> => Promise.resolve();

export const checkBetaUpdate = (): Promise<{ version: string; body?: string } | null> =>
  nehaFeatures.appUpdate ? invoke("check_beta_update") : Promise.resolve(null);

export const installBetaUpdate = (): Promise<void> =>
  nehaFeatures.appUpdate ? invoke("install_beta_update") : Promise.resolve();

export const installStableUpdate = (): Promise<void> =>
  nehaFeatures.appUpdate ? invoke("install_stable_update") : Promise.resolve();

export const optimizeDatabase = (): Promise<void> =>
  nehaFeatures.savedFights ? invoke("optimize_database") : Promise.resolve();

export const checkNinevehRunning = (): Promise<boolean> =>
  nehaFeatures.appUpdate ? invoke("check_nineveh_running") : Promise.resolve(false);

export const stopNineveh = (): Promise<void> =>
  nehaFeatures.captureDriver ? invoke("stop_nineveh") : Promise.resolve();

export const loadEncountersPreview = (criteria: FightCriteria): Promise<EncountersOverview> =>
  nehaFeatures.savedFights
    ? invoke("load_encounters_preview", { ...criteria })
    : Promise.resolve({ encounters: [], totalEncounters: 0 });

export interface CharacterInfo {
  name: string;
  classId: number;
  maxGearScore: number;
  spec?: string;
}

const noStatistics = (): Promise<never> => Promise.reject(new Error("Statistics are not available in this build."));

export const getLocalCharacters = (): Promise<CharacterInfo[]> =>
  nehaFeatures.statistics ? invoke("get_local_characters") : Promise.resolve([]);

export interface CharacterStatisticsCriteria {
  character: CharacterInfo;
  range: "current_week" | "previous_week" | "last4_weeks" | "last8_weeks" | "all";
  mode: "damage" | "support";
  damageType?: "dps" | "ndps" | "rdps";
  bossToRaid?: Record<string, string>;
  startTime?: number;
  endTime?: number;
  bosses?: string[];
  excludedBosses?: string[];
  includedSpecs?: string[];
  excludedSpecs?: string[];
  difficulty?: string;
  minDuration?: number;
}

export const getCharacterStatistics = (criteria: CharacterStatisticsCriteria): Promise<CharacterStatistics> =>
  nehaFeatures.statistics ? invoke("get_character_statistics", { criteria }) : noStatistics();

export interface RaidProgressionCriteria {
  range: CharacterStatisticsCriteria["range"];
  bossToRaid?: Record<string, string>;
  bossOrder?: Record<string, number>;
  startTime?: number;
  endTime?: number;
  bosses?: string[];
  lastGateBosses?: string[];
  difficulty?: string;
  minDuration?: number;
  groupKeys?: string[];
}

export interface RaidProgressionRangeCriteria {
  bosses?: string[];
  lastGateBosses?: string[];
  difficulty?: string;
  minDuration?: number;
}

export const getRaidProgressionRange = (criteria: RaidProgressionRangeCriteria): Promise<RaidProgressionRange> =>
  nehaFeatures.statistics ? invoke("get_raid_progression_range", { criteria }) : noStatistics();

export const getRaidProgressionStatistics = (criteria: RaidProgressionCriteria): Promise<RaidProgressionStatistics> =>
  nehaFeatures.statistics ? invoke("get_raid_progression_statistics", { criteria }) : noStatistics();

export interface PersonalBestCriteria {
  localPlayer: string;
  bosses: string[];
  difficulty: string;
  isSupport: boolean;
  bossOnlyDamage: boolean;
  bossMaxHpMin?: number;
  bossMaxHpMax?: number;
}

export const getPersonalBest = (criteria: PersonalBestCriteria): Promise<PersonalBest | null> =>
  nehaFeatures.personalBest ? invoke("get_personal_best", { criteria }) : Promise.resolve(null);

export interface SyncArgs {
  encounter: number;
  upstream: string;
  failed: boolean;
}

export const sync = (args: SyncArgs): Promise<void> =>
  nehaFeatures.logUpload ? invoke("sync", { ...args }) : Promise.resolve();

export type DeleteEncountersArgs =
  | {
      type: "all";
      keepFavorites: boolean;
    }
  | {
      type: "ids";
      ids: number[];
    }
  | {
      type: "uncleared";
      keepFavorites: boolean;
    }
  | {
      type: "duration";
      keepFavorites: boolean;
      minDuration: number;
    }
  | {
      type: "before";
      keepFavorites: boolean;
      before: number;
    };

export const deleteEncounters = (args: DeleteEncountersArgs): Promise<void> => {
  if (!nehaFeatures.savedFights) return Promise.resolve();

  switch (args.type) {
    case "all":
      return invoke("delete_all_encounters", args);
    case "ids":
      return invoke("delete_encounters", args);
    case "uncleared":
      return invoke("delete_all_uncleared_encounters", args);
    case "duration":
      return invoke("delete_encounters_below_min_duration", args);
    case "before":
      return invoke("delete_encounters_before", args);
  }

  return Promise.resolve();
};

export const deleteEncounter = (id: string): Promise<void> =>
  nehaFeatures.savedFights ? invoke("delete_encounter", { id }) : Promise.resolve();

export const setBlur = (enabled: boolean): Promise<void> => {
  if (!nehaFeatures.windowBlur) {
    return Promise.resolve();
  }

  if (enabled) {
    return invoke("enable_blur");
  }

  return invoke("disable_blur");
};

export const relaunchApp = async () => {
  if (nehaFeatures.captureDriver) {
    await invoke("unload_driver");
    await invoke("remove_driver");
  }
  await relaunch();
};

export const getSyncCandidates = (forceResync: boolean): Promise<number[]> =>
  nehaFeatures.logUpload ? invoke("get_sync_candidates", { forceResync }) : Promise.resolve([]);

export const loadEncounter = async (id: string): Promise<Encounter> => {
  if (!nehaFeatures.savedFights) throw new Error("Saved fights are not available in this build.");
  return toSavedEncounter(await invoke<NehaSavedFight>("load_encounter", { id }));
};

export const getLastEncounterVersion = (): Promise<string | null> => Promise.resolve(null);

export const toggleMeterPause = async (): Promise<void> => {
  const paused = await invoke<boolean>("toggle_pause");
  await emit("toggle-meter-pause", paused);
};

export const saveRequest = (): Promise<void> => emit("save-request");

export const resetRequest = async (): Promise<void> => {
  const snapshot = await invoke<NehaSnapshot>("reset_meter");
  await emit("reset-encounter");
  await emit("encounter-update", snapshot);
};

// Resolves to null when the backend has no such command or capture is not running.
export const getCaptureDiagnostics = (): Promise<NehaCaptureDiagnostics | null> =>
  invoke<NehaCaptureDiagnostics | null>("get_capture_diagnostics").catch(() => null);

export const getLocalPlayerName = (): Promise<string | null> =>
  invoke<NehaSnapshot>("get_snapshot")
    .then((snapshot) => snapshot.local_player ?? null)
    .catch(() => null);

export const getDummySettings = (): Promise<NehaDummySettings> => invoke("get_dummy_settings");

export const getDummyRecords = (): Promise<NehaDummyRecords> => invoke("get_dummy_records");

export const setDummyAuto = (enabled: boolean): Promise<NehaDummySettings> => invoke("set_dummy_auto", { enabled });

export const setDummyRunLength = (seconds: NehaDummyLength): Promise<NehaDummySettings> =>
  invoke("set_dummy_run_length", { seconds });

export const setDummyLabel = (label: string): Promise<NehaDummySettings> => invoke("set_dummy_label", { label });

// The backend does not announce a change of these settings, so the window that made it tells the others.
export const emitDummySettings = (settings: NehaDummySettings): Promise<void> => emit("dummy-settings", settings);

export const onDummySettings = (handler: (settings: NehaDummySettings) => void) =>
  listen<NehaDummySettings>("dummy-settings", (event) => handler(event.payload));

export const emitDetailsRequest = (): Promise<void> => emit("emit-details-request");

export const setBossOnlyDamage = (enabled: boolean): Promise<void> => emit("boss-only-damage-request", enabled);

export const onLatestEncounter = (handler: (event: { payload?: unknown }) => void) =>
  listen("show-latest-encounter", handler);

export const onRedirectUrl = (handler: (event: any) => void) => listen("redirect-url", handler);

export const onIdentityUpdate = (handler: (event: IdentityEvent) => void) =>
  listen<IdentityEvent>("identity-update", (event) =>
    handler({
      ...event.payload,
      timestamp: +Date.now()
    })
  );

// The backend only emits when a hit arrives, so a window that loads between hits (or after
// a replay finished) asks for the current state once.
const listenSnapshots = async (handler: (snapshot: NehaSnapshot) => void) => {
  const unlisten = await listen<NehaSnapshot>("encounter-update", (event) => handler(event.payload));
  invoke<NehaSnapshot>("get_snapshot")
    .then((snapshot) => {
      if (snapshot.status === "active") handler(snapshot);
    })
    .catch((error) => console.warn("get_snapshot failed", error));
  return unlisten;
};

export const onEncounterUpdate = (handler: (event: EncounterEvent) => void) =>
  listenSnapshots((snapshot) => {
    handler({ event: "encounter-update", payload: toUpstreamEncounter(snapshot) });
  });

const isRunning = (snapshot: NehaSnapshot) => snapshot.status === "active" && !snapshot.ended;

// Fires without converting the snapshot, for listeners that only care that combat is happening.
// The snapshot that closes an encounter arrives a minute after the last hit and is not combat.
export const onCombatActivity = (handler: () => void) =>
  listen<NehaSnapshot>("encounter-update", (event) => {
    if (!event.payload.ended) handler();
  });

export const onPartyUpdate = (handler: (event: PartyEvent) => void) => listen("party-update", handler);

export const onInvalidDamage = (handler: () => void) => listen("invalid-damage", handler);

export const onZoneChange = (handler: (event: ZoneChangeEvent) => void) => listen("zone-change", handler);

// Derived from snapshots instead of a one-shot event, so a window that starts listening
// mid-fight still learns the encounter is running and advances its timer.
export const onRaidStart = (handler: () => void) => {
  let active = false;
  return listenSnapshots((snapshot) => {
    const nowActive = isRunning(snapshot);
    if (nowActive && !active) handler();
    active = nowActive;
  });
};

export const onResetEncounter = (handler: () => void) => listen("reset-encounter", handler);

export const onToggleMeterPause = (handler: () => void) => listen("toggle-meter-pause", handler);

export const onSaveEncounter = (handler: () => void) => listen("save-encounter", handler);

// The end of an encounter travels on the snapshot instead of a one-shot event, so a window
// that loads after the fight still learns it is over. Code 0 is an end without a toast.
export const onPhaseTransition = (handler: (event: { payload: number }) => void) => {
  let ended = false;
  return listenSnapshots((snapshot) => {
    if (snapshot.ended && !ended) handler({ payload: 0 });
    ended = snapshot.ended;
  });
};

export const onAdmin = (handler: () => void) => listen("admin", handler);

export const onClearEncounter = (handler: (event: { payload?: unknown }) => void) =>
  listen("clear-encounter", handler);

export const onEncountersDeleted = (handler: () => void) => listen("encounters-deleted", handler);

// One was saved, by itself or on request, or some were deleted. The payloads are not read,
// so a backend that sends none is as good as one that does.
export const onSavedFightsChange = async (handler: () => void) => {
  const events = ["clear-encounter", "save-encounter", "encounters-deleted"];
  const unlisten = await Promise.all(events.map((event) => listen(event, () => handler())));
  return () => unlisten.forEach((stop) => stop());
};

export const onBannedEvent = (handler: () => void) => listen("banned-event", handler);
