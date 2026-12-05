<script lang="ts">
  import { getLocalPlayerName, loadEncountersPreview, onSavedFightsChange, toggleEncounterFavorite } from "#lib/api.ts";
  import {
    bossNames,
    fightCriteria,
    hiddenFightsNotice,
    isFiltered,
    noSavedFightsText,
    noSavedFightsTitle,
    otherCharacterChoice,
    withoutDisplaySettings
  } from "#lib/neha/fights.ts";
  import { encounterFilter, settings } from "#lib/stores.svelte.ts";
  import type { EncounterPreview, EncountersOverview } from "#lib/types.ts";
  import { onMount, untrack } from "svelte";
  import { SvelteSet } from "svelte/reactivity";

  import Header from "../Header.svelte";
  import EncountersTable from "./EncountersTable.svelte";
  import Pages from "./Pages.svelte";
  import Search from "./Search.svelte";

  let overview: EncountersOverview | null = $state(null);
  let container = $state<HTMLDivElement | null>(null);

  let selectMode = $state(false);
  let selected = $state(new SvelteSet<number>());

  let localPlayer: string | null = $state(null);
  /** Fights the display settings keep out of this list. */
  let hidden = $state(0);
  /** Fights of the characters that are not being played, under the same filters. */
  let onOtherCharacters = $state(0);

  let refresh = $state(false);
  let latestLoad = 0;

  async function loadEncounters(scrollToTop: boolean) {
    const load = ++latestLoad;
    const criteria = fightCriteria(
      {
        search: encounterFilter.search,
        page: encounterFilter.page,
        kind: encounterFilter.kind,
        bosses: encounterFilter.bosses,
        favorite: encounterFilter.favorite,
        cleared: encounterFilter.cleared,
        sort: encounterFilter.sort,
        order: encounterFilter.order,
        localPlayer: encounterFilter.allCharacters ? "" : (localPlayer ?? ""),
        minDuration: encounterFilter.minDuration
      },
      { pageSize: settings.app.general.logsPerPage, raidsOnly: settings.app.general.showRaidsOnly }
    );
    const total = (extra: ReturnType<typeof withoutDisplaySettings>) =>
      extra ? loadEncountersPreview(extra).then((result) => result.totalEncounters) : Promise.resolve(null);

    try {
      const [list, unfiltered, otherChoice] = await Promise.all([
        loadEncountersPreview(criteria),
        total(withoutDisplaySettings(criteria, encounterFilter.kind)),
        total(otherCharacterChoice(criteria, localPlayer))
      ]);
      // A slower answer to an older question must not replace a newer one.
      if (load !== latestLoad) return;

      const lastPage = Math.max(1, Math.ceil(list.totalEncounters / criteria.pageSize));
      if (list.encounters.length === 0 && criteria.page > lastPage) {
        encounterFilter.page = lastPage;
        return;
      }

      overview = list;
      hidden = unfiltered === null ? 0 : Math.max(0, unfiltered - list.totalEncounters);
      onOtherCharacters = otherChoice === null ? 0 : Math.abs(otherChoice - list.totalEncounters);
      for (const name of bossNames(list.encounters)) encounterFilter.knownBosses.add(name);
      if (scrollToTop && container) container.scrollTop = 0;
    } catch (error) {
      console.warn("load_encounters_preview failed", error);
    }
  }

  let announced = false;

  $effect.pre(() => {
    refresh;
    encounterFilter.page;
    encounterFilter.search;
    encounterFilter.kind;
    encounterFilter.bosses.size;
    encounterFilter.favorite;
    encounterFilter.cleared;
    encounterFilter.sort;
    encounterFilter.order;
    encounterFilter.allCharacters;
    encounterFilter.minDuration;
    settings.app.general.logsPerPage;
    settings.app.general.showRaidsOnly;
    localPlayer;

    untrack(() => {
      // A fight the backend announced joins the list where the user is; it must not move them.
      void loadEncounters(!announced);
      announced = false;
    });
  });

  let once = $state(false);
  // Reset the page to 1 when any filter changes, except for the first load
  $effect(() => {
    encounterFilter.search;
    encounterFilter.kind;
    encounterFilter.bosses.size;
    encounterFilter.cleared;
    encounterFilter.favorite;
    encounterFilter.sort;
    encounterFilter.order;
    encounterFilter.allCharacters;
    encounterFilter.minDuration;

    // *searching* is true when its not the first load
    const searching = untrack(() => once);
    if (searching) {
      encounterFilter.page = 1;
    }
    once = true;
  });

  onMount(() => {
    let stop: (() => void) | undefined;
    let gone = false;

    const readLocalPlayer = async () => {
      const name = await getLocalPlayerName();
      if (!gone) localPlayer = name;
    };

    const reload = () => {
      announced = true;
      refresh = !refresh;
      // The character may have become known since the window was opened.
      void readLocalPlayer();
    };
    // The backend announces a saved kill and a manual save, and nothing for a saved attempt
    // or a dummy run, so the list is also read again each time the window comes back.
    const onVisible = () => {
      if (document.visibilityState === "visible") reload();
    };

    void readLocalPlayer();
    void onSavedFightsChange(reload).then((unlisten) => {
      if (gone) unlisten();
      else stop = unlisten;
    });
    window.addEventListener("focus", reload);
    document.addEventListener("visibilitychange", onVisible);

    return () => {
      gone = true;
      stop?.();
      window.removeEventListener("focus", reload);
      document.removeEventListener("visibilitychange", onVisible);
    };
  });

  async function toggleFavorite(fight: EncounterPreview) {
    try {
      fight.favorite = await toggleEncounterFavorite(fight.id);
    } catch (error) {
      console.warn("toggle_encounter_favorite failed", error);
      return;
    }
    if (encounterFilter.favorite) refresh = !refresh;
  }

  let filtered = $derived(isFiltered(encounterFilter));
  let hiddenNotice = $derived(
    hiddenFightsNotice(hidden, {
      minDuration: encounterFilter.minDuration,
      raidsOnly: encounterFilter.kind === "all" && settings.app.general.showRaidsOnly
    })
  );
