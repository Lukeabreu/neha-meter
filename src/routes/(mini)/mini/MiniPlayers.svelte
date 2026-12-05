<script lang="ts">
  import type { EncounterState } from "#lib/encounter.svelte.ts";
  import { meterRows } from "#lib/neha/rows.ts";
  import { settings } from "#lib/stores.svelte.ts";
  import { flip } from "svelte/animate";

  import MiniPlayer from "./MiniPlayer.svelte";

  let { enc }: { enc: EncounterState } = $props();
  let topPlayerDamage = $derived(enc.playersOnly[0]?.damageStats.damageDealt ?? 0);
  // The mini meter has room for eight players.
  let rows = $derived(
    meterRows(
      enc.playersOnly,
      enc.localPlayer,
      settings.app.meter.pinSelf,
      Math.min(settings.app.meter.maxRows || 8, 8),
      settings.app.meter.onlySelf
    )
  );
</script>

<div
  class="bar-text mx-auto flex h-12 w-full max-w-[70rem] items-center justify-center gap-1 px-2 py-1 text-xs tracking-tight"
>
  {#each rows as player (player.name)}
    <div
      class="relative flex w-32 flex-col justify-center gap-0.5"
      animate:flip={{ duration: 200 }}
      class:opacity-50={settings.app.meter.dimDead && player.isDead}
    >
      <MiniPlayer
        entity={player}
        {enc}
        width={topPlayerDamage > 0 ? (player.damageStats.damageDealt / topPlayerDamage) * 100 : 0}
      />
    </div>
  {/each}
</div>
