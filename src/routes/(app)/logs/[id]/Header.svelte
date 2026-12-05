<script lang="ts">
  import { page } from "$app/state";
  import { toggleEncounterFavorite } from "#lib/api.ts";
  import BossOnlyDamage from "#lib/components/BossOnlyDamage.svelte";
  import QuickTooltip from "#lib/components/QuickTooltip.svelte";
  import { IconArrowLeft, IconStar } from "#lib/icons.ts";
  import { bossPlaceLabel } from "#lib/neha/bossPlace.ts";
  import { dummyTag, favoriteOffTooltip, favoriteOnTooltip, fightResult } from "#lib/neha/fights.ts";
  import type { Encounter } from "#lib/types.ts";
  import { formatTimestamp, timestampToMinutesAndSeconds } from "#lib/utils.ts";

  let { encounter }: { encounter: Encounter } = $props();
  const id = (page.params.id || "").toLocaleString();

  let boss = $derived((encounter.currentBoss ?? encounter.entities[encounter.currentBossName])?.neha);
  let bossPlace = $derived(bossPlaceLabel(boss));
  // A dungeon is its own map, so the map is named only when it says more than the dungeon.
  let mapName = $derived(encounter.neha?.map?.name === boss?.dungeon ? undefined : encounter.neha?.map?.name);
  let dummy = $derived(encounter.neha?.dummy ?? false);
  let result = $derived(fightResult({ cleared: encounter.cleared, dummy, bossHpPct: encounter.neha?.bossHpPct }));

  // The page shows one fight at a time and loads the next one into the same component.
  let fav = $derived(encounter.favorite);

  async function toggleFavorite() {
    fav = await toggleEncounterFavorite(Number(page.params.id));
  }
</script>

{#snippet badge(text: string)}
  <p class="rounded-sm bg-neutral-700/80 px-2 py-0.5">{text}</p>
{/snippet}

<div class="sticky top-0 z-20 bg-neutral-900/70 px-6 shadow-md drop-shadow-lg backdrop-blur-lg">
  <div class="mx-auto flex h-18 max-w-[180rem] items-center">
    <div class="flex flex-col px-1 py-4">
      <div class="flex gap-2 overflow-y-auto py-1 text-xs text-nowrap" data-testid="fight-badges">
        <a
          href="/logs"
          class="flex items-center gap-1 rounded-sm bg-accent-500/70 py-0.5 pr-2 pl-1 hover:bg-accent-500/80"
        >
          <IconArrowLeft class="shrink-0" />
          Back
        </a>
        {#if dummy}
          <p class="rounded-sm bg-accent-500/25 px-2 py-0.5">{dummyTag}</p>
        {/if}
        {#if result}
          <QuickTooltip tooltip={result.tooltip}>
            <p
              class="rounded-sm px-2 py-0.5 {result.kind === 'kill'
                ? 'bg-lime-400/15 text-lime-300'
                : 'bg-red-400/15 text-red-300'}"
            >
              {result.label}
            </p>
          </QuickTooltip>
        {/if}
        {@render badge(formatTimestamp(encounter.fightStart))}
        {@render badge(timestampToMinutesAndSeconds(encounter.duration))}
      </div>

      <div class="mt-1">
        <h1 class="flex items-center gap-1 text-xl font-semibold tracking-tight max-md:pr-2">
          {#if encounter.bossOnlyDamage}
            <BossOnlyDamage />
          {/if}
          <button class="group" aria-pressed={fav} data-testid="fight-favorite" onclick={toggleFavorite}>
            <QuickTooltip tooltip={fav ? favoriteOnTooltip : favoriteOffTooltip}>
              <IconStar class="size-5 shrink-0 group-hover:text-yellow-400 {fav ? 'text-yellow-400' : ''}" />
            </QuickTooltip>
          </button>
          <span class:text-lime-400={encounter.cleared}>#{id}: </span>
          {encounter.currentBossName || "No Boss"}
          {#if bossPlace}
            <span class="truncate text-sm font-normal text-neutral-400" title="Dungeon and difficulty">{bossPlace}</span>
          {/if}
          {#if mapName}
            <span class="truncate text-sm font-normal text-neutral-400" title="Map">{mapName}</span>
          {/if}
        </h1>
      </div>
    </div>
  </div>
</div>
