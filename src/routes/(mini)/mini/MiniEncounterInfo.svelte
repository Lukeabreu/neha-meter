<script lang="ts">
  import QuickTooltip from "#lib/components/QuickTooltip.svelte";
  import { percentValue } from "#lib/components/Snippets.svelte";
  import { EncounterState } from "#lib/encounter.svelte.ts";
  import { IconLock, IconTriangleAlert } from "#lib/icons.ts";
  import { dummyRunView, type DummyTone } from "#lib/neha/dummyRun.ts";
  import { gameFlow } from "#lib/neha/gameFlow.svelte.ts";
  import { settings } from "#lib/stores.svelte.ts";
  import { EntityType } from "#lib/types.ts";
  import { EasedNumber } from "#lib/utils/eased.svelte.ts";
  import { abbreviateNumber, getBossHpBars, timestampToMinutesAndSeconds } from "#lib/utils.ts";

  let { enc }: { enc: EncounterState } = $props();

  let durationPretty = $derived.by(() => {
    if (enc.duration <= 0) {
      return timestampToMinutesAndSeconds(0, false, false, true);
    } else {
      return timestampToMinutesAndSeconds(enc.duration, false, false, true);
    }
  });

  const enrageClass = { good: "text-lime-400", bad: "text-red-300", unknown: "text-neutral-300" };

  const toneClass: Record<DummyTone, string> = {
    ahead: "text-lime-400",
    behind: "text-red-300",
    muted: "text-neutral-400"
  };

  let run = $derived(enc.dummyRun);
  let runView = $derived(run ? dummyRunView(run, enc.encounter?.neha?.origin) : undefined);
  const shownRunDps = new EasedNumber(
    () => enc.dummyRun?.dps ?? 0,
    1,
    () => settings.app.general.lowPerformanceMode || enc.dummyRun?.state !== "running"
  );

  let boss = $derived(enc.encounter?.currentBoss);

  let bossHp = $derived(!boss || boss.currentHp < 0 ? 0 : boss.currentHp);
  let bossShield = $derived(boss?.currentShield ?? 0);

  let bossTotalBars = $derived.by(() => {
    if (settings.app.mini.bossHpBar) {
      return boss ? getBossHpBars(boss) : 1;
    } else {
      return 1;
    }
  });

  let bossCurrentBars = $derived.by(() => {
    if (boss && bossTotalBars && !boss.isDead) {
      if (bossHp === boss.maxHp) {
        return bossTotalBars;
      } else {
        if (bossShield > 0) {
          return Math.round(((bossHp + bossShield) / boss.maxHp) * bossTotalBars);
        } else {
          return Math.ceil((bossHp / boss.maxHp) * bossTotalBars);
        }
      }
    } else {
      return 0;
    }
  });

  let bossCurrentPercentage = $derived.by(() => {
    if (!boss || boss.isDead || bossHp < 0) {
      return 0;
    } else {
      return (bossHp / boss.maxHp) * 100;
    }
  });
</script>

<div class="w-full text-xs tracking-tight">
  <div
    data-tauri-drag-region
    class="relative mx-auto flex items-center justify-between gap-2 bg-neutral-900/45 px-2 py-1 {runView
      ? 'w-[30rem]'
      : 'w-80'}"
  >
    {#if runView?.progress != null}
      <div class="absolute inset-x-0 bottom-0 h-0.5">
        <div
          class="h-full {runView.state === 'cancelled' ? 'bg-neutral-400/60' : 'bg-accent-500/80'}
            {runView.state === 'running' && !settings.app.general.lowPerformanceMode
            ? 'transition-[width] duration-1000 ease-linear'
            : ''}"
          style="width: {runView.progress * 100}%;"
        ></div>
      </div>
    {/if}
    <div class="flex items-center gap-1 truncate">
      {#if runView}
        <div data-tauri-drag-region class="shrink-0 tabular-nums">{runView.clock}</div>
      {:else}
        <div data-tauri-drag-region class="w-9">
          {durationPretty}
        </div>
      {/if}
      <div
        data-tauri-drag-region
        class="truncate"
        class:hidden={runView?.notice}
        title={enc.mapName && boss ? `Map: ${enc.mapName}` : undefined}
      >
        {settings.app.general.miniEdit
          ? "Edit Mode"
          : enc.encounter?.currentBoss
            ? enc.encounter.currentBoss.name
            : gameFlow.missing
              ? "No game connection"
              : (enc.mapName ?? "No Boss")}
      </div>
      <div data-tauri-drag-region class="text-neutral-300">
        {#if boss && settings.app.mini.bossHpBar && !runView}
          {#if bossTotalBars > 1}
            {bossCurrentBars}x
          {:else}
            {@render percentValue(bossCurrentPercentage.toFixed(0))}
          {/if}
        {/if}
      </div>
      {#if enc.bossStagger && !runView}
        <QuickTooltip tooltip={enc.bossStagger.tooltip}>
          <span
            data-tauri-drag-region
            class="flex items-center {enc.bossStagger.tone === 'broken' ? 'text-amber-300' : 'text-neutral-300'}"
          >
            {#if enc.bossStagger.tone === "locked"}<IconLock class="size-3" data-tauri-drag-region />{/if}
            {enc.bossStagger.tone === "normal" ? "STG " : ""}{enc.bossStagger.text}
          </span>
        </QuickTooltip>
      {/if}
    </div>
    <div data-tauri-drag-region class="flex items-center gap-1.5 text-nowrap">
      {#if enc.captureLoss}
        <QuickTooltip tooltip={enc.captureLoss}>
          <IconTriangleAlert class="size-3.5 text-yellow-300" data-tauri-drag-region />
        </QuickTooltip>
      {/if}
      {#if runView}
        {#if runView.notice}
          <span data-tauri-drag-region class="text-neutral-300">{runView.notice}</span>
        {:else}
          <span data-tauri-drag-region>
            {abbreviateNumber(shownRunDps.current)}<span class="text-xxs text-gray-300">&nbsp;DPS</span>
          </span>
          {#if runView.newBest}
            <span data-tauri-drag-region class="text-lime-300">New best</span>
          {/if}
          {#if runView.best}
            <span data-tauri-drag-region class={toneClass[runView.best.tone]}>{runView.best.short}</span>
          {/if}
          {#if runView.previous?.short}
            <span data-tauri-drag-region class={toneClass[runView.previous.tone]}>{runView.previous.short}</span>
          {/if}
          {#if runView.tag}
            <span data-tauri-drag-region class={runView.tag.clean ? "text-neutral-300" : "text-amber-300"}>
              {runView.tag.text}
            </span>
          {/if}
        {/if}
        {#if runView.unsaved}
          <span data-tauri-drag-region class="text-amber-300" title={runView.unsaved}>Not saved</span>
        {/if}
      {:else}
        {#if enc.bossPace}
          <QuickTooltip tooltip={enc.bossPace.tooltip}>
            <span data-tauri-drag-region class={enc.bossPace.muted ? "text-neutral-500" : ""}>{enc.bossPace.text}</span>
          </QuickTooltip>
        {/if}
        {#if enc.enrage}
          <QuickTooltip tooltip={enc.enrage.tooltip}>
            <span data-tauri-drag-region class={enrageClass[enc.enrage.tone]}>{enc.enrage.text}</span>
          </QuickTooltip>
        {/if}
        {#if enc.timeToKill}
          <span data-tauri-drag-region>TTK {enc.timeToKill}</span>
        {:else if !enc.bossPace && !enc.enrage}
          <span data-tauri-drag-region>Neha</span>
        {/if}
      {/if}
    </div>
  </div>
</div>
