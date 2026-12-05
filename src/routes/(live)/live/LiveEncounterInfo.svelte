<script lang="ts">
  import { openMostRecentEncounter, openUrl, resetRequest, saveRequest, toggleMeterPause } from "#lib/api.ts";
  import LiveShareButton from "#lib/components/LiveShareButton.svelte";
  import { nehaFeatures } from "#lib/neha/features.ts";
  import QuickTooltip from "#lib/components/QuickTooltip.svelte";
  import type { EncounterState } from "#lib/encounter.svelte.js";
  import {
    IconCamera,
    IconCopy,
    IconChevronDown,
    IconMinus,
    IconPause,
    IconPlay,
    IconPointer,
    IconRefresh,
    IconSave,
    IconSettings,
    IconSwords,
    IconTriangleAlert,
    IconUndo
  } from "#lib/icons.ts";
  import { misc, screenshot, settings } from "#lib/stores.svelte.js";
  import { EntityType } from "#lib/types.ts";
  import { EasedNumber } from "#lib/utils/eased.svelte.ts";
  import { abbreviateNumber, takeScreenshot, timestampToMinutesAndSeconds } from "#lib/utils.ts";
  import { createDropdownMenu, melt } from "@melt-ui/svelte";
  import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
  import { MediaQuery } from "svelte/reactivity";
  import { fly } from "svelte/transition";

  let {
    enc,
    screenshotDiv,
    copyList
  }: { enc: EncounterState; screenshotDiv?: HTMLElement; copyList?: () => void } = $props();

  const appWindow = getCurrentWebviewWindow();

  const {
    elements: { menu, item, trigger, arrow },
    states: { open }
  } = createDropdownMenu({
    preventScroll: false
  });

  let durationPretty = $derived.by(() => {
    if (enc.duration <= 0) {
      return timestampToMinutesAndSeconds(0, false, false, true);
    } else {
      return timestampToMinutesAndSeconds(enc.duration, false, false, true);
    }
  });

  const shownDps = new EasedNumber(
    () => enc.dps,
    1,
    () => settings.app.general.lowPerformanceMode || (enc.encounter?.neha?.ended ?? false)
  );

  const enrageClass = { good: "text-lime-400", bad: "text-red-300", unknown: "text-neutral-300" };

  const minWidth = new MediaQuery("min-width: 460px");
  const showTwo = new MediaQuery("min-width: 470px");
  const showThree = new MediaQuery("min-width: 480px");
  const showFour = new MediaQuery("min-width: 490px");
  const showEnrage = new MediaQuery("min-width: 600px");
  const showPace = new MediaQuery("min-width: 680px");
  const minHeight = new MediaQuery("min-height: 200px");
</script>

