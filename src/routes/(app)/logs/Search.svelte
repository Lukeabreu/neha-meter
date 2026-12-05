<script lang="ts">
  import { deleteEncounters } from "#lib/api.ts";
  import QuickTooltip from "#lib/components/QuickTooltip.svelte";
  import { IconFilter, IconTrash, IconX } from "#lib/icons.ts";
  import { fightKinds, isFiltered } from "#lib/neha/fights.ts";
  import { encounterFilter, settings } from "#lib/stores.svelte.ts";
  import { createDialog, createDropdownMenu, melt } from "@melt-ui/svelte";
  import type { FormEventHandler } from "svelte/elements";
  import { SvelteSet } from "svelte/reactivity";
  import { fade, fly } from "svelte/transition";

  let {
    selectMode = $bindable(),
    selected = $bindable(),
    refresh = $bindable(),
    localPlayer,
    onOtherCharacters
  }: {
    selectMode: boolean;
    selected: SvelteSet<number>;
    refresh: boolean;
    /** The character being played; null while the meter does not know it. */
    localPlayer: string | null;
    onOtherCharacters: number;
  } = $props();

  const {
    elements: { menu, trigger },
    states: { open }
  } = createDropdownMenu({
    escapeBehavior: "close",
    preventScroll: false,
    positioning: {
      placement: "bottom-start",
      gutter: 16
    }
  });

  const {
    elements: { trigger: dialogTrigger, portalled, overlay, content, title, description, close },
    states: { open: dialogOpen }
  } = createDialog();

  let search = $state(encounterFilter.search || "");
  let active = $derived(isFiltered(encounterFilter) || search.length >= 1);
  let bosses = $derived([...encounterFilter.knownBosses].sort((a, b) => a.localeCompare(b)));

  function debounce(fn: FormEventHandler<HTMLInputElement>, milliseconds: number) {
    let timer: number | undefined;

    return (evt: Event & { currentTarget: EventTarget & HTMLInputElement }) => {
      clearTimeout(timer);
      const timeout = search.length >= 1 ? milliseconds : 0;
      timer = setTimeout(() => fn(evt), timeout);
      // currentTarget is null because the event expires
    };
  }

  const handleSearchInput = debounce(() => {
    encounterFilter.search = search.length >= 1 ? search : "";
  }, 300);

  function resetFilters() {
    search = "";
    encounterFilter.reset();
  }
</script>

<div class="flex flex-wrap items-center justify-between gap-x-4 gap-y-1 py-1">
  <div class="flex flex-wrap items-center gap-x-3 gap-y-1">
    <div class="relative flex items-center gap-2">
      <button class="absolute left-2.5 hover:text-accent-500" aria-label="Filter fights" use:melt={$trigger}>
        <QuickTooltip tooltip="Filter fights" placement="top">
          <IconFilter class={active ? "text-accent-500" : ""} />
        </QuickTooltip>
      </button>
      <input
        type="text"
        maxlength="128"
        bind:value={search}
        class="block w-96 rounded-lg border border-neutral-600 bg-neutral-800 px-8 text-sm text-neutral-300 placeholder-neutral-500 focus:border-accent-500 focus:ring-0"
        placeholder="Search by boss or player name, 3 letters or more"
        aria-label="Search by boss or player name, 3 letters or more"
        oninput={handleSearchInput}
      />
      <button
        class="absolute inset-y-0 right-0 flex items-center pr-2"
        class:hidden={!active}
        aria-label="Clear the search and the filters"
        onclick={resetFilters}
      >
        <IconX />
      </button>
    </div>
    <div class="flex overflow-hidden rounded-md border border-neutral-700 text-sm" role="group" aria-label="Fights shown">
      {#each fightKinds as option (option.kind)}
        <button
          class="px-2 py-1 text-nowrap {encounterFilter.kind === option.kind
            ? 'bg-accent-500/80 text-white'
            : 'bg-neutral-800/80 text-neutral-300 hover:bg-neutral-700/70'}"
          aria-pressed={encounterFilter.kind === option.kind}
          data-kind={option.kind}
          onclick={() => (encounterFilter.kind = option.kind)}
        >
          {option.label}
        </button>
      {/each}
    </div>
  </div>
  <div class="flex items-center gap-4">
    {#if selectMode && selected.size > 0}
      <button class="group rounded-md border border-neutral-700 p-1" use:melt={$dialogTrigger}>
        <QuickTooltip tooltip="Delete the selected fights">
          <IconTrash class="text-neutral-300 group-hover:text-red-500/70" />
        </QuickTooltip>
      </button>
    {/if}
    <button
      class="mr-2 rounded-md border border-neutral-700 px-1 py-0.5 {selectMode
        ? 'bg-accent-500/80'
        : 'bg-neutral-800/80 hover:bg-neutral-700/70'}"
      onclick={() => {
        selectMode = !selectMode;
        if (!selectMode) {
          selected.clear();
        }
      }}>select</button
    >
  </div>
