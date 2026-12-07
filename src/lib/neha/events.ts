export type EventId = "rift" | "shugo" | "raid" | "battlefield" | "reset";
export type EventRegion = 1 | 2 | 3 | 4 | 5;

export interface EventDefinition {
  id: EventId;
  name: string;
  color: string;
  everyH: number;
  offsetUtcMin: number;
  openMin: number;
  entry?: boolean;
  reset?: boolean;
  soonMin?: number;
  tzByRegion?: Partial<Record<EventRegion, string>>;
  windowsByRegion?: Partial<Record<EventRegion, [number, number][]>>;
}

export interface EventState {
  open: boolean;
  left: number;
  unknown: boolean;
  unknownRegion: boolean;
}

export const EVENTS: EventDefinition[] = [
  {
    id: "rift",
    name: "Spacetime Rift",
    color: "#b794f6",
    everyH: 3,
    offsetUtcMin: 0,
    openMin: 10,
    tzByRegion: {
      1: "America/New_York",
      2: "America/Los_Angeles",
      3: "Europe/Berlin",
      4: "America/Sao_Paulo",
      5: "Asia/Seoul"
    },
    windowsByRegion: Object.fromEntries(
      [1, 2, 3, 4, 5].map((region) => [
        region,
        Array.from({ length: 8 }, (_, index) => [120 + 180 * index, 130 + 180 * index])
      ])
    ) as Record<EventRegion, [number, number][]>
  },
  { id: "shugo", name: "Shugo Festival", color: "#7dd3fc", everyH: 1, offsetUtcMin: 0, openMin: 3, entry: true },
  { id: "raid", name: "Dimensional Invasion", color: "#facc15", everyH: 1, offsetUtcMin: 30, openMin: 0 },
  {
    id: "battlefield",
    name: "Arena of Tactics (10v10)",
    color: "#f87171",
    everyH: 24,
    offsetUtcMin: 0,
    openMin: 0,
    tzByRegion: {
      1: "America/New_York",
      2: "America/Los_Angeles",
      3: "Europe/Berlin",
      4: "America/Sao_Paulo",
      5: "Asia/Seoul"
    },
    windowsByRegion: {
      1: [
        [660, 840],
        [1140, 1260]
      ],
      2: [
        [660, 840],
        [1140, 1260]
      ],
      3: [
        [660, 840],
        [1140, 1260]
      ],
      4: [
        [660, 840],
        [1140, 1260]
      ],
      5: [
        [660, 840],
        [1140, 1260]
      ]
    }
  },
  {
    id: "reset",
    name: "Daily reset",
    color: "#86efac",
    everyH: 24,
    offsetUtcMin: 420,
    openMin: 0,
    soonMin: 60,
    reset: true
  }
];

export function eventRegion(configured = 0): EventRegion {
  if (configured >= 1 && configured <= 5) return configured as EventRegion;
  const zone = Intl.DateTimeFormat().resolvedOptions().timeZone;
  const zones: Record<string, EventRegion> = {
    "America/New_York": 1,
    "America/Los_Angeles": 2,
    "Europe/Berlin": 3,
    "America/Sao_Paulo": 4,
    "Asia/Seoul": 5
  };
  return zones[zone] ?? 4;
}

export function tzWindow(windows: [number, number][], timeZone: string, now = Date.now()) {
  const formatter = new Intl.DateTimeFormat("en-GB", {
    timeZone,
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
    hourCycle: "h23"
  });
  const minutes = (timestamp: number) => {
    const [hour, minute, second] = formatter.format(timestamp).split(":").map(Number);
    return hour * 60 + minute + second / 60;
  };
  const current = minutes(now);
  const fromTarget = (target: number) => {
    const initial = (target - current) * 60_000;
    const adjustment = ((((target - minutes(now + initial)) % 1440) + 2160) % 1440) - 720;
    return adjustment && Math.abs(minutes(now + initial + adjustment * 60_000) - (target % 1440)) < 0.02
      ? initial + adjustment * 60_000
      : initial;
  };
  const active = windows.find(([start, end]) => current >= start && current < end);
  if (active) return { open: true, left: fromTarget(active[1]) };
  const next = windows.map(([start]) => (start > current ? start : start + 1440));
  return { open: false, left: fromTarget(Math.min(...next)) };
}

export function eventState(definition: EventDefinition, now: number, region: EventRegion): EventState {
  const timeZone = definition.tzByRegion?.[region];
  const unknownRegion = Boolean(definition.tzByRegion && !timeZone);
  const period = definition.everyH * 3_600_000;
  const elapsed = (((now - definition.offsetUtcMin * 60_000) % period) + period) % period;
  const windows = definition.windowsByRegion?.[region];
  const windowState = windows && timeZone ? tzWindow(windows, timeZone, now) : null;
  const open = unknownRegion ? false : windowState ? windowState.open : elapsed < definition.openMin * 60_000;
  const left = unknownRegion
    ? Number.POSITIVE_INFINITY
    : windowState
      ? windowState.left
      : open
        ? definition.openMin * 60_000 - elapsed
        : period - elapsed;
  return { open, left, unknown: unknownRegion, unknownRegion };
}

export function untilText(milliseconds: number) {
  const minutes = Math.ceil(milliseconds / 60_000);
  return minutes < 60 ? `${minutes}m` : `${Math.floor(minutes / 60)}h ${minutes % 60}m`;
}

export function shouldShowEvent(upcomingOnly: boolean, keep: boolean, open: boolean, left: number, upcomingMin = 5) {
  return !upcomingOnly || keep || open || left <= upcomingMin * 60_000;
}

export function eventSoundTransition(
  previousLeft: number | undefined,
  previousOpen: boolean | undefined,
  reset: boolean,
  open: boolean,
  left: number,
  unknown: boolean,
  warningMin: number
) {
  const minutes = Math.ceil(left / 60_000);
  return {
    ring: !unknown && previousLeft !== undefined && (reset ? left > previousLeft : open && !previousOpen),
    tick:
      !unknown &&
      previousLeft !== undefined &&
      !open &&
      previousLeft > left &&
      minutes <= warningMin &&
      minutes < Math.ceil(previousLeft / 60_000)
  };
}

export function eventStatus(definition: EventDefinition, state: EventState) {
  if (state.unknownRegion) return "not available for this region yet";
  if (state.unknown) return "timer unavailable";
  if (definition.reset) return `resets in ${untilText(state.left)}`;
  if (state.open) return `${definition.entry ? "entry open" : "open"} · ${untilText(state.left)} left`;
  return `opens in ${untilText(state.left)}`;
}
