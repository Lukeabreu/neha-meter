<script lang="ts">
  import {
    emitClickthrough,
    openMostRecentEncounter,
    openUrl,
    resetRequest,
    saveRequest,
    setClickthrough,
    toggleMeterPause,
    type NehaStatus
  } from "#lib/api.ts";
  import LiveShareButton from "#lib/components/LiveShareButton.svelte";
  import { nehaFeatures } from "#lib/neha/features.ts";
  import { fpsTone, pingTone, type StatusTone } from "#lib/neha/status.ts";
  import QuickTooltip from "#lib/components/QuickTooltip.svelte";
  import type { EncounterState } from "#lib/encounter.svelte.js";
  import {
    IconCamera,
    IconCopy,
    IconChevronDown,
    IconLock,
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
  import { abbreviateNumber, getClassIcon, takeScreenshot, timestampToMinutesAndSeconds } from "#lib/utils.ts";
  import { createDropdownMenu, melt } from "@melt-ui/svelte";
  import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
  import { MediaQuery } from "svelte/reactivity";
  import { fly } from "svelte/transition";

  let {
    enc,
    status,
    screenshotDiv,
    copyList
  }: { enc: EncounterState; status: NehaStatus; screenshotDiv?: HTMLElement; copyList?: () => void } = $props();

  const appWindow = getCurrentWebviewWindow();
  const toneClass: Record<StatusTone, string> = {
    good: "text-lime-300",
    fair: "text-amber-300",
    bad: "text-red-300"
  };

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
  const reduceMotion = new MediaQuery("(prefers-reduced-motion: reduce)");
  let localEntity = $derived(enc.encounter?.entities[enc.localPlayer]);
  let localClassColor = $derived.by(() => {
    if (settings.app.general.constantLocalPlayerColor) return settings.classColors["Local"];
    if (localEntity && Object.hasOwn(settings.classColors, localEntity.class)) {
      return settings.classColors[localEntity.class];
    }
    return "#fff";
  });

  function lockMeter() {
    misc.locked = !misc.locked;
    if (misc.locked) $open = false;
  }

  async function passClicksThrough() {
    await setClickthrough(true);
    misc.clickthrough = true;
    await emitClickthrough(true);
  }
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

{#snippet statusMetric(label: string, value: number, unit: string, tone: StatusTone, testid: string)}
  <span
    class="meter-status-pill {toneClass[tone]}"
    title="{label}: {value} {unit} ({tone})"
    aria-label="{label}: {value} {unit}"
    data-tone={tone}
    data-testid={testid}
  >
    <span class="meter-status-label">{label}</span>
    <span class="meter-status-value">{value}<span class="meter-status-unit">{unit}</span></span>
  </span>
{/snippet}

<div
  class="meter-header flex h-9 shrink-0 items-center border-b px-1 pr-2"
  style:--local-class-color={localClassColor}
  data-meter-surface
>
  <div data-tauri-drag-region class="flex w-full items-center justify-between">
    <!-- encounter info -->
    <!-- time, dmg, dps, ttk -->
    <div data-tauri-drag-region class="flex min-w-0 cursor-default items-center gap-1 overflow-hidden whitespace-nowrap">
      <div class="meter-identity" data-tauri-drag-region>
        <img
          src={localEntity ? getClassIcon(localEntity.classId) : "/images/icons/app.png"}
          alt=""
          class="meter-app-icon"
          data-tauri-drag-region
        />
        <div class="meter-identity-text" data-tauri-drag-region>
          <span
            class="meter-player-name"
            style:color={localEntity ? `color-mix(in oklab, ${localClassColor} 82%, white)` : undefined}
            data-tauri-drag-region
          >
            {enc.localPlayer || "Neha"}
          </span>
          {#if settings.app.general.showGearScore && localEntity?.combatPower}
            <span class="meter-player-cp" data-tauri-drag-region>{abbreviateNumber(localEntity.combatPower)} CP</span>
          {/if}
        </div>
      </div>
      <div data-tauri-drag-region class="meter-time w-10">
        {durationPretty}
      </div>
      <div class="meter-total-stats flex items-center gap-2">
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
        <div class="meter-header-status" aria-label="Live status">
          {#if settings.app.meter.showPing && status.ping_ms !== null}
            {@render statusMetric("PING", status.ping_ms, "ms", pingTone(status.ping_ms), "meter-ping")}
          {/if}
          {#if settings.app.meter.showFps && status.fps !== null}
            {@render statusMetric("FPS", status.fps, "", fpsTone(status.fps), "meter-fps")}
          {/if}
        </div>
        {#if minWidth.current}
          <button class="meter-icon-button group" onclick={() => openMostRecentEncounter()} aria-label="Open Recent Log">
            <QuickTooltip tooltip="Open Recent Log">
              <IconUndo class="size-4.5 group-hover:text-accent-300" />
            </QuickTooltip>
          </button>
        {/if}
        {#if showTwo.current && nehaFeatures.screenshot}
          <button class="meter-icon-button group" onclick={() => takeScreenshot(screenshotDiv)} aria-label="Take Screenshot">
            <QuickTooltip tooltip="Take Screenshot">
              <IconCamera class="size-4.5 group-hover:text-accent-300" />
            </QuickTooltip>
          </button>
        {/if}
        {#if showThree.current}
          <button class="meter-icon-button group" onclick={() => resetRequest()} aria-label="Reset Session">
            <QuickTooltip tooltip="Reset Session">
              <IconRefresh class="size-4 group-hover:text-accent-300" />
            </QuickTooltip>
          </button>
        {/if}
        {#if showFour.current}
          <button
            class="meter-icon-button group"
            onclick={() => toggleMeterPause()}
            aria-label={misc.paused ? "Resume Session" : "Pause Session"}
          >
            <QuickTooltip tooltip={misc.paused ? "Resume Session" : "Pause Session"}>
              {#if misc.paused}
                <IconPlay class="size-4.5 motion-safe:animate-pulse text-accent-400 group-hover:text-accent-300" />
              {:else}
                <IconPause class="size-4.5 opacity-80 group-hover:text-accent-300" />
              {/if}
            </QuickTooltip>
          </button>
        {/if}
        {#if copyList && settings.app.meter.copyButton}
          <button class="meter-icon-button group" onclick={copyList} data-testid="copy-list" aria-label="Copy List">
            <QuickTooltip tooltip="Copy this list as text for a chat">
              <IconCopy class="size-4 group-hover:text-accent-300" />
            </QuickTooltip>
          </button>
        {/if}
        {#if nehaFeatures.liveShare && settings.app.general.experimentalFeatures}
          <LiveShareButton />
        {/if}

        <button
          class="meter-icon-button meter-lock group text-accent-300"
          onclick={lockMeter}
          aria-label={misc.locked ? "Unlock Meter" : "Lock Meter"}
          aria-pressed={misc.locked}
          title={misc.locked ? "Unlock meter" : "Lock meter in place"}
          data-testid="lock-meter"
        >
          <IconLock class="size-4 group-hover:text-accent-200" />
        </button>

        <!-- dropdown menu trigger -->
        <button use:melt={$trigger} class="meter-icon-button" aria-label="More Meter Actions">
          <IconChevronDown
            class="size-4.5 transform transition-transform duration-150 motion-reduce:transition-none hover:text-accent-300 {$open
              ? '-rotate-180 text-accent-300'
              : ''}"
          />
        </button>

        <!-- minimize window -->
        <button class="meter-icon-button group" onclick={() => appWindow.hide()} aria-label="Minimize Meter">
          <QuickTooltip tooltip="Minimize">
            <IconMinus class="size-4.5 group-hover:text-accent-300" />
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
    class="noscroll flex flex-col gap-0.5 rounded-lg border border-white/10 bg-neutral-900/85 p-1 text-sm text-neutral-200 shadow-2xl {!minHeight.current
      ? 'max-h-20 overflow-y-scroll'
      : ''} {settings.app.general.accentColor}"
    data-meter-surface
    transition:fly={{ duration: reduceMotion.current ? 0 : 150, y: reduceMotion.current ? 0 : -10 }}
  >
    {#if !minWidth.current}
      <button
        use:melt={$item}
        class="meter-menu-item group"
        onclick={() => openMostRecentEncounter()}
      >
        <p class="group-hover:text-accent-500/80">Recent</p>
        <IconUndo class="size-5 group-hover:text-accent-500/80" />
      </button>
    {/if}
    {#if !showTwo.current && nehaFeatures.screenshot}
      <button
        use:melt={$item}
        class="meter-menu-item group"
        onclick={() => takeScreenshot(screenshotDiv)}
      >
        <p class="group-hover:text-accent-500/80">Screenshot</p>
        <IconCamera class="size-5 group-hover:text-accent-500/80" />
      </button>
    {/if}
    {#if !showThree.current}
      <button use:melt={$item} class="meter-menu-item group" onclick={() => resetRequest()}>
        <p class="group-hover:text-accent-500/80">Reset</p>
        <IconRefresh class="size-5 group-hover:text-accent-500/80" />
      </button>
    {/if}
    {#if !showFour.current}
      <button use:melt={$item} class="meter-menu-item group" onclick={() => toggleMeterPause()}>
        <p class="group-hover:text-accent-500/80">{misc.paused ? "Resume" : "Pause"}</p>
        {#if misc.paused}
          <IconPlay class="size-5 motion-safe:animate-pulse text-accent-500/80 group-hover:text-accent-500/80" />
        {:else}
          <IconPause class="size-5 opacity-80 group-hover:text-accent-500/80" />
        {/if}
      </button>
    {/if}
    <button
      use:melt={$item}
      class="meter-menu-item group"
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
        class="meter-menu-item group"
        onclick={() => (misc.dummyPanel = !misc.dummyPanel)}
      >
        <p class="group-hover:text-accent-500/80 {misc.dummyPanel ? 'text-accent-500/80' : ''}">Scarecrow</p>
        <IconSwords class="size-5 group-hover:text-accent-500/80 {misc.dummyPanel ? 'text-accent-500/80' : ''}" />
      </button>
    </QuickTooltip>
    <QuickTooltip tooltip="Clicks pass to the game; restore from the tray or Toggle Clickthrough shortcut" delay={300}>
      <button use:melt={$item} class="meter-menu-item group" onclick={passClicksThrough}>
        <p class="group-hover:text-accent-500/80">Clickthrough</p>
        <IconPointer class="size-5 group-hover:text-accent-500/80" />
      </button>
    </QuickTooltip>
    <button use:melt={$item} class="meter-menu-item group" onclick={() => openUrl("settings")}>
      <p class="group-hover:text-accent-500/80">Settings</p>
      <IconSettings class="size-5 group-hover:text-accent-500/80" />
    </button>
    <div use:melt={$arrow}></div>
  </div>
{/if}
