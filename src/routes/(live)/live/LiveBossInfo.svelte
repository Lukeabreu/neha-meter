<script lang="ts">
  import { bossHpBarColors } from "#lib/constants/encounters.ts";
  import { settings } from "#lib/stores.svelte.js";
  import type { Entity } from "#lib/types.ts";
  import QuickTooltip from "#lib/components/QuickTooltip.svelte";
  import type { EncounterState } from "#lib/encounter.svelte.js";
  import { IconLock } from "#lib/icons.ts";
  import { getBossHpBars } from "#lib/utils.ts";
  import { broadcastLiveMessage } from "#lib/utils/live.svelte.js";
  import { onDestroy } from "svelte";
  import { linear } from "svelte/easing";
  import { Tween } from "svelte/motion";

  let {
    boss,
    stagger,
    mapName,
    place
  }: { boss: Entity; stagger?: EncounterState["bossStagger"]; mapName?: string; place?: string } = $props();

  const staggerClass = { normal: "text-neutral-200", locked: "text-neutral-300", broken: "text-amber-300" };
  const staggerBar = { normal: "bg-amber-400/80", locked: "bg-neutral-400/80", broken: "bg-amber-300" };

  let bossHp = $derived(boss.currentHp < 0 ? 0 : boss.currentHp);
  let bossShield = $derived(boss.currentShield);
  let bossTotalBars = $derived.by(() => {
    if (settings.app.meter.bossHpBar) {
      return getBossHpBars(boss);
    } else {
      return 1;
    }
  });
  let bossCurrentBars = $derived.by(() => {
    if (bossTotalBars && !boss.isDead) {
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
    if (boss.isDead || bossHp < 0) {
      return 0;
    } else {
      return (bossHp / boss.maxHp) * 100;
    }
  });

  // [current bar color, next bar color]
  let bossBarColor = $derived([
    bossHpBarColors[bossCurrentBars % bossHpBarColors.length],
    bossHpBarColors[(bossCurrentBars - 1) % bossHpBarColors.length]
  ]);

  const tweenBossHpBar = new Tween(100, {
    duration: 200,
    easing: linear
  });

  $effect(() => {
    if (boss.isDead || bossHp <= 0) {
      tweenBossHpBar.set(0);
    } else if (bossHp !== boss.maxHp) {
      const bossHpPerBar = boss.maxHp / bossTotalBars;
      tweenBossHpBar.set(((bossHp % bossHpPerBar) / bossHpPerBar) * 100);
    } else {
      tweenBossHpBar.set(100);
    }
  });

  $effect.pre(() => {
    if (settings.app.general.experimentalFeatures) {
      broadcastLiveMessage({
        type: "bossStatus",
        data: {
          name: boss.name,
          isDead: boss.isDead,
          currentHp: boss.currentHp,
          maxHp: boss.maxHp,
          currentShield: boss.currentShield,
          totalBars: bossTotalBars,
          currentBars: bossCurrentBars
        }
      });
    }
  });

  onDestroy(() => {
    if (settings.app.general.experimentalFeatures) {
      broadcastLiveMessage({
        type: "bossStatus",
        data: null
      });
    }
  });
</script>

<div class="meter-boss bar-text relative isolate h-[22px] shrink-0 border-b select-none" data-meter-surface>
  <!-- hp bar background -->
  {#if bossHp}
    {#if bossShield}
      <div class="absolute -z-10 h-full w-full bg-neutral-400/95"></div>
    {:else}
      <!-- current bar color -->
      <div
        class="meter-boss-fill absolute -z-10 h-full"
        style="background-color: rgb(from {bossBarColor[0]} r g b / {0.8}); width: {tweenBossHpBar.current}%;"
      ></div>
      {#if bossTotalBars > 1 && bossCurrentBars > 1}
        <!-- next bar color (i.e. background bar) -->
        <div
          class="absolute -z-20 h-full w-full"
          style="background-color: rgb(from {bossBarColor[1]} r g b / {0.8});"
        ></div>
      {/if}
      {#if settings.app.meter.splitBossHpBar}
        <div class="absolute flex h-full w-full justify-evenly divide-x divide-neutral-900/50">
          <div class="grow"></div>
          <div class="grow"></div>
          <div class="grow"></div>
          <div class="grow"></div>
        </div>
      {/if}
    {/if}
  {/if}

  <!-- boss info -->
  <div class="relative h-full px-[7px] text-[11px] leading-[22px] tracking-tight">
    <div class="flex h-full items-center justify-between gap-2">
      <div class="flex min-w-0 items-baseline gap-1 {stagger ? 'pl-14' : ''}">
        <div class="meter-boss-name min-w-0 truncate font-semibold">
          {#if mapName}
            <QuickTooltip tooltip="Map: {mapName}">{boss.name}</QuickTooltip>
          {:else}
            {boss.name}
          {/if}
        </div>
        {#if place}
          <div class="min-w-0 truncate text-neutral-300/70">{place}</div>
        {/if}
      </div>
      <div
        class="flex shrink-0 items-baseline gap-1"
        title="{bossHp.toLocaleString()} / {boss.maxHp.toLocaleString()} HP{bossShield > 0 ? ` + ${bossShield.toLocaleString()} shield` : ''}"
      >
        {#if boss.isDead || bossHp <= 0}
          <span>Dead</span>
        {:else}
          <span>{bossCurrentPercentage.toFixed(1)}%</span>
          {#if bossCurrentBars > 1}<span>{bossCurrentBars}x</span>{/if}
        {/if}
      </div>
    </div>
  </div>
  {#if stagger}
    <div class="absolute inset-y-0 left-0 pl-2 text-xs tracking-tight">
      <QuickTooltip tooltip={stagger.tooltip} class="flex h-full items-center gap-0.5 {staggerClass[stagger.tone]}">
        {#if stagger.tone === "broken"}
          {stagger.text}
        {:else}
          <span class="text-neutral-400">STG</span>
          {#if stagger.tone === "locked"}<IconLock class="size-3" />{/if}
          {stagger.text}
        {/if}
      </QuickTooltip>
    </div>
    <div class="absolute inset-x-0 bottom-0 h-0.5">
      <div class="h-full {staggerBar[stagger.tone]}" style="width: {stagger.tone === 'broken' ? 100 : stagger.fraction * 100}%;"></div>
    </div>
  {/if}
</div>
