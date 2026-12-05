<script lang="ts">
  import BossBreakdown from "#lib/components/BossBreakdown.svelte";
  import BossTable from "#lib/components/BossTable.svelte";
  import Buffs from "#lib/components/Buffs.svelte";
  import DamageMeterPartySplit from "#lib/components/DamageMeterPartySplit.svelte";
  import DamageTaken from "#lib/components/DamageTaken.svelte";
  import PlayerBreakdown from "#lib/components/PlayerBreakdown.svelte";
  import { addToast } from "#lib/components/Toaster.svelte";
  import type { EncounterState } from "#lib/encounter.svelte.js";
  import { noGameConnectionText, noGameConnectionTitle } from "#lib/neha/capture.ts";
  import { gameFlow } from "#lib/neha/gameFlow.svelte.ts";
  import { misc, screenshot, settings } from "#lib/stores.svelte.js";
  import { MeterState, MeterTab } from "#lib/types.ts";
  import { isNameValid } from "#lib/utils.ts";
  import { missingInfo } from "#lib/utils/toasts.ts";

  import LiveBossInfo from "./LiveBossInfo.svelte";
  import LiveDetails from "./LiveDetails.svelte";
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
  let focusedBoss = $state("");

  function inspectPlayer(name: string) {
    meterState = MeterState.PLAYER;
    playerName = name;
    scrollToTop();
  }

  function inspectBoss(name: string) {
    if (enc.encounter?.entities[name]) {
      focusedBoss = name;
      scrollToTop();
    }
  }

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
    focusedBoss = "";
    misc.missingInfo = false;
  }

  function handleRightClick(e?: MouseEvent) {
    if (e) {
      e.preventDefault();
    }
    if (meterState === MeterState.PLAYER) {
      meterState = MeterState.PARTY;
      playerName = "";
      focusedBoss = "";
      scrollToTop();
    }
  }
  function scrollToTop() {
    window.scrollTo(0, 0);
  }
  let screenshotDiv: HTMLDivElement | undefined = $state();

  let hovering = $state(false);
  // Hover brings the header back, so its menu stays reachable.
  let hideChrome = $derived(
    !hovering &&
      !screenshot.state &&
      (settings.app.meter.minimal || (settings.app.meter.focusMode && misc.raidInProgress))
  );
  let showBoss = $derived(Boolean(enc.encounter?.currentBoss) && settings.app.meter.bossInfo && !hideChrome);
  let showDummyRun = $derived(enc.dummyRun !== undefined || misc.dummyPanel);
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class="h-full"
  bind:this={screenshotDiv}
  onmouseenter={() => (hovering = true)}
  onmouseleave={() => (hovering = false)}
>
  {#if !hideChrome}
    <LiveEncounterInfo {enc} {screenshotDiv} />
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
      <div class="bg-black/50 px-2 py-1 text-xs text-red-400" role="status" data-testid="no-game-connection">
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
    {:else if tab === MeterTab.PARTY_BUFFS || tab === MeterTab.SELF_BUFFS}
      <Buffs {tab} {enc} focusedPlayer={player} {inspectPlayer} {handleRightClick} />
    {:else if tab === MeterTab.TANK}
      <DamageTaken {enc} />
    {:else if tab === MeterTab.BOSS}
      {#if !focusedBoss}
        <BossTable {enc} {inspectBoss} />
      {:else}
        <BossBreakdown {enc} boss={enc.encounter!.entities[focusedBoss]} handleRightClick={() => (focusedBoss = "")} />
      {/if}
    {:else if tab === MeterTab.DETAILS && settings.app.general.showDetails}
      <LiveDetails />
    {/if}
  </div>
  {#if !hideChrome}
    <LiveFooter bind:tab />
  {/if}
</div>
