export type FightKind = "all" | "bosses" | "dummy";

export const fightKinds: { kind: FightKind; label: string }[] = [
  { kind: "all", label: "All fights" },
  { kind: "bosses", label: "Bosses only" },
  { kind: "dummy", label: "Training dummy" }
];

export const dummyTag = "Training dummy";

/** The backend searches from this many characters on; a shorter text is not sent. */
export const minSearchLength = 3;

export const noSavedFightsTitle = "No saved fights yet";
export const noSavedFightsText =
  "Boss fights and Training Scarecrow runs are saved here automatically. " +
  "Fights on regular monsters stay on the meter and are not saved.";

export const favoriteOffTooltip =
  "Add to favorites. The cleanup in the settings leaves favorites alone while Keep favorites is on.";
export const favoriteOnTooltip = "Favorite. Click to remove it from your favorites.";

export interface FightResult {
  kind: "kill" | "wipe";
  label: string;
  tooltip: string | null;
}

/** Health left as the list shows it: one decimal under 10%, whole percent from there. */
export function hpLeft(percent: number): string {
  const clamped = Math.min(Math.max(percent, 0), 100);
  return `${clamped < 10 ? clamped.toFixed(1) : Math.round(clamped)}%`;
}

/** Kill or Wipe of a boss fight; null for a training dummy run, which is neither. */
export function fightResult(fight: {
  cleared: boolean;
  dummy?: boolean;
  bossHpPct?: number | null;
}): FightResult | null {
  if (fight.dummy) return null;
  if (fight.cleared) return { kind: "kill", label: "Kill", tooltip: null };
  if (fight.bossHpPct == null) return { kind: "wipe", label: "Wipe", tooltip: null };
  const left = hpLeft(fight.bossHpPct);
  return { kind: "wipe", label: `Wipe · ${left}`, tooltip: `The boss had ${left} HP left` };
}

export type FightSort = "id" | "my_dps" | "duration";

export interface FightFilter {
  search: string;
  page: number;
  kind: FightKind;
  bosses: Iterable<string>;
  favorite: boolean;
  cleared: boolean;
  sort: FightSort;
  order: "asc" | "desc";
  /** Name of the character whose fights are listed; empty for every character. */
  localPlayer: string;
  /** Seconds. */
  minDuration: number;
}

export interface FightCriteria {
  page: number;
  pageSize: number;
  search: string;
  filter: {
    minDuration: number;
    bosses: string[];
    cleared: boolean;
    favorite: boolean;
    difficulty: string;
    sort: FightSort;
    order: "asc" | "desc";
    raidsOnly: boolean;
    localPlayer: string;
    dummy?: boolean;
  };
}

export function fightCriteria(filter: FightFilter, options: { pageSize: number; raidsOnly: boolean }): FightCriteria {
  const dummy = filter.kind === "dummy";
  return {
    page: filter.page,
    pageSize: options.pageSize,
    search: filter.search.trim().length >= minSearchLength ? filter.search.trim() : "",
    filter: {
      minDuration: filter.minDuration,
      // A dummy has no boss name to pick and no difficulty, so neither may narrow its own view.
      bosses: dummy ? [] : [...filter.bosses],
      cleared: filter.cleared,
      favorite: filter.favorite,
      difficulty: "",
      sort: filter.sort,
      order: filter.order,
      // To the backend this means "not a training dummy run", and a false dummy filter means
      // no filter, so the three views are told apart by these two together.
      raidsOnly: dummy ? false : filter.kind === "bosses" || options.raidsOnly,
      localPlayer: filter.localPlayer,
      ...(dummy ? { dummy } : {})
    }
  };
}

/** The same question asked for its total alone. */
function countOnly(criteria: FightCriteria, filter: Partial<FightCriteria["filter"]>): FightCriteria {
  return { ...criteria, page: 1, pageSize: 1, filter: { ...criteria.filter, ...filter } };
}

/**
 * The list without the two display settings; null when neither is hiding anything. Leaving
 * dummy runs out by choosing "Bosses only" is a filter, not a setting, and stays.
 */
export function withoutDisplaySettings(criteria: FightCriteria, kind: FightKind): FightCriteria | null {
  const raidsOnly = kind === "bosses";
  if (criteria.filter.minDuration <= 0 && criteria.filter.raidsOnly === raidsOnly) return null;
  return countOnly(criteria, { minDuration: 0, raidsOnly });
}

/**
 * The same list with the other choice of characters, to count the fights of the characters
 * not being played; null when the character being played is not known.
 */
export function otherCharacterChoice(criteria: FightCriteria, localPlayer: string | null): FightCriteria | null {
  if (!localPlayer) return null;
  return countOnly(criteria, { localPlayer: criteria.filter.localPlayer ? "" : localPlayer });
}

/** True when anything but the display settings narrows the list. */
export function isFiltered(filter: Pick<FightFilter, "search" | "kind" | "bosses" | "favorite" | "cleared">): boolean {
  return (
    filter.search.trim().length >= minSearchLength ||
    filter.kind !== "all" ||
    filter.favorite ||
    filter.cleared ||
    [...filter.bosses].length > 0
  );
}

/** The newest saved fight, whatever the list is filtered by. */
export const newestFightCriteria: FightCriteria = {
  page: 1,
  pageSize: 1,
  search: "",
  filter: {
    minDuration: 0,
    bosses: [],
    cleared: false,
    favorite: false,
    difficulty: "",
    sort: "id",
    order: "desc",
    raidsOnly: false,
    localPlayer: ""
  }
};

/** Says which display settings keep fights out of the list; null when none is hidden. */
export function hiddenFightsNotice(
  hidden: number,
  settings: { minDuration: number; raidsOnly: boolean }
): string | null {
  if (hidden <= 0) return null;
  const by = [
    settings.minDuration > 0 ? `Minimum Encounter Duration (${settings.minDuration} s)` : "",
    settings.raidsOnly ? "Show Raids Only" : ""
  ].filter(Boolean);
  if (!by.length) return null;
  const fights = hidden === 1 ? "1 more fight is" : `${hidden.toLocaleString()} more fights are`;
  return `${fights} hidden by ${by.join(" and ")}.`;
}

/** Boss names of the fights given, without the training dummy, sorted. */
export function bossNames(fights: Iterable<{ bossName: string; dummy?: boolean }>): string[] {
  const names = new Set<string>();
  for (const fight of fights) {
    if (!fight.dummy && fight.bossName) names.add(fight.bossName);
  }
  return [...names].sort((a, b) => a.localeCompare(b));
}
