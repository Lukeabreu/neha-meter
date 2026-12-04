<script lang="ts">
  import type { FontScale } from "#lib/settings.ts";
  import { settings } from "#lib/stores.svelte.ts";
  import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";

  const currentWindow = "__TAURI_INTERNALS__" in window ? getCurrentWebviewWindow() : null;
  const windowLabel = currentWindow?.label ?? "main";
  const scaleMap: Record<FontScale, string> = {
    "0": "small",
    "1": "medium",
    "2": "large",
    "3": "x-large"
  };

  $effect(() => {
    const documentElement = document.documentElement;
    const general = settings.app.general;

    if (windowLabel === "logs") {
      const fontSize = scaleMap[general.logScale] ?? "medium";
      documentElement.style.setProperty("--font-size", fontSize);
    } else {
      const fontSize = scaleMap[general.scale] ?? "medium";
      documentElement.style.setProperty("--font-size", fontSize);
    }

    documentElement.dataset.theme = general.accentColor.split("-")[1];
    documentElement.dataset.view = windowLabel;
  });
</script>
