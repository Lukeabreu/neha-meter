import { combatShowLeft, isFighting } from "#lib/neha/combatShow.ts";
import type { Encounter } from "#lib/types.ts";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";

/**
 * Hides this window outside fights while `active()` holds, and shows it again when a fight
 * starts. Only a window it hid is shown back, so one the user hid stays hidden.
 * Call during component setup.
 */
export function combatOnlyWindow(active: () => boolean, encounter: () => Encounter | undefined) {
  const appWindow = getCurrentWebviewWindow();
  let lastFightAt: number | undefined;
  let hidden = false;

  const setHidden = (hide: boolean) => {
    if (hidden === hide) return;
    hidden = hide;
    if (hide) appWindow.hide();
    else appWindow.show();
  };

  $effect(() => {
    const fighting = isFighting(encounter());
    if (fighting) lastFightAt = Date.now();
    if (!active()) {
      setHidden(false);
      return;
    }
    const left = combatShowLeft(fighting, lastFightAt, Date.now());
    if (left > 0) setHidden(false);
    if (left === Infinity) return;
    const id = setTimeout(() => setHidden(true), left);
    return () => clearTimeout(id);
  });
}
