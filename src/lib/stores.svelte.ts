import { browser } from "$app/env";
import { invoke } from "@tauri-apps/api/core";
import type { Update } from "@tauri-apps/plugin-updater";
import { time } from "echarts/core";
import MarkdownIt from "markdown-it";
import { SvelteSet } from "svelte/reactivity";
import { readable } from "svelte/store";

import { saveSettings } from "./api";
import { defaultAion2ClassColors, migrateClassColors } from "./neha/classes";
import { defaultSettings, mergeSettings, mergeWithDefaultSettings, type AppSettings } from "./settings";
import type { NinevehConnectionInfo } from "./types";

export { defaultSettings, mergeSettings, mergeWithDefaultSettings };

class Settings {
  app = $state(structuredClone(defaultSettings));
  sync = $state(syncSettings);
  classColors = $state<Record<string, string>>(defaultClassColors);
  version = $state("");
  lockUpdate = false;

  constructor() {
    if (!browser) return;

    if (localStorage) {
      const updateSettings = (settings: string | null, init = false) => {
        this.lockUpdate = true;
        if (settings) {
          try {
            const settingsFromStorage = JSON.parse(settings) as AppSettings;
            mergeSettings(this.app, settingsFromStorage);
            if (!init) {
              saveSettings(this.app);
            }
          } catch (e) {
            console.error(e);
          }
        }
        this.lockUpdate = false;
      };

      const updateClassColors = (classColors: string | null) => {
        this.lockUpdate = true;
        if (classColors) {
          try {
            const colors = migrateClassColors(JSON.parse(classColors));
            for (const [key, value] of Object.entries(colors)) {
              if (typeof value === "string" && Object.hasOwn(this.classColors, key)) {
                this.classColors[key] = value;
              }
            }
          } catch (e) {}
        }
        this.lockUpdate = false;
      };

      const updateSyncSettings = (settings: string | null) => {
        this.lockUpdate = true;
        if (settings) {
          try {
            const syncSettings = JSON.parse(settings) as SyncSettings;
            mergeSettings(this.sync, syncSettings);
          } catch (e) {}
        }
        this.lockUpdate = false;
      };

      const updateVersion = async (newVersion: string | null) => {
        this.lockUpdate = true;
        if (newVersion) {
          this.version = newVersion;
        }
        this.lockUpdate = false;
      };

      updateSettings(localStorage.getItem("appSettings"), true);
      // The time to kill had no boss to work with before, so a stored "off" is the old
      // default and not a choice. It is turned on once; turning it off later sticks.
      if (!localStorage.getItem("timeToKillOffered")) {
        this.app.meter.showTimeUntilKill = true;
        localStorage.setItem("timeToKillOffered", "1");
      }
      // Skill uses were not sent before, so a stored "off" for casts and casts per minute
      // is the old default and not a choice. Turned on once; turning them off later sticks.
      if (!localStorage.getItem("skillUsesOffered")) {
        this.app.meter.breakdown.casts = true;
        this.app.meter.breakdown.cpm = true;
        localStorage.setItem("skillUsesOffered", "1");
      }
      // Deaths and stagger were not sent before, so a stored "off" is the old default and not
      // a choice. Turned on once; turning them off later sticks.
      if (!localStorage.getItem("deathsStaggerOffered")) {
        this.app.meter.deathTime = true;
        this.app.meter.stagger = true;
        localStorage.setItem("deathsStaggerOffered", "1");
      }
      // "buff" was the support buff summary of the mini meter, which is gone.
      if (this.app.mini.info === "buff") {
        this.app.mini.info = "damage";
      }
      updateClassColors(localStorage.getItem("classColors"));
      updateSyncSettings(localStorage.getItem("syncSettings"));
      updateVersion(localStorage.getItem("version"));

      $effect.root(() => {
        $effect(() => {
          if (this.lockUpdate) return;
          localStorage.setItem("appSettings", JSON.stringify(this.app));
        });
        $effect(() => {
          if (this.lockUpdate) return;
          localStorage.setItem("classColors", JSON.stringify(this.classColors));
        });
        $effect(() => {
          if (this.lockUpdate) return;
          localStorage.setItem("syncSettings", JSON.stringify(this.sync));
        });
        $effect(() => {
          if (this.lockUpdate) return;
          localStorage.setItem("version", this.version);
        });
      });

      window.addEventListener("storage", (e) => {
        if (this.lockUpdate) return;
        const { key, newValue, storageArea } = e;
        if (storageArea !== localStorage) return;
        if (key === "appSettings") updateSettings(newValue);
        else if (key === "classColors") updateClassColors(newValue);
        else if (key === "syncSettings") updateSyncSettings(newValue);
        else if (key === "version") updateVersion(newValue);
        else return;
      });
    } else {
      console.warn("localStorage not available?");
    }
  }
}

