export type FontScale = "0" | "1" | "2" | "3";

export interface DisplayFlags {
  damage: boolean;
  ndmg: boolean;
  rdmg: boolean;
  dps: boolean;
  ndps: boolean;
  rdps: boolean;
  unbuffedDamage: boolean;
  unbuffedDps: boolean;
  damagePercent: boolean;
  critRate: boolean;
  critDmg: boolean;
  frontAtk: boolean;
  backAtk: boolean;
  perfectRate: boolean;
  doubleRate: boolean;
  supportContrib: boolean;
  rdpsContrib: boolean;
}

export interface BreakdownBase extends DisplayFlags {
  avgDamage: boolean;
  maxDamage: boolean;
  casts: boolean;
  interrupts: boolean;
  cpm: boolean;
  interval: boolean;
  hits: boolean;
  hpm: boolean;
  parriedRate: boolean;
  evadedRate: boolean;
  multiRate: boolean;
  extraHits: boolean;
  dot: boolean;
}

export interface MeterBreakdown extends BreakdownBase {}

export interface LogsBreakdown extends BreakdownBase {
  adjustedCritRate: boolean;
}

export interface GeneralSettings {
  startLoaOnStart: boolean;
  lowPerformanceMode: boolean;
  oledFade: boolean;
  oledShift: boolean;
  showNames: boolean;
  showGearScore: boolean;
  hideNames: boolean;
  showEsther: boolean;
  hideLogo: boolean;
  showDate: boolean;
  showDifficulty: boolean;
  showGate: boolean;
  showDetails: boolean;
  showShields: boolean;
  showTanked: boolean;
  showBosses: boolean;
  showRaidsOnly: boolean;
  splitLines: boolean;
  underlineHovered: boolean;
  accentColor: string;
  autoIface: boolean;
  port: number;
  blur: boolean;
  blurWin11: boolean;
  isWin11: boolean;
  transparent: boolean;
  scale: FontScale;
  logScale: FontScale;
  alwaysOnTop: boolean;
  bossOnlyDamage: boolean;
  keepFavorites: boolean;
  hideMeterOnStart: boolean;
  hideLogsOnStart: boolean;
  constantLocalPlayerColor: boolean;
  startOnBoot: boolean;
  logsPerPage: number;
  experimentalFeatures: boolean;
  mini: boolean;
  miniEdit: boolean;
  autoShow: boolean;
  autoHideDelay: number;
  betaChannel: boolean;
  exitlagCompat: boolean;
}

export interface Shortcuts {
  hideMeter: string;
  showLogs: string;
  showLatestEncounter: string;
  resetSession: string;
  pauseSession: string;
  manualSave: string;
  disableClickthrough: string;
  tabDps: string;
  tabParty: string;
  tabSelf: string;
  tabTank: string;
  tabBoss: string;
  tabDetails: string;
}

export interface CommonSettings extends DisplayFlags {
  splitPartyBuffs: boolean;
  profileShortcut: boolean;
  incapacitatedTime: boolean;
  deathTime: boolean;
  counters: boolean;
  skillInterrupts: boolean;
  positionalDmgPercent: boolean;
  stagger: boolean;
  rolledCritRate: boolean;
  hps: boolean;
}

