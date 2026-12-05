import {
  openMostRecentEncounter,
  resetRequest,
  saveRequest,
  emitClickthrough,
  setClickthrough,
  toggleMeterPause,
  toggleWindow,
  Window
} from "#lib/api.ts";
import { misc, settings } from "#lib/stores.svelte.ts";
import { register, unregisterAll } from "@tauri-apps/plugin-global-shortcut";

export type Shortcut = {
  name: string;
  action: () => void | Promise<void>;
};
export const shortcuts: Record<string, Shortcut> = {
  hideMeter: {
    name: "Hide Meter",
    action: () => toggleWindow(Window.Meter)
  },
  showLogs: {
    name: "Show Logs",
    action: () => toggleWindow(Window.Logs)
  },
  showLatestEncounter: {
    name: "Show Latest Encounter",
    action: () => openMostRecentEncounter()
  },
  resetSession: {
    name: "Reset Session",
    action: () => resetRequest()
  },
  pauseSession: {
    name: "Pause Session",
    action: () => toggleMeterPause()
  },
  manualSave: {
    name: "Manual Save",
    action: () => saveRequest()
  },
  disableClickthrough: {
    name: "Toggle Clickthrough",
    action: async () => {
      await setClickthrough(!misc.clickthrough);
      misc.clickthrough = !misc.clickthrough;
      await emitClickthrough(misc.clickthrough);
    }
  }
};

export async function registerShortcuts() {
  if (misc.modifyingShortcuts) return;
  try {
    await unregisterAll();
  } catch (error) {
    console.error("shortcuts: unregister failed:", error);
    return;
  }
  for (const [key, { name, action }] of Object.entries(shortcuts)) {
    const shortcut = settings.app.shortcuts[key as keyof typeof settings.app.shortcuts];
    if (!shortcut) continue;
    // One combo held by another program must not keep the others from registering.
    try {
      await register(shortcut, (event) => {
        if (event.state === "Pressed") {
          action();
        }
      });
      console.info(`shortcuts: ${name} on ${shortcut}`);
    } catch (error) {
      console.error(`shortcuts: ${name} on ${shortcut} failed:`, error);
    }
  }
}
