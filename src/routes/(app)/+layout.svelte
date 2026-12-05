<script lang="ts">
  import { goto } from "$app/navigation";
  import { getSettings, loadEncounter, onClearEncounter, onLatestEncounter, onRedirectUrl, writeLog } from "#lib/api.ts";
  // import BetaWelcome from "#lib/components/BetaWelcome.svelte";
  import NinevehWelcome from "#lib/components/NinevehWelcome.svelte";
  import Toaster from "#lib/components/Toaster.svelte";
  import UpdateAvailable from "#lib/components/UpdateAvailable.svelte";
  import { nehaFeatures } from "#lib/neha/features.ts";
  import { mergeWithDefaultSettings } from "#lib/settings.ts";
  import { settings } from "#lib/stores.svelte.ts";
  import { checkForUpdate } from "#lib/utils.ts";
  import { registerShortcuts } from "#lib/utils/shortcuts.ts";
  import { uploadLog } from "#lib/utils/sync.ts";
  import { getVersion } from "@tauri-apps/api/app";
  import { type UnlistenFn } from "@tauri-apps/api/event";
  import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
  import { onDestroy, onMount } from "svelte";

  let { children }: { children?: import("svelte").Snippet } = $props();

  let events: Set<UnlistenFn> = new Set();

  $effect.pre(() => {
    settings.app.shortcuts.hideMeter;
    settings.app.shortcuts.showLogs;
    settings.app.shortcuts.showLatestEncounter;
    settings.app.shortcuts.resetSession;
    settings.app.shortcuts.pauseSession;
    settings.app.shortcuts.manualSave;
    settings.app.shortcuts.disableClickthrough;

    (async () => {
      await registerShortcuts();
    })();
  });

  onMount(() => {
    (async () => {
      await writeLog("loading app settings");
      let data = await getSettings();
      if (data) {
        settings.app = mergeWithDefaultSettings(data);
      }
      await writeLog("finished app settings setup");

      let clearEncounterEvent = await onClearEncounter(async (event) => {
        if (!nehaFeatures.logUpload || !settings.sync.auto || event.payload == null) {
          return;
        }

        let id = String(event.payload);
        const encounter = await loadEncounter(id);
        await uploadLog(id, encounter, false);
      });
      events.add(clearEncounterEvent);

      let encounterUpdateEvent = await onLatestEncounter(async (event) => {
        const id = event.payload == null ? "" : String(event.payload);
        await goto(id ? "/logs/" + id : "/logs");
        await showWindow();
      });
      let openUrlEvent = await onRedirectUrl(async (event) => {
        await goto("/" + event.payload);
        await showWindow();
      });

      events.add(encounterUpdateEvent);
      events.add(openUrlEvent);

      let version = await getVersion();
      if (settings.version !== version) {
        settings.version = version;
        if (nehaFeatures.changelog) {
          goto("/changelog");
          await showWindow();
        }
      }
    })();

    if (!nehaFeatures.appUpdate) return;

    // This window starts hidden: an update found at startup brings it up with the dialog, a later
    // one waits in it without taking the focus from the game.
    (async () => {
      if ((await checkForUpdate()) === "available") await showWindow();
    })();
    const interval = setInterval(checkForUpdate, 60 * 15 * 1000);
    return () => {
      clearInterval(interval);
    };
  });
  onDestroy(() => {
    events.forEach((unlisten) => unlisten());
  });

  async function showWindow() {
    const appWindow = getCurrentWebviewWindow();
    await appWindow.show();
    await appWindow.unminimize();
    await appWindow.setFocus();
  }
</script>

{#if nehaFeatures.appUpdate}
  <UpdateAvailable />
{/if}
<!--{#if settings.app.general.betaChannel}-->
<!--  <BetaWelcome />-->
<!--{/if}-->
<NinevehWelcome />
<Toaster />
<div class="min-h-screen bg-neutral-900 select-none">
  {@render children?.()}
</div>