export interface MeterSettings extends CommonSettings {
  bossInfo: boolean;
  bossHpBar: boolean;
  splitBossHpBar: boolean;
  showTimeUntilKill: boolean;
  showBossPace: boolean;
  showEnrage: boolean;
  showStagger: boolean;
  personalBest: boolean;
  showClassColors: boolean;
  pinSelfParty: boolean;
  pinSelf: boolean;
  dimDead: boolean;
  fullNumbers: boolean;
  /** Rows the live meter lists; 0 lists everyone. */
  maxRows: number;
  /** Opacity of the live and mini meter windows, 0.2 to 1. */
  opacity: number;
  rankNumbers: boolean;
  onlySelf: boolean;
  firstAtBottom: boolean;
  /** Opacity of the live meter while clicks pass through it, 0.2 to 1. */
  lockedOpacity: number;
  /** Hides the header, boss bar and tabs during a fight until the pointer is over the meter. */
  focusMode: boolean;
  /** Only the rows, always. */
  minimal: boolean;
  /** A button in the live meter's header that copies the list on screen as text. */
  copyButton: boolean;
  showPing: boolean;
  showFps: boolean;
  showEnergy: boolean;
  showEvents: boolean;
  hiddenEvents: string[];
  eventCountdown: boolean;
  eventUpcomingMin: number;
  eventRegion: number;
  eventSound: boolean;
  eventSoundVolume: number;
  soundAway: boolean;
  soundWarnMin: number;
  alertSound: "wood" | "bell" | "shimmer" | "ping" | "pluck" | "found";
  /** Hides the live and mini meter outside fights, 10 s after the last one. */
  combatOnly: boolean;
  /** Strength of the background behind the rows, 0 to 1; text and bars keep their colour. */
  background: number;
  font: "default" | "system" | "mono";
  barHeight: "compact" | "normal" | "tall";
  breakdown: MeterBreakdown;
}

export interface LogsSettings extends CommonSettings {
  abbreviateHeader: boolean;
  splitPartyDamage: boolean;
  minEncounterDuration: number;
  breakdown: LogsBreakdown;
}

export interface MiniSettings {
  info: string;
  bossHpBar: boolean;
  previewPlayers: 4 | 8;
}

export interface BuffSettings {
  default: boolean;
}

export interface AppSettings {
  general: GeneralSettings;
  shortcuts: Shortcuts;
  meter: MeterSettings;
  logs: LogsSettings;
  mini: MiniSettings;
  buffs: BuffSettings;
}

