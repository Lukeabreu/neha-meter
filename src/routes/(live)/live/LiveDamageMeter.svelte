<script lang="ts">
  import DamageMeterPartySplit from "#lib/components/DamageMeterPartySplit.svelte";
  import NehaTab from "#lib/components/NehaTab.svelte";
  import PlayerBreakdown from "#lib/components/PlayerBreakdown.svelte";
  import { addToast } from "#lib/components/Toaster.svelte";
  import { onMeterTab } from "#lib/api.ts";
  import type { EncounterState } from "#lib/encounter.svelte.js";
  import { IconLock } from "#lib/icons.ts";
  import { noGameConnectionText, noGameConnectionTitle } from "#lib/neha/capture.ts";
  import { copyListText, type CopyList } from "#lib/neha/copyText.ts";
  import { gameFlow } from "#lib/neha/gameFlow.svelte.ts";
  import { misc, screenshot, settings } from "#lib/stores.svelte.js";
  import { MeterState, MeterTab, type Entity } from "#lib/types.ts";
  import { formatPlayerName, isNameValid } from "#lib/utils.ts";
  import { copyToClipboard } from "#lib/utils/clipboard.ts";
  import { listCopied, listNotCopied, missingInfo, nothingToCopy } from "#lib/utils/toasts.ts";
  import { onMount } from "svelte";

  import LiveBossInfo from "./LiveBossInfo.svelte";
  import LiveDummyRun from "./LiveDummyRun.svelte";
  import LiveEncounterInfo from "./LiveEncounterInfo.svelte";
  import LiveFooter from "./LiveFooter.svelte";

  let { enc }: { enc: EncounterState } = $props();

  let meterState = $state(MeterState.PARTY);
  let tab = $state(MeterTab.DAMAGE);
  let playerName = $state("");
  let player = $derived.by(() => {
    if (playerName && enc.encounter) {
      return enc.encounter.entities[playerName];
    }
  });

  function inspectPlayer(name: string) {
    meterState = MeterState.PLAYER;
    playerName = name;
    scrollToTop();
  }

  onMount(() => {
    const unlisten = onMeterTab((next) => {
      if (next !== MeterTab.DETAILS || settings.app.general.showDetails) {
        tab = next;
      }
    });
    return () => {
      unlisten.then((stop) => stop());
    };
  });

  $effect(() => {
    if (misc.raidInProgress) {
      reset();
    }
  });

  $effect(() => {
    misc.reset;
    reset();
  });

  $effect(() => {
    if (misc.missingInfo) {
      addToast(missingInfo);
    }
  });

  $effect(() => {
    if (enc.encounter && enc.duration > 0 && !misc.missingInfo) {
      if (enc.encounter.localPlayer === "You" || !isNameValid(enc.encounter.localPlayer)) {
        misc.missingInfo = true;
      }
    }
  });

  function reset() {
    meterState = MeterState.PARTY;
    enc.reset();
    playerName = "";
    misc.missingInfo = false;
  }

  function handleRightClick(e?: MouseEvent) {
    if (e) {
      e.preventDefault();
    }
    if (meterState === MeterState.PLAYER) {
      meterState = MeterState.PARTY;
      playerName = "";
      scrollToTop();
    }
  }
  const rowName = (entity: Entity) => formatPlayerName(entity).replace(/^💀 /, "") || entity.class;
  const skillRows = (entity: Entity) =>
    Object.values(entity.skills)
      .map((skill) => ({ name: skill.name, amount: skill.totalDamage }))
      .sort((a, b) => b.amount - a.amount);

  function shownList(): Omit<CopyList, "durationMs" | "fight"> | undefined {
    if (!enc.encounter) return undefined;
    if (tab === MeterTab.DAMAGE) {
      if (meterState === MeterState.PLAYER && player) {
        return { tab: "Skills", subject: rowName(player), unit: "", rows: skillRows(player) };
      }
      const rows = enc.players.map((p) => ({ name: rowName(p), amount: p.damageStats.damageDealt }));
      return { tab: "DPS", unit: "DPS", rows };
    }
    if (tab === MeterTab.TANK) {
      const rows = enc.playerDamageTakenSorted.map((p) => ({ name: rowName(p), amount: p.damageStats.damageTaken }));
      return { tab: "Damage Taken", unit: "DTPS", rows };
    }
    if (tab === MeterTab.PARTY_BUFFS) {
      const rows = enc.players.map((p) => ({ name: rowName(p), amount: p.neha?.healing ?? 0 }));
      return { tab: "Healing", unit: "HPS", rows: rows.sort((a, b) => b.amount - a.amount) };
    }
    if (tab === MeterTab.BOSS) {
      const skills = enc.encounter.neha?.enemySkills ?? [];
      const rows = skills.map((s) => ({ name: `${s.skill.name} · ${s.source}`, amount: s.damage }));
      return { tab: "Enemy Skills", unit: "", rows };
    }
    return undefined;
  }

  async function copyShownList() {
    const list = shownList();
    const fight = enc.encounter?.currentBossName || enc.mapName;
    const text = list ? copyListText({ ...list, fight, durationMs: enc.duration }) : "";
    if (!text) {
      addToast(nothingToCopy);
      return;
    }
    addToast((await copyToClipboard(text)) ? listCopied : listNotCopied);
  }

  function scrollToTop() {
    window.scrollTo(0, 0);
  }
  let screenshotDiv: HTMLDivElement | undefined = $state();

  let hovering = $state(false);
  // Hover brings the header back, so its menu stays reachable.
  let hideChrome = $derived(
    misc.clickthrough ||
      (!hovering &&
        !screenshot.state &&
        (settings.app.meter.minimal || (settings.app.meter.focusMode && misc.raidInProgress)))
  );
  let showBoss = $derived(Boolean(enc.encounter?.currentBoss) && settings.app.meter.bossInfo && !hideChrome);
  let showDummyRun = $derived(!misc.clickthrough && (enc.dummyRun !== undefined || misc.dummyPanel));
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class="relative h-full"
  bind:this={screenshotDiv}
  onmouseenter={() => (hovering = true)}
  onmouseleave={() => (hovering = false)}
