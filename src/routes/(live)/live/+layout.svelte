<script lang="ts">
  import OledCare from "#lib/components/OledCare.svelte";
  import Toaster from "#lib/components/Toaster.svelte";
  import { settings } from "#lib/stores.svelte.ts";
  import { setAlwaysOnTop } from "#lib/api.ts";
  import { setup } from "#lib/utils/setup.ts";
  import { onMount } from "svelte";

  let { children }: { children?: import("svelte").Snippet } = $props();

  onMount(() => {
    setup();
    // The window opens on top whatever was chosen last time.
    if (!settings.app.general.alwaysOnTop) setAlwaysOnTop(false);
  });
</script>

<Toaster />
<div
  class="live-meter h-screen min-h-screen overflow-hidden {settings.app.general.transparent
    ? 'bg-neutral-900/25'
    : 'bg-neutral-900/95'}"
  style="opacity: {settings.app.meter.opacity}"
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
