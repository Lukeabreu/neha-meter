<script lang="ts">
  import { IconSwords } from "#lib/icons.ts";
  import { settings } from "#lib/stores.svelte.js";
  import type { Entity } from "#lib/types.ts";
  import { abbreviateNumber } from "#lib/utils.ts";

  import QuickTooltip from "./QuickTooltip.svelte";

  // The breakdown row has no room for the number next to the name; the tooltip carries it.
  let { entity, compact = false }: { entity: Entity; compact?: boolean } = $props();
</script>

{#if settings.app.general.showGearScore && entity.combatPower}
  <QuickTooltip tooltip="Combat Power: {entity.combatPower.toLocaleString()}" class="shrink-0">
    <span class="flex items-center gap-0.5 text-xs font-medium tracking-tight text-cyan-200">
      <IconSwords class="size-2.5 opacity-80" />
      {#if !compact}{abbreviateNumber(entity.combatPower)}{/if}
    </span>
  </QuickTooltip>
{/if}
