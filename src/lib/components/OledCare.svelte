<script lang="ts">
  import { onMount, type Snippet } from "svelte";

  import { onCombatActivity } from "#lib/api.ts";
  import { settings } from "#lib/stores.svelte.ts";

  // `active` keeps the overlay awake for reasons other than combat, such as an edit mode.
  let { active = false, children }: { active?: boolean; children?: Snippet } = $props();

  const idleDelayMs = 30_000;
  const shiftIntervalMs = 300_000;
  const offsets = [
    [0, 0],
    [1, 0],
    [0, 1],
    [-1, 0],
    [0, -1]
  ];

  let now = $state(Date.now());
  let lastActivity = $state(Date.now());
  let lastInput = 0;

  let idle = $derived(!active && now - lastActivity >= idleDelayMs);
  let offset = $derived(
    idle && settings.app.general.oledShift ? offsets[Math.floor(now / shiftIntervalMs) % offsets.length] : offsets[0]
  );

  function markActivity() {
    const timestamp = Date.now();
    if (timestamp - lastInput < 1000) return;
    lastInput = timestamp;
    lastActivity = timestamp;
    now = timestamp;
  }

  $effect(() => {
    if (active) {
      lastActivity = Date.now();
      now = lastActivity;
    }
  });

  onMount(() => {
    markActivity();
    const interval = setInterval(() => {
      now = Date.now();
    }, 1000);

    // Combat counts as activity through the snapshots themselves: the raid flag never
    // drops once a fight has started, so it cannot tell when the overlay went quiet.
    let disposed = false;
    let stopCombat: (() => void) | undefined;
    if ("__TAURI_INTERNALS__" in window) {
      void onCombatActivity(markActivity).then((unlisten) => {
        if (disposed) unlisten();
        else stopCombat = unlisten;
      });
    }

    window.addEventListener("pointermove", markActivity, { passive: true });
    window.addEventListener("pointerdown", markActivity, { passive: true });
    window.addEventListener("keydown", markActivity);

    return () => {
      disposed = true;
      stopCombat?.();
      clearInterval(interval);
      window.removeEventListener("pointermove", markActivity);
      window.removeEventListener("pointerdown", markActivity);
      window.removeEventListener("keydown", markActivity);
    };
  });
</script>

<div
  class="oled-care h-full w-full"
  class:oled-faded={idle && settings.app.general.oledFade}
  style="transform: translate({offset[0]}px, {offset[1]}px);"
>
  {@render children?.()}
</div>

<style>
  .oled-care {
    transition: opacity 1s ease;
  }

  .oled-faded {
    opacity: 0.12;
  }

  @media (prefers-reduced-motion: no-preference) {
    .oled-care {
      transition:
        opacity 1s ease,
        transform 1s ease;
    }
  }
</style>
