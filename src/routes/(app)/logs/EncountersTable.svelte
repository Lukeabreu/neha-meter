<script lang="ts">
  import QuickTooltip from "#lib/components/QuickTooltip.svelte";
  import { IconStar } from "#lib/icons.ts";
  import { bossPlaceLabel } from "#lib/neha/bossPlace.ts";
  import { aion2ClassById } from "#lib/neha/classes.ts";
  import { dummyTag, favoriteOffTooltip, favoriteOnTooltip, fightResult } from "#lib/neha/fights.ts";
  import { encounterFilter, type sortColumns } from "#lib/stores.svelte.ts";
  import type { EncounterPreview, EncountersOverview } from "#lib/types.ts";
  import {
    abbreviateNumber,
    formatTimestamp,
    formatTimestampDate,
    formatTimestampTime,
    getClassIcon,
    isNameValid,
    timestampToMinutesAndSeconds
  } from "#lib/utils.ts";
  import type { SvelteSet } from "svelte/reactivity";

  let {
    overview,
    selectMode,
    selected = $bindable(),
    toggleFavorite
  }: {
    overview: EncountersOverview;
    selectMode: boolean;
    selected: SvelteSet<number>;
    toggleFavorite: (fight: EncounterPreview) => void;
  } = $props();

  let allSelected = $derived(overview.encounters.every((enc) => selected.has(enc.id)));

  function changeSort(sort: sortColumns) {
    encounterFilter.sort = sort;
    encounterFilter.order = encounterFilter.order === "asc" ? "desc" : "asc";
  }

  const className = (classId: number) => aion2ClassById.get(classId)?.name;

  // An actor the game never named is stored as "#<id>" with no class; it has no icon worth a slot.
  const party = (encounter: EncounterPreview) =>
    encounter.names
      .map((name, i) => ({ name, classId: encounter.classes[i] }))
      .filter((member) => isNameValid(member.name));
</script>

