<script lang="ts">
  import QuickTooltip from "#lib/components/QuickTooltip.svelte";
  import { percentValue } from "#lib/components/Snippets.svelte";
  import { EncounterState } from "#lib/encounter.svelte.ts";
  import { IconLock, IconTriangleAlert } from "#lib/icons.ts";
  import { nineveh, settings } from "#lib/stores.svelte.ts";
  import { EntityType } from "#lib/types.ts";
  import { getBossHpBars, timestampToMinutesAndSeconds } from "#lib/utils.ts";

  let { enc }: { enc: EncounterState } = $props();

  let durationPretty = $derived.by(() => {
    if (enc.duration <= 0) {
      return timestampToMinutesAndSeconds(0, false, false, true);
    } else {
      return timestampToMinutesAndSeconds(enc.duration, false, false, true);
    }
  });

  const enrageClass = { good: "text-lime-400", bad: "text-red-300", unknown: "text-neutral-300" };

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
  <div data-tauri-drag-region class="mx-auto flex w-80 items-center justify-between gap-2 bg-neutral-900/45 px-2 py-1">
    <div class="flex items-center gap-1 truncate">
      <div data-tauri-drag-region class="w-9">
        {durationPretty}
      </div>
      <div data-tauri-drag-region class="truncate" title={enc.mapName && boss ? `Map: ${enc.mapName}` : undefined}>
        {settings.app.general.miniEdit
          ? "Edit Mode"
          : enc.encounter?.currentBoss
            ? enc.encounter.currentBoss.name
            : !nineveh.connections.length
              ? "Go to Server Select"
              : (enc.mapName ?? "No Boss")}
      </div>
      <div data-tauri-drag-region class="text-neutral-300">
        {#if boss && settings.app.mini.bossHpBar}
          {#if bossTotalBars > 1}
            {bossCurrentBars}x
          {:else}
            {@render percentValue(bossCurrentPercentage.toFixed(0))}
          {/if}
        {/if}
      </div>
      {#if enc.bossStagger}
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
    </div>
  </div>
</div>
