<script lang="ts">
  import OledCare from "#lib/components/OledCare.svelte";
  import Toaster from "#lib/components/Toaster.svelte";
  import { meterBackgroundAlpha, meterFont } from "#lib/neha/looks.ts";
  import { misc, settings } from "#lib/stores.svelte.ts";
  import { onClickthrough, setAlwaysOnTop } from "#lib/api.ts";
  import { setup } from "#lib/utils/setup.ts";
  import { onMount } from "svelte";
  import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";

  let { children }: { children?: import("svelte").Snippet } = $props();
  let meterLocked = $derived(misc.locked || misc.clickthrough);
  const appWindow = getCurrentWebviewWindow();

  $effect(() => {
    void appWindow
      .setResizable(!meterLocked)
      .catch((error) => console.warn("set_resizable failed", error));
  });

  onMount(() => {
    setup();
    // The window opens on top whatever was chosen last time.
    if (!settings.app.general.alwaysOnTop) setAlwaysOnTop(false);
    const stop = onClickthrough((set) => (misc.clickthrough = set));
    return () => stop.then((unlisten) => unlisten());
  });
</script>

<Toaster />
<!-- svelte-ignore a11y_no_static_element_interactions -->
<!-- A pointer reaching the meter proves click-through is off, whatever turned it off. -->
<div
  onpointermove={() => {
    if (misc.clickthrough) misc.clickthrough = false;
  }}
  class="live-meter h-screen min-h-screen overflow-hidden"
  data-locked={meterLocked}
  data-fresh={misc.raidInProgress}
  data-low-performance={settings.app.general.lowPerformanceMode}
  style="opacity: {settings.app.meter.opacity *
    (misc.clickthrough ? settings.app.meter.lockedOpacity : 1)}; font-family: {meterFont(settings.app.meter.font)}"
>
  <div
    class="meter-frame"
    class:meter-glass={!meterLocked && settings.app.general.transparent && !settings.app.general.lowPerformanceMode}
    style="background-color: rgb(12 12 22 / {meterBackgroundAlpha(
      meterLocked,
      settings.app.general.transparent,
      settings.app.meter.background
    )})"
  >
    <OledCare>
      {@render children?.()}
    </OledCare>
  </div>
</div>

<style lang="postcss">
  :global(.live-meter *, .noscroll) {
    -ms-overflow-style: none;
    scrollbar-width: auto;
  }
  :global(.live-meter *::-webkit-scrollbar, .noscroll::-webkit-scrollbar) {
    display: none;
  }
</style>
