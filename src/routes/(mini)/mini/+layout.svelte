<script lang="ts">
  import OledCare from "#lib/components/OledCare.svelte";
  import { settings } from "#lib/stores.svelte.ts";
  import { setup } from "#lib/utils/setup.ts";
  import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
  import { onMount } from "svelte";

  let { children }: { children?: import("svelte").Snippet } = $props();

  onMount(() => {
    setup();
  });

  $effect(() => {
    const appWindow = getCurrentWebviewWindow();
    if (settings.app.general.miniEdit) {
      appWindow.setIgnoreCursorEvents(false);
    } else {
      appWindow.setIgnoreCursorEvents(true);
    }
  });
  import { meterFont } from "#lib/neha/looks.ts";
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  oncontextmenu={(e) => e.preventDefault()}
  class="flex h-screen w-full flex-col gap-2 overflow-hidden select-none {settings.app.general.miniEdit
    ? 'rounded border-2 border-red-500 '
    : ''}"
  style="opacity: {settings.app.meter.opacity}; font-family: {meterFont(settings.app.meter.font)}"
>
  <OledCare active={settings.app.general.miniEdit}>
    {@render children?.()}
  </OledCare>
</div>
