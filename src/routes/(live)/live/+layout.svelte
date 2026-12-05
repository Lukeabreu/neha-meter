<script lang="ts">
  import OledCare from "#lib/components/OledCare.svelte";
  import Toaster from "#lib/components/Toaster.svelte";
  import { meterFont } from "#lib/neha/looks.ts";
  import { misc, settings } from "#lib/stores.svelte.ts";
  import { onClickthrough, setAlwaysOnTop } from "#lib/api.ts";
  import { setup } from "#lib/utils/setup.ts";
  import { onMount } from "svelte";

  let { children }: { children?: import("svelte").Snippet } = $props();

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
<!-- The tray turns click-through off without telling the meter; a pointer reaching it proves it is off. -->
<div
  onpointermove={() => {
    if (misc.clickthrough) misc.clickthrough = false;
  }}
  class="live-meter h-screen min-h-screen overflow-hidden"
  style="background-color: rgb(23 23 23 / {(settings.app.general.transparent ? 0.25 : 0.95) *
    settings.app.meter.background}); opacity: {settings.app.meter.opacity *
    (misc.clickthrough ? settings.app.meter.lockedOpacity : 1)}; font-family: {meterFont(settings.app.meter.font)}"
>
  <OledCare>
    {@render children?.()}
  </OledCare>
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