</script>

<div>
  <Header title="Past Encounters">
    <button
      class="rounded-md bg-accent-500/70 p-1 hover:bg-accent-500/60"
      onclick={() => {
        refresh = !refresh;
        encounterFilter.page = 1;
      }}
    >
      Refresh
    </button>
  </Header>
  <div class="mx-auto flex max-w-[180rem] flex-col justify-between gap-1 px-6 py-1" style="height: calc(100vh - 4rem);">
    <div class="flex min-h-0 flex-col gap-1">
      <Search bind:selectMode bind:selected bind:refresh {localPlayer} {onOtherCharacters} />
      {#if overview && overview.encounters.length > 0}
        <div
          class="min-h-0 overflow-x-hidden overflow-y-auto rounded-md border border-neutral-700/70"
          bind:this={container}
        >
          <EncountersTable {overview} {selectMode} bind:selected {toggleFavorite} />
        </div>
      {:else if overview}
        <div class="rounded-md border border-neutral-700/70 px-4 py-6 text-sm" data-testid="no-fights">
          {#if filtered || hiddenNotice || (onOtherCharacters > 0 && !encounterFilter.allCharacters)}
            <p class="font-medium">No fights match these filters.</p>
          {:else}
            <p class="font-medium">{noSavedFightsTitle}</p>
            <p class="mt-1 text-neutral-400">{noSavedFightsText}</p>
          {/if}
        </div>
      {/if}
      {#if hiddenNotice}
        <p class="px-1 text-xs text-neutral-400" data-testid="hidden-fights">
          {hiddenNotice}
          <a href="/settings" class="text-accent-500 hover:underline">Change it in the settings.</a>
        </p>
      {/if}
    </div>
    <Pages bind:page={encounterFilter.page} total={overview?.totalEncounters} />
  </div>
</div>
