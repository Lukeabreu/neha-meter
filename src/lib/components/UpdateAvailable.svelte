<script lang="ts">
  import { downloadPercent, downloadStart, nextDownloadState } from "#lib/neha/update.ts";
  import { settings, updateInfo } from "#lib/stores.svelte.js";
  import { createDialog, melt } from "@melt-ui/svelte";
  import { error as logError } from "@tauri-apps/plugin-log";
  import { fade } from "svelte/transition";

  import { markdown } from "./Markdown.svelte";

  const {
    elements: { portalled, overlay, content, title, description, close },
    states: { open }
  } = createDialog();

  let installing = $state(false);
  let download = $state(downloadStart);
  let failure = $state("");
  let percent = $derived(downloadPercent(download));

  $effect(() => {
    if (updateInfo.available) {
      $open = true;
    }
  });

  async function onUpdateClick() {
    const update = updateInfo.manifest;
    if (!update || installing) return;
    installing = true;
    failure = "";
    download = downloadStart;
    try {
      // On Windows the install step starts the installer and exits the app, so this call
      // does not return there when it succeeds.
      await update.downloadAndInstall((event) => {
        download = nextDownloadState(download, event);
      });
    } catch (error) {
      failure = String(error);
      void logError(`update install failed: ${error}`);
      installing = false;
    }
  }
</script>

{#if $open}
  <div use:melt={$portalled}>
    <div use:melt={$overlay} class="fixed inset-0 z-50 bg-black/50" transition:fade={{ duration: 150 }}></div>
    <div
      class="fixed top-1/2 left-1/2 z-50 max-h-[85vh] w-[40rem] max-w-[60rem] -translate-x-1/2 -translate-y-1/2 rounded-xl bg-neutral-800/40 p-4 shadow-lg drop-shadow-xl backdrop-blur-xl
      {settings.app.general.accentColor} flex flex-col items-center gap-4 text-white"
      use:melt={$content}
    >
      <h2 use:melt={$title} class="sticky top-0 py-2 text-xl font-semibold">New Update Available!</h2>
      {#if updateInfo.manifest}
        <p class="text-center text-sm text-neutral-300">
          Version {updateInfo.manifest.version} replaces {updateInfo.manifest.currentVersion}. The meter closes,
          installs it and starts again, so finish your fight first.
        </p>
      {/if}
      {#if updateInfo.manifest?.body}
        <div use:melt={$description} class="overflow-y-scroll rounded-md border border-neutral-700">
          {@render markdown(updateInfo.manifest.body)}
        </div>
      {/if}
      {#if failure}
        <p class="text-center text-sm text-red-400">The update failed: {failure}</p>
      {/if}
      <div class="flex items-center gap-3 py-2">
        <button
          use:melt={$close}
          class="rounded-md bg-neutral-600/70 px-2 py-1 hover:bg-neutral-600/60 focus:ring-0 disabled:opacity-50"
          disabled={installing}
        >
          Later
        </button>
        <button
          class="rounded-md bg-accent-500/70 px-2 py-1 hover:bg-accent-500/60 focus:ring-0 disabled:opacity-50"
          disabled={installing}
          onclick={onUpdateClick}
        >
          {#if !installing}
            Update Now
          {:else if download.finished}
            Installing...
          {:else if percent !== null}
            Downloading {percent}%
          {:else}
            Downloading...
          {/if}
        </button>
      </div>
    </div>
  </div>
{/if}