</div>

{#if localPlayer && onOtherCharacters > 0}
  <div class="flex items-center gap-2 px-1 text-xs text-neutral-400" data-testid="characters">
    <span>
      {#if encounterFilter.allCharacters}
        Showing all your characters
      {:else}
        {localPlayer}’s fights · {onOtherCharacters.toLocaleString()} on your other characters
      {/if}
    </span>
    <button
      class="rounded-sm border border-neutral-700 px-1.5 py-0.5 text-neutral-200 hover:bg-neutral-700/70"
      onclick={() => encounterFilter.setAllCharacters(!encounterFilter.allCharacters)}
    >
      {encounterFilter.allCharacters ? `Only ${localPlayer}` : "Show all characters"}
    </button>
  </div>
{/if}

{#if $open}
  <div
    use:melt={$menu}
    class="z-20 flex max-h-96 w-96 flex-col rounded-md border border-neutral-600 bg-neutral-800/80 text-sm text-neutral-200 shadow-lg backdrop-blur-lg {settings
      .app.general.accentColor}"
    transition:fly={{ duration: 150, y: -10 }}
  >
    <div class="sticky top-0 flex items-center justify-between gap-2 rounded-t bg-neutral-900 px-3 py-2">
      <div class="font-medium">Filters</div>
      <button class="hover:text-accent-500 {active ? 'text-accent-500' : ''}" onclick={resetFilters}>reset</button>
    </div>
    <div class="flex flex-col gap-1 overflow-x-hidden overflow-y-auto py-1 text-xs">
      <div class="flex items-center space-x-4 px-3 py-1">
        <label class="flex items-center">
          <div class="mr-2">Kills only</div>
          <input
            type="checkbox"
            bind:checked={encounterFilter.cleared}
            class="form-checkbox size-4 rounded-sm bg-neutral-700 checked:text-accent-500 focus:ring-0 focus:ring-offset-0"
          />
        </label>
        <label class="flex items-center">
          <div class="mr-2">Favorites</div>
          <input
            type="checkbox"
            bind:checked={encounterFilter.favorite}
            class="form-checkbox size-4 rounded-sm bg-neutral-700 checked:text-accent-500 focus:ring-0 focus:ring-offset-0"
          />
        </label>
      </div>
      <div class="mx-2 h-px bg-neutral-600"></div>
      <div class="px-3 pt-1 text-neutral-400">Boss</div>
      <div class="flex flex-wrap px-1 pb-1" data-testid="boss-filter">
        {#each bosses as boss (boss)}
          <button
            class="m-1 rounded border border-neutral-700 p-1 {encounterFilter.bosses.has(boss)
              ? 'bg-neutral-700'
              : 'bg-neutral-800/80 hover:bg-neutral-700/80'}"
            aria-pressed={encounterFilter.bosses.has(boss)}
            onclick={() => {
              encounterFilter.bosses.has(boss) ? encounterFilter.bosses.delete(boss) : encounterFilter.bosses.add(boss);
            }}
          >
            {boss}
          </button>
        {:else}
          <p class="px-2 py-1 text-neutral-400">The bosses of the fights listed so far show up here.</p>
        {/each}
      </div>
    </div>
  </div>
{/if}

{#if $dialogOpen}
  <div use:melt={$portalled}>
    <div use:melt={$overlay} class="fixed inset-0 z-50 bg-black/50" transition:fade={{ duration: 150 }}></div>
    <div
      class="fixed top-1/2 left-1/2 z-50 max-h-[85vh] w-[90vw] max-w-[450px] -translate-x-1/2 -translate-y-1/2 rounded-xl bg-neutral-800 p-4 shadow-lg
      {settings.app.general.accentColor} flex flex-col items-center gap-4 text-white"
      use:melt={$content}
    >
      <h2 use:melt={$title} class="font-semibold">Delete Fights</h2>
      <p use:melt={$description} class="text-center">
        Delete the {selected.size} selected {selected.size === 1 ? "fight" : "fights"}? This cannot be undone.
      </p>
      <div class="flex items-center gap-28 pt-5">
        <button use:melt={$close} class="rounded-md bg-neutral-700 p-1 hover:bg-neutral-700/80"> Close </button>
        <button
          use:melt={$close}
          class="rounded-md bg-red-500/70 p-1 hover:bg-red-500/60"
          onclick={async () => {
            await deleteEncounters({
              type: "ids",
              ids: [...selected]
            });
            selected.clear();
            selectMode = false;
            refresh = !refresh;
          }}
        >
          Confirm
        </button>
      </div>
    </div>
  </div>
{/if}
