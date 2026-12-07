<script lang="ts">
  import type { NehaStatus } from "#lib/api.ts";
  import EventTimers from "#lib/components/EventTimers.svelte";
  import { IconZap } from "#lib/icons.ts";
  import { screenshot, settings } from "#lib/stores.svelte.ts";
  import { fpsTone, pingTone, type StatusTone } from "#lib/neha/status.ts";
  import { MeterTab } from "#lib/types.ts";
  import { getVersion } from "@tauri-apps/api/app";

  let { tab = $bindable(), status }: { tab: MeterTab; status: NehaStatus } = $props();
  const toneClass: Record<StatusTone, string> = {
    good: "text-lime-300",
    fair: "text-amber-300",
    bad: "text-red-300"
  };
</script>

{#snippet meterTab(name: string, t: MeterTab)}
  <button
    class="meter-tab {tab === t ? 'meter-tab-active' : ''}"
    aria-pressed={tab === t}
    onclick={() => (tab = t)}
  >
    {name}
  </button>
{/snippet}
<div class="meter-footer flex h-7 shrink-0 items-center justify-between gap-1 border-t px-1 text-neutral-300 select-none" data-meter-surface>
  <div
    class="meter-footer-tabs flex h-full items-center {screenshot.state ? 'overflow-visible' : 'overflow-x-auto'} text-xs"
    aria-label="Meter views"
  >
    {@render meterTab("DPS", MeterTab.DAMAGE)}
    {@render meterTab("PARTY", MeterTab.PARTY_BUFFS)}
    {@render meterTab("SELF", MeterTab.SELF_BUFFS)}
    {@render meterTab("TANK", MeterTab.TANK)}
    {@render meterTab("BOSS", MeterTab.BOSS)}
    {#if settings.app.general.showDetails}
      {@render meterTab("DETAILS", MeterTab.DETAILS)}
    {/if}
  </div>
  <EventTimers />
  <div class="meter-footer-status flex items-center gap-1.5 px-1 tracking-tighter">
    {#if settings.app.meter.showPing && status.ping_ms !== null}
      <span
        class="meter-status-pill meter-footer-pill {toneClass[pingTone(status.ping_ms)]}"
        data-tone={pingTone(status.ping_ms)}
        data-testid="footer-ping"
        aria-label="Ping: {status.ping_ms} ms"
      >
        <span class="meter-status-label">PING</span>
        <span class="meter-status-value">{status.ping_ms}<span class="meter-status-unit">ms</span></span>
      </span>
    {/if}
    {#if settings.app.meter.showFps && status.fps !== null}
      <span
        class="meter-status-pill meter-footer-pill {toneClass[fpsTone(status.fps)]}"
        data-tone={fpsTone(status.fps)}
        data-testid="footer-fps"
        aria-label="FPS: {status.fps}"
      >
        <span class="meter-status-label">FPS</span>
        <span class="meter-status-value">{status.fps}</span>
      </span>
    {/if}
    {#if settings.app.meter.showEnergy && status.energy !== null}
      <span
        class="meter-status-pill meter-footer-pill text-white"
        data-testid="footer-energy"
        aria-label="Character energy: {status.energy}{status.energy_bonus ? ` plus ${status.energy_bonus}` : ''}"
      >
        <IconZap class="meter-energy-icon" aria-hidden="true" />
        <span class="meter-status-value">
          {status.energy}
          {#if status.energy_bonus !== null && status.energy_bonus > 0}
            <span class="meter-energy-bonus text-sky-300" data-testid="footer-energy-bonus">+{status.energy_bonus}</span>
          {/if}
        </span>
      </span>
    {/if}
    <div class="text-xs">Neha</div>
    <div class="text-xs text-neutral-500">
      {#await getVersion()}
        v
      {:then version}
        v{version}
      {/await}
    </div>
  </div>
</div>