export type sortColumns = "id" | "my_dps" | "duration" | "my_ndps";
export type sortOrder = "asc" | "desc";

export class EncounterFilter {
  search = $state("");
  page = $state(1);
  bosses = $state(new SvelteSet<string>());
  encounters = $state(new SvelteSet<string>());
  favorite = $state(false);
  cleared = $state(false);
  difficulty = $state("");
  sort: sortColumns = $state("id");
  order: sortOrder = $state("desc");
  localPlayer = $state("");
  minDuration = $derived(settings.app.logs.minEncounterDuration);

  reset() {
    this.search = "";
    this.page = 1;
    this.bosses = new SvelteSet();
    this.encounters = new SvelteSet();
    this.favorite = false;
    this.cleared = false;
    this.difficulty = "";
    this.sort = "id";
    this.order = "desc";
    this.localPlayer = "";
  }
}

export type SyncSettings = typeof syncSettings;
export const syncSettings = {
  accessToken: "",
  validToken: false,
  auto: false,
  visibility: "0"
};

export const defaultClassColors: Record<string, string> = {
  Local: "#D8B4FE",
  ...defaultAion2ClassColors
};

export class Misc {
  liveConnectionListening = $state(false);
  raidInProgress = $state(false);
  reset = $state(false);
  paused = $state(false);
  missingInfo = $state(false);
  clickthrough = $state(false);
  modifyingShortcuts = $state(false);
  dummyPanel = $state(false);
}

export class SyncProgress {
  syncing = $state(false);
  uploaded = $state(0);
  total = $state(0);
  message = $state("");
  stop = $state(false);
}

export class SkillCastInfo {
  skillId = $state(0);
  cast = $state(0);
}

export class UpdateInfo {
  available = $state(false);
  isBeta = $state(false);
  manifest: Update | { body?: string } | undefined = $state(undefined);
}

export class Nineveh {
  connections: NinevehConnectionInfo[] = $state([]);
}

export const settings = new Settings();
export const encounterFilter = new EncounterFilter();
export const misc = new Misc();
export const syncProgress = new SyncProgress();
export const focusedCast = new SkillCastInfo();
export const screenshot = (() => {
  let state = $state(false);
  return {
    get state() {
      return state;
    },
    take() {
      state = true;
    },
    done() {
      state = false;
    }
  };
})();
export const updateInfo = new UpdateInfo();
export const nineveh = new Nineveh();

const md = new MarkdownIt({
  html: true
});

// Remember the old renderer if overridden, or proxy to the default renderer.
const defaultRender =
  md.renderer.rules.link_open ||
  function (tokens, idx, options, env, self) {
    return self.renderToken(tokens, idx, options);
  };

md.renderer.rules.link_open = function (tokens, idx, options, env, self) {
  // Add a new `target` attribute, or replace the value of the existing one.
  tokens[idx].attrSet("target", "_blank");

  // Pass the token to the default renderer.
  return defaultRender(tokens, idx, options, env, self);
};

export const markdownIt = md;