{#snippet dataInfo(name: string, tooltip: string, data: string, dataTooltip: string, dataClass = "text-neutral-300")}
  <div class="flex items-center gap-1 tracking-tighter text-neutral-400" data-tauri-drag-region>
    <QuickTooltip {tooltip}>
      <div data-tauri-drag-region>{name}</div>
    </QuickTooltip>
    <QuickTooltip tooltip={dataTooltip}>
      <div data-tauri-drag-region class={dataClass}>
        {data}
      </div>
    </QuickTooltip>
  </div>
{/snippet}

<div class="flex h-7 items-center bg-neutral-900/80 px-1 pr-2">
  <div data-tauri-drag-region class="flex w-full items-center justify-between">
    <!-- encounter info -->
    <!-- time, dmg, dps, ttk -->
    <div data-tauri-drag-region class="flex min-w-0 cursor-default items-center gap-1 overflow-hidden whitespace-nowrap">
      {#if settings.app.general.bossOnlyDamage}
        <QuickTooltip tooltip="Boss Only Damage">
          <img src="/images/icons/app.png" alt="Boss Only Damage" class="size-5 shrink-0" data-tauri-drag-region />
        </QuickTooltip>
      {/if}
      <div data-tauri-drag-region class="w-10">
        {durationPretty}
      </div>
      <div class="flex items-center gap-2">
        {@render dataInfo(
          "T. DMG",
          "Total Damage Dealt",
          abbreviateNumber(enc.totalDamageDealt),
          enc.totalDamageDealt.toLocaleString()
        )}
        {@render dataInfo("T. DPS", "Total DPS", abbreviateNumber(shownDps.current), Math.round(enc.dps).toLocaleString())}
        {#if enc.bossPace && showPace.current}
          {@render dataInfo(
            "B. DPS",
            "Boss DPS, recent",
            enc.bossPace.text,
            enc.bossPace.tooltip,
            enc.bossPace.muted ? "text-neutral-500" : "text-neutral-300"
          )}
        {/if}
        {#if enc.timeToKill}
          {@render dataInfo("TTK", "Time to Kill", enc.timeToKill, enc.timeToKill)}
        {/if}
        {#if enc.enrage && showEnrage.current}
          {@render dataInfo("ENR", "Enrage", enc.enrage.text, enc.enrage.tooltip, enrageClass[enc.enrage.tone])}
        {/if}
        {#if enc.captureLoss}
          <QuickTooltip tooltip={enc.captureLoss}>
            <IconTriangleAlert class="size-4 text-yellow-300" data-tauri-drag-region />
          </QuickTooltip>
        {/if}
      </div>
    </div>

    {#if !screenshot.state}
      <!-- menu icons depending on how big window is -->
      <div class="flex shrink-0 items-center gap-0.5 text-neutral-300">
        {#if minWidth.current}
          <button class="group" onclick={() => openMostRecentEncounter()}>
            <QuickTooltip tooltip="Open Recent Log">
              <IconUndo class="size-5 group-hover:text-accent-500/80" />
            </QuickTooltip>
          </button>
        {/if}
        {#if showTwo.current && nehaFeatures.screenshot}
          <button class="group" onclick={() => takeScreenshot(screenshotDiv)}>
            <QuickTooltip tooltip="Take Screenshot">
              <IconCamera class="size-5 group-hover:text-accent-500/80" />
            </QuickTooltip>
          </button>
        {/if}
        {#if showThree.current}
          <button class="group" onclick={() => resetRequest()}>
            <QuickTooltip tooltip="Reset Session">
              <IconRefresh class="size-4.5 group-hover:text-accent-500/80" />
            </QuickTooltip>
          </button>
        {/if}
        {#if showFour.current}
          <button class="group" onclick={() => toggleMeterPause()}>
            <QuickTooltip tooltip={misc.paused ? "Resume Session" : "Pause Session"}>
              {#if misc.paused}
                <IconPlay class="size-5 animate-pulse text-accent-500/80 group-hover:text-accent-500/80" />
              {:else}
                <IconPause class="size-5 opacity-80 group-hover:text-accent-500/80" />
              {/if}
            </QuickTooltip>
          </button>
        {/if}
        {#if copyList && settings.app.meter.copyButton}
          <button class="group" onclick={copyList} data-testid="copy-list">
            <QuickTooltip tooltip="Copy this list as text for a chat">
              <IconCopy class="size-4.5 group-hover:text-accent-500/80" />
            </QuickTooltip>
          </button>
        {/if}
        {#if nehaFeatures.liveShare && settings.app.general.experimentalFeatures}
          <LiveShareButton />
        {/if}

        <!-- dropdown menu trigger -->
        <button use:melt={$trigger} class="">
          <IconChevronDown
            class="size-5 transform transition-all duration-300 hover:text-accent-500/80 {$open
              ? '-rotate-180 text-accent-500/80'
              : ''}"
          />
        </button>

        <!-- minimize window -->
        <button class="group" onclick={() => appWindow.hide()}>
          <QuickTooltip tooltip="Minimize">
            <IconMinus class="size-5 group-hover:text-accent-500/80" />
          </QuickTooltip>
        </button>
      </div>
    {/if}
  </div>
</div>

<!-- dropdown menu content -->
{#if $open}
  <div
    use:melt={$menu}
    class="noscroll flex flex-col gap-0.5 rounded-md bg-neutral-800/80 p-1 px-2 text-sm shadow-lg drop-shadow-lg backdrop-blur-xl {!minHeight.current
      ? 'max-h-20 overflow-y-scroll'
      : ''} {settings.app.general.accentColor} text-neutral-300"
    transition:fly={{ duration: 150, y: -10 }}
  >
    {#if !minWidth.current}
      <button
        use:melt={$item}
        class="group flex items-center justify-between gap-2"
        onclick={() => openMostRecentEncounter()}
      >
        <p class="group-hover:text-accent-500/80">Recent</p>
        <IconUndo class="size-5 group-hover:text-accent-500/80" />
      </button>
    {/if}
    {#if !showTwo.current && nehaFeatures.screenshot}
      <button
        use:melt={$item}
        class="group flex items-center justify-between gap-2"
        onclick={() => takeScreenshot(screenshotDiv)}
      >
        <p class="group-hover:text-accent-500/80">Screenshot</p>
        <IconCamera class="size-5 group-hover:text-accent-500/80" />
      </button>
    {/if}
    {#if !showThree.current}
      <button use:melt={$item} class="group flex items-center justify-between gap-2" onclick={() => resetRequest()}>
        <p class="group-hover:text-accent-500/80">Reset</p>
        <IconRefresh class="size-5 group-hover:text-accent-500/80" />
      </button>
    {/if}
    {#if !showFour.current}
      <button use:melt={$item} class="group flex items-center justify-between gap-2" onclick={() => toggleMeterPause()}>
        <p class="group-hover:text-accent-500/80">{misc.paused ? "Resume" : "Pause"}</p>
        {#if misc.paused}
          <IconPlay class="size-5 animate-pulse text-accent-500/80 group-hover:text-accent-500/80" />
        {:else}
          <IconPause class="size-5 opacity-80 group-hover:text-accent-500/80" />
        {/if}
      </button>
    {/if}
    <button
      use:melt={$item}
      class="group flex items-center justify-between gap-2"
      onclick={() => {
        if (enc.encounter) {
          saveRequest();
        }
      }}
    >
      <p class="group-hover:text-accent-500/80">Save</p>
      <IconSave class="size-5 group-hover:text-accent-500/80" />
    </button>
    <QuickTooltip tooltip="Timed runs on a Training Scarecrow: set a label and see your best and last run" delay={300}>
      <button
        use:melt={$item}
        class="group flex w-full items-center justify-between gap-2"
        onclick={() => (misc.dummyPanel = !misc.dummyPanel)}
      >
        <p class="group-hover:text-accent-500/80 {misc.dummyPanel ? 'text-accent-500/80' : ''}">Scarecrow</p>
        <IconSwords class="size-5 group-hover:text-accent-500/80 {misc.dummyPanel ? 'text-accent-500/80' : ''}" />
      </button>
    </QuickTooltip>
    <QuickTooltip tooltip="click icon in system tray to disable" delay={300}>
      <button
        use:melt={$item}
        class="group flex items-center justify-between gap-2"
        onclick={async () => {
          await appWindow.setIgnoreCursorEvents(true);
          misc.clickthrough = true;
        }}
      >
        <p class="group-hover:text-accent-500/80">Clickthrough</p>
        <IconPointer class="size-5 group-hover:text-accent-500/80" />
      </button>
    </QuickTooltip>
    <button use:melt={$item} class="group flex items-center justify-between gap-2" onclick={() => openUrl("settings")}>
      <p class="group-hover:text-accent-500/80">Settings</p>
      <IconSettings class="size-5 group-hover:text-accent-500/80" />
    </button>
    <div use:melt={$arrow}></div>
  </div>
{/if}
