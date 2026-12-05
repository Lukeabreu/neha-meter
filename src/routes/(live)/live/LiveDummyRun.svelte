<script lang="ts">
  import QuickTooltip from "#lib/components/QuickTooltip.svelte";
  import { IconStar } from "#lib/icons.ts";
  import { dummyRuns } from "#lib/neha/dummy.svelte.ts";
  import { dummyRunView, runLengthLabel, type DummyTone } from "#lib/neha/dummyRun.ts";
  import type { NehaDummyRun, NehaSnapshot } from "#lib/neha/types.ts";
  import { settings } from "#lib/stores.svelte.ts";
  import { EasedNumber } from "#lib/utils/eased.svelte.ts";
  import { abbreviateNumber } from "#lib/utils.ts";
  import { onMount, untrack } from "svelte";

  let { run, origin }: { run?: NehaDummyRun; origin?: NehaSnapshot["origin"] } = $props();

  const view = $derived(run ? dummyRunView(run, origin) : undefined);
  const running = $derived(run?.state === "running");
  const shownDps = new EasedNumber(
    () => run?.dps ?? 0,
    1,
    () => settings.app.general.lowPerformanceMode || !running
  );

  const toneClass: Record<DummyTone, string> = {
    ahead: "text-lime-400",
    behind: "text-red-300",
    muted: "text-neutral-400"
  };

  const exact = (dps: number | null | undefined) => (dps == null ? "none" : `${Math.round(dps).toLocaleString()} DPS`);

  let draft = $state("");
  let editing = $state(false);
  const label = $derived(running ? (run?.label ?? "") : (dummyRuns.settings?.label ?? ""));

  $effect(() => {
    if (!editing) draft = label;
  });

  function commitLabel() {
    editing = false;
    if (!running && dummyRuns.settings && draft.trim() !== dummyRuns.settings.label) {
      void dummyRuns.setLabel(draft);
    }
  }

  const records = $derived(dummyRuns.records);
  const recordsLine = $derived.by(() => {
    if (!records) return "";
    if (records.character == null) return "Character not known yet: runs are saved after the next map load";
    const parts = [
      records.best_dps != null ? `Best ${abbreviateNumber(records.best_dps)}` : "",
      records.last_dps != null ? `Last ${abbreviateNumber(records.last_dps)}` : ""
    ].filter(Boolean);
    return parts.length ? parts.join(" · ") : `No ${runLengthLabel(records.length_s).toLowerCase()} run yet`;
  });

  onMount(() => {
    let stop: (() => void) | undefined;
    let gone = false;
    void dummyRuns.watch().then((unlisten) => {
      if (gone) unlisten();
      else stop = unlisten;
    });
    return () => {
      gone = true;
      stop?.();
    };
  });

  // A derived value, so the records are read again when a run starts or ends and not on every snapshot.
  const runStage = $derived(run ? `${run.run_id} ${run.state}` : "");

  $effect(() => {
    void runStage;
    untrack(() => void dummyRuns.refreshRecords());
  });
</script>

<div class="h-13 border-b border-black bg-neutral-900/70 select-none">
  <div class="relative isolate flex h-7 items-center gap-3 overflow-hidden px-2 tracking-tighter whitespace-nowrap">
    {#if view?.progress != null}
      <div
        class="absolute inset-y-0 left-0 -z-10 {view.state === 'cancelled' ? 'bg-neutral-500/30' : 'bg-accent-500/40'}
          {running && !settings.app.general.lowPerformanceMode ? 'transition-[width] duration-1000 ease-linear' : ''}"
        style="width: {view.progress * 100}%;"
      ></div>
    {/if}
    {#if run && view}
      <div class="shrink-0 tabular-nums">{view.clock}</div>
      {#if view.notice}
        <QuickTooltip tooltip={view.notice} class="min-w-0 truncate text-neutral-300">
          {view.notice}
        </QuickTooltip>
      {:else}
        <QuickTooltip tooltip={exact(run.dps)} class="flex shrink-0 items-baseline gap-1">
          <span class="font-medium">{abbreviateNumber(shownDps.current)}</span>
          <span class="text-xs text-neutral-400">DPS</span>
        </QuickTooltip>
        {#if view.newBest}
          <div class="flex shrink-0 items-center gap-0.5 rounded-sm bg-lime-400/15 px-1 text-xs text-lime-300">
            <IconStar class="size-3" />
            New best
          </div>
        {/if}
        {#if view.best}
          <QuickTooltip
            tooltip="{running ? 'Ahead of or behind your best run at the same point' : 'Against your best run'}: {exact(
              run.best_dps
            )}"
            class="min-w-0 truncate {toneClass[view.best.tone]}"
          >
            {view.best.text}
          </QuickTooltip>
        {/if}
        {#if view.tag}
          <QuickTooltip
            tooltip={view.tag.tooltip}
            class="ml-auto shrink-0 text-xs {view.tag.clean ? 'text-neutral-300' : 'text-amber-300'}"
          >
            {view.tag.clean ? "✓ " : ""}{view.tag.text}
          </QuickTooltip>
        {/if}
      {/if}
    {:else}
      <div class="shrink-0">
        {dummyRuns.settings ? `${runLengthLabel(dummyRuns.settings.length_s)} run` : "Scarecrow run"}
      </div>
      <div class="min-w-0 truncate text-xs text-neutral-400">
        {#if dummyRuns.settings?.auto === false}
          Scarecrow runs are off, turn them on in the settings
        {:else}
          Starts with your first hit on a Training Scarecrow
        {/if}
      </div>
    {/if}
  </div>
  <div class="flex h-6 items-center gap-2 bg-neutral-900/60 px-2 text-xs whitespace-nowrap">
    <QuickTooltip
      tooltip={running
        ? "The label of this run was set when it started"
        : "Optional label for the next run, to tell your setups apart. Runs that are over keep theirs"}
      class="min-w-24 shrink"
    >
      <input
        type="text"
        maxlength="80"
        placeholder={running ? "No label" : "Run label (optional)"}
        aria-label="Run label"
        disabled={running || !dummyRuns.settings}
        bind:value={draft}
        onfocus={() => (editing = true)}
        onblur={commitLabel}
        onkeydown={(event) => {
          if (event.key === "Enter") event.currentTarget.blur();
        }}
        class="h-5 w-44 max-w-full rounded-sm border-0 bg-neutral-700/70 px-1.5 py-0 text-xs placeholder-neutral-500 focus:ring-1 focus:ring-accent-500 disabled:bg-transparent disabled:px-0 disabled:text-neutral-300"
      />
    </QuickTooltip>
    <div class="ml-auto min-w-0 truncate text-neutral-400">
      {#if view?.unsaved}
        <QuickTooltip tooltip={view.unsaved} class="truncate text-amber-300">
          {view.unsaved}
        </QuickTooltip>
      {:else if view?.previous}
        <QuickTooltip tooltip="Against your previous run: {exact(run?.last_dps)}" class={toneClass[view.previous.tone]}>
          {view.previous.text}
        </QuickTooltip>
      {:else if running}
        {#if run?.best_dps != null}Best {abbreviateNumber(run.best_dps)}{/if}
      {:else}
        {recordsLine}
      {/if}
    </div>
  </div>
</div>