{#snippet checkbox(id: number)}
  <input
    type="checkbox"
    checked={selected.has(id)}
    onchange={() => {
      selected.has(id) ? selected.delete(id) : selected.add(id);
    }}
    class="form-checkbox size-5 rounded-sm border-0 bg-neutral-700 checked:text-accent-600/80 focus:ring-0"
  />
{/snippet}
{#snippet encounterPreview(encounter: EncounterPreview)}
  {@const place = bossPlaceLabel(encounter)}
  {@const result = fightResult(encounter)}
  {@const localPlayerIndex = encounter.names.indexOf(encounter.localPlayer)}
  <tr class="items-center border-b border-neutral-700/50 hover:bg-neutral-800" data-fight={encounter.id}>
    <td class="text-center">
      {#if !selectMode}
        <div class="p-2" class:text-lime-400={encounter.cleared}>
          #{encounter.id}
        </div>
      {:else}
        {@render checkbox(encounter.id)}
      {/if}
    </td>
    <td class="w-full py-2 pr-1 pl-3 font-medium">
      <div class="flex flex-col gap-1">
        {#if place || encounter.dummy}
          <div class="flex gap-1 text-nowrap text-neutral-300">
            {#if encounter.dummy}
              <p class="rounded-sm bg-accent-500/25 px-1 text-xs text-neutral-100" data-cell="dummy">{dummyTag}</p>
            {/if}
            {#if place}
              <QuickTooltip tooltip={place} class="truncate rounded-sm bg-neutral-700/80 px-1 text-xs">
                <span data-cell="place">{place}</span>
              </QuickTooltip>
            {/if}
          </div>
        {/if}
        <div class="flex items-center gap-1 text-sm">
          <button
            class="group shrink-0"
            aria-label={encounter.favorite ? "Remove from favorites" : "Add to favorites"}
            aria-pressed={encounter.favorite}
            data-cell="favorite"
            onclick={() => toggleFavorite(encounter)}
          >
            <QuickTooltip tooltip={encounter.favorite ? favoriteOnTooltip : favoriteOffTooltip}>
              <IconStar
                class="group-hover:text-yellow-400 {encounter.favorite ? 'text-yellow-400' : 'text-neutral-600'}"
              />
            </QuickTooltip>
          </button>
          <a href="/logs/{encounter.id}" class="min-w-0 hover:text-accent-500 hover:underline" data-cell="boss">
            <QuickTooltip tooltip={encounter.bossName || "No Boss"} class="truncate">
              {encounter.bossName || "No Boss"}
            </QuickTooltip>
          </a>
        </div>
      </div>
    </td>
    <td class="px-1 text-sm" data-cell="result">
      {#if result}
        <QuickTooltip tooltip={result.tooltip} class="w-fit">
          <span
            class="rounded-sm px-1.5 py-0.5 text-nowrap {result.kind === 'kill'
              ? 'bg-lime-400/15 text-lime-300'
              : 'bg-red-400/15 text-red-300'}"
          >
            {result.label}
          </span>
        </QuickTooltip>
      {/if}
    </td>
    <td class="px-2 py-3">
      <div class="flex mask-r-from-90% mask-r-to-100%" data-cell="party">
        {#each party(encounter) as member (member.name)}
          <QuickTooltip
            tooltip={className(member.classId) ? `${member.name} · ${className(member.classId)}` : member.name}
            class="shrink-0"
          >
            <img src={getClassIcon(member.classId)} alt={member.name} class="size-5.5 xl:size-8" />
          </QuickTooltip>
        {/each}
      </div>
    </td>
    <td class="hidden p-1 lg:table-cell">
      <div class="flex items-center gap-1" data-cell="local-player">
        {#if localPlayerIndex >= 0}
          <img src={getClassIcon(encounter.classes[localPlayerIndex])} alt="" class="size-5 shrink-0" />
        {/if}
        <QuickTooltip tooltip={encounter.localPlayer} class="truncate">
          {encounter.localPlayer}
        </QuickTooltip>
      </div>
    </td>
    <td class="hidden p-1 text-right md:table-cell" data-cell="dps">
      <QuickTooltip
        tooltip="{encounter.localPlayer ? `${encounter.localPlayer}: ` : ''}{Math.round(
          encounter.myDps
        ).toLocaleString()} DPS"
        class="ml-auto w-fit"
      >
        {abbreviateNumber(encounter.myDps)}
      </QuickTooltip>
    </td>
    <td class="p-1 text-right" data-cell="duration">
      {timestampToMinutesAndSeconds(encounter.duration)}
    </td>
    <td class="pr-2 text-right text-xs" data-cell="date">
      <QuickTooltip
        tooltip="{formatTimestampDate(encounter.fightStart, true)} {formatTimestampTime(encounter.fightStart)}"
      >
        <div>
          {formatTimestamp(encounter.fightStart)}
        </div>
      </QuickTooltip>
    </td>
  </tr>
{/snippet}

{#snippet sortHeader(column: sortColumns, label: string, classes: string)}
  <th
    class="cursor-pointer {classes} {encounterFilter.sort === column ? 'text-accent-500/80' : 'hover:opacity-80'}"
    aria-sort={encounterFilter.sort !== column ? "none" : encounterFilter.order === "asc" ? "ascending" : "descending"}
    onclick={() => changeSort(column)}
  >
    {label}{encounterFilter.sort === column ? (encounterFilter.order === "asc" ? " ▲" : " ▼") : ""}
  </th>
{/snippet}

<table data-table="encounters" class="w-full table-fixed">
  <thead class="sticky top-0 z-10 bg-[#121212]/95 shadow-lg backdrop-blur-lg">
    <tr>
      {#if !selectMode}
        {@render sortHeader("id", "ID", "w-12 px-2 py-3")}
      {:else}
        <th class="w-12 px-2 py-3">
          <input
            type="checkbox"
            checked={allSelected}
            onchange={() => {
              if (allSelected) {
                for (const enc of overview.encounters) {
                  selected.delete(enc.id);
                }
              } else {
                for (const enc of overview.encounters) {
                  selected.add(enc.id);
                }
              }
            }}
            class="form-checkbox size-4.5 rounded-sm border-0 bg-neutral-700 checked:text-accent-600/80 focus:ring-0"
          />
        </th>
      {/if}
      <th class="w-[33%] p-3 text-left">Encounter</th>
      <th class="w-20 px-1 text-left">Result</th>
      <th class="truncate px-2 py-3 text-left">Party</th>
      <th class="hidden w-32 px-1 text-left lg:table-cell">Name</th>
      {@render sortHeader("my_dps", "DPS", "hidden w-16 px-1 text-right md:table-cell")}
      {@render sortHeader("duration", "Duration", "w-20 px-1 text-right lg:w-24")}
      <th class="w-24 pr-2 text-right xl:w-36">Date</th>
    </tr>
  </thead>
  <tbody class="text-neutral-200">
    {#each overview.encounters as enc (enc.id)}
      {@render encounterPreview(enc)}
    {/each}
  </tbody>
</table>