>
  {#if misc.clickthrough}
    <div
      class="bar-text pointer-events-none absolute top-1 right-2 z-50 flex items-center gap-1 text-xxs font-medium tracking-wider text-neutral-200 uppercase"
      role="status"
      aria-label="Meter locked. Use the tray icon or Toggle Clickthrough shortcut to unlock."
      data-testid="meter-locked"
    >
      <IconLock class="size-3" aria-hidden="true" />
      Locked
    </div>
  {/if}
  {#if !hideChrome}
    <LiveEncounterInfo {enc} {screenshotDiv} copyList={copyShownList} />
  {/if}
  {#if showBoss && enc.encounter?.currentBoss}
    <LiveBossInfo
      boss={enc.encounter.currentBoss}
      stagger={enc.bossStagger}
      mapName={enc.mapName}
      place={enc.bossPlace}
    />
  {/if}
  {#if showDummyRun}
    <LiveDummyRun run={enc.dummyRun} origin={enc.encounter?.neha?.origin} />
  {/if}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class="{screenshot.state ? 'overflow-visible' : 'overflow-scroll'} select-none"
    style="height: {hideChrome ? (showDummyRun ? 'calc(100% - 3.25rem)' : '100%') : `calc(100% - 1.5rem - 1.75rem${showBoss ? ' - 1.75rem' : ''}${showDummyRun ? ' - 3.25rem' : ''})`};"
    oncontextmenu={handleRightClick}
  >
    {#if gameFlow.missing && !screenshot.state}
      <!-- In the flow of the list, above the rows, so it pushes them down and never lies on one. -->
      <div
        class="px-2 py-1 text-xs text-red-300"
        role="status"
        data-testid="no-game-connection"
        data-meter-surface
      >
        <span class="font-medium">{noGameConnectionTitle}</span>
        {noGameConnectionText}
      </div>
    {/if}
    {#if tab === MeterTab.DAMAGE}
      {#if meterState === MeterState.PARTY}
        <DamageMeterPartySplit {enc} {inspectPlayer} />
      {:else if meterState === MeterState.PLAYER && player !== undefined}
        <table class="relative isolate w-full table-fixed">
          <PlayerBreakdown entity={player} {enc} {handleRightClick} />
        </table>
      {/if}
    {:else if tab !== MeterTab.DETAILS || settings.app.general.showDetails}
      <NehaTab {tab} {enc} />
    {/if}
  </div>
  {#if !hideChrome}
    <LiveFooter bind:tab />
  {/if}
</div>
