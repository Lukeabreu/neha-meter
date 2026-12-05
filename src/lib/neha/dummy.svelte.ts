import {
  emitDummySettings,
  getDummyRecords,
  getDummySettings,
  onDummySettings,
  setDummyAuto,
  setDummyLabel,
  setDummyRunLength
} from "#lib/api.ts";

import type { NehaDummyLength, NehaDummyRecords, NehaDummySettings } from "./types";

const same = (a: NehaDummySettings | null, b: NehaDummySettings) =>
  a !== null && a.auto === b.auto && a.length_s === b.length_s && a.label === b.label;

/** The backend's training dummy settings and records, as this window last read them. */
class DummyRuns {
  settings: NehaDummySettings | null = $state(null);
  records: NehaDummyRecords | null = $state(null);

  /** Reads the settings and follows the changes other windows make. Resolves to the function that stops it. */
  async watch(): Promise<() => void> {
    const unlisten = await onDummySettings((settings) => {
      if (same(this.settings, settings)) return;
      this.settings = settings;
      void this.refreshRecords();
    });
    try {
      this.settings = await getDummySettings();
    } catch (error) {
      console.warn("get_dummy_settings failed", error);
    }
    return unlisten;
  }

  async refreshRecords() {
    try {
      this.records = await getDummyRecords();
    } catch (error) {
      console.warn("get_dummy_records failed", error);
    }
  }

  setAuto = (enabled: boolean) => this.#change(() => setDummyAuto(enabled));
  setLength = (seconds: NehaDummyLength) => this.#change(() => setDummyRunLength(seconds));
  setLabel = (label: string) => this.#change(() => setDummyLabel(label));

  async #change(command: () => Promise<NehaDummySettings>) {
    try {
      this.settings = await command();
      await emitDummySettings(this.settings);
      await this.refreshRecords();
    } catch (error) {
      console.warn("dummy settings change failed", error);
    }
  }
}

export const dummyRuns = new DummyRuns();