export const defaultSettings: AppSettings = {
  general: {
    startLoaOnStart: false,
    lowPerformanceMode: false,
    oledFade: false,
    oledShift: false,
    showNames: true,
    showGearScore: true,
    hideNames: false,
    showEsther: true,
    hideLogo: false,
    showDate: true,
    showDifficulty: true,
    showGate: false,
    showDetails: true,
    showShields: true,
    showTanked: false,
    showBosses: false,
    showRaidsOnly: true,
    splitLines: true,
    underlineHovered: false,
    accentColor: "theme-purple",
    autoIface: true,
    port: 6040,
    blur: true,
    blurWin11: false,
    isWin11: false,
    transparent: true,
    scale: "1",
    logScale: "1",
    alwaysOnTop: true,
    bossOnlyDamage: true,
    keepFavorites: true,
    hideLogsOnStart: false,
    constantLocalPlayerColor: false,
    startOnBoot: false,
    hideMeterOnStart: false,
    logsPerPage: 10,
    experimentalFeatures: false,
    mini: false,
    miniEdit: true,
    autoShow: false,
    autoHideDelay: 5,
    betaChannel: false,
    exitlagCompat: false
  },
  shortcuts: {
    hideMeter: "Control+ArrowDown",
    showLogs: "Control+ArrowUp",
    showLatestEncounter: "",
    resetSession: "",
    pauseSession: "",
    manualSave: "",
    disableClickthrough: "",
    tabDps: "Ctrl+Shift+1",
    tabParty: "Ctrl+Shift+2",
    tabSelf: "Ctrl+Shift+3",
    tabTank: "Ctrl+Shift+4",
    tabBoss: "Ctrl+Shift+5",
    tabDetails: "Ctrl+Shift+6"
  },
  meter: {
    bossInfo: true,
    bossHpBar: true,
    splitBossHpBar: false,
    showTimeUntilKill: true,
    showBossPace: true,
    showEnrage: true,
    showStagger: true,
    personalBest: true,
    splitPartyBuffs: true,
    showClassColors: true,
    profileShortcut: false,
    damage: false,
    ndmg: false,
    rdmg: false,
    dps: true,
    ndps: false,
    rdps: false,
    unbuffedDamage: false,
    unbuffedDps: false,
    damagePercent: true,
    deathTime: true,
    incapacitatedTime: false,
    critRate: false,
    critDmg: false,
    frontAtk: false,
    backAtk: false,
    counters: false,
    skillInterrupts: false,
    pinSelfParty: false,
    pinSelf: false,
    dimDead: true,
    fullNumbers: false,
    maxRows: 0,
    opacity: 1,
    rankNumbers: false,
    onlySelf: false,
    firstAtBottom: false,
    lockedOpacity: 0.7,
    focusMode: false,
    minimal: false,
    copyButton: true,
    showPing: false,
    showFps: false,
    showEnergy: false,
    showEvents: true,
    hiddenEvents: [],
    eventCountdown: false,
    eventUpcomingMin: 0,
    eventRegion: 0,
    eventSound: false,
    eventSoundVolume: 50,
    soundAway: true,
    soundWarnMin: 0,
    alertSound: "wood",
    combatOnly: false,
    background: 1,
    font: "default",
    barHeight: "normal",
    positionalDmgPercent: true,
    perfectRate: false,
    doubleRate: false,
    supportContrib: false,
    rdpsContrib: false,
    stagger: true,
    rolledCritRate: false,
    hps: false,
    breakdown: {
      damage: true,
      ndmg: false,
      rdmg: false,
      dps: true,
      ndps: false,
      rdps: false,
      unbuffedDamage: false,
      unbuffedDps: false,
      damagePercent: true,
      critRate: true,
      critDmg: false,
      frontAtk: true,
      backAtk: true,
      avgDamage: true,
      maxDamage: true,
      casts: true,
      interrupts: false,
      cpm: true,
      interval: true,
      hits: true,
      hpm: true,
      perfectRate: true,
      doubleRate: true,
      parriedRate: true,
      evadedRate: true,
      multiRate: true,
      extraHits: false,
      dot: true,
      supportContrib: false,
      rdpsContrib: false
    }
  },
  mini: {
    info: "damage",
    bossHpBar: false,
    previewPlayers: 8
  },
  logs: {
    abbreviateHeader: false,
    splitPartyDamage: true,
    splitPartyBuffs: true,
    profileShortcut: true,
    damage: true,
    ndmg: false,
    rdmg: false,
    dps: true,
    ndps: true,
    rdps: true,
    unbuffedDamage: false,
    unbuffedDps: false,
    damagePercent: true,
    deathTime: true,
    incapacitatedTime: true,
    critRate: true,
    critDmg: false,
    frontAtk: true,
    backAtk: true,
    counters: true,
    skillInterrupts: true,
    minEncounterDuration: 30,
    positionalDmgPercent: true,
    perfectRate: true,
    doubleRate: false,
    supportContrib: false,
    rdpsContrib: true,
    stagger: true,
    rolledCritRate: false,
    hps: false,
    breakdown: {
      damage: true,
      ndmg: false,
      rdmg: false,
      dps: true,
      ndps: true,
      rdps: false,
      unbuffedDamage: false,
      unbuffedDps: false,
      damagePercent: true,
      critRate: true,
      adjustedCritRate: true,
      critDmg: false,
      frontAtk: true,
      backAtk: true,
      avgDamage: true,
      maxDamage: true,
      casts: true,
      interrupts: true,
      cpm: true,
      interval: true,
      hits: true,
      hpm: true,
      perfectRate: true,
      doubleRate: true,
      parriedRate: true,
      evadedRate: true,
      multiRate: true,
      extraHits: false,
      dot: true,
      supportContrib: false,
      rdpsContrib: false
    }
  },
  buffs: {
    default: true
  }
};

/**
 * Merge saved settings into a target defaults object in place.
 */
export const mergeSettings = (target: any, storageSettings: any) => {
  if (!storageSettings || typeof storageSettings !== "object") return;
  for (const key of Object.keys(storageSettings)) {
    if (key in target) {
      const value = storageSettings[key];
      if (value === undefined) continue;
      if (typeof value === "object" && value !== null && typeof target[key] === "object" && target[key] !== null) {
        mergeSettings(target[key], value);
      } else if (value !== null) {
        target[key] = value;
      }
    }
  }
};

export function mergeWithDefaultSettings(saved?: Record<string, unknown> | AppSettings | null): AppSettings {
  const merged = structuredClone(defaultSettings);
  if (saved) {
    mergeSettings(merged, saved);
  }
  return merged;
}
