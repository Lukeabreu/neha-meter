<script lang="ts">
  import { getStatus, setFpsEnabled, type NehaStatus } from "#lib/api.ts";
  import { screenshot, settings } from "#lib/stores.svelte.ts";
  import { MeterTab } from "#lib/types.ts";
  import { getVersion } from "@tauri-apps/api/app";
  import { onMount } from "svelte";

  let { tab = $bindable() }: { tab: MeterTab } = $props();
  let status = $state<NehaStatus>({ ping_ms: null, energy: null, fps: null });

  $effect(() => {
    void setFpsEnabled(settings.app.meter.showFps).catch((error) => console.warn("set_fps_enabled failed", error));
  });

  onMount(() => {
    let active = true;
    let reading = false;
    const update = async () => {
      if (reading) return;
      reading = true;
      try {
        const latest = await getStatus();
        if (active) status = latest;
      } catch (error) {
        console.warn("get_status failed", error);
      } finally {
        reading = false;
      }
    };
    void update();
    const interval = setInterval(() => {
      if (settings.app.meter.showPing || settings.app.meter.showFps || settings.app.meter.showEnergy) {
        void update();
      }
    }, 1000);
    return () => {
      active = false;
      clearInterval(interval);
      void setFpsEnabled(false);
    };
  });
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
<div class="meter-footer flex h-6 shrink-0 items-center justify-between border-t px-1 text-neutral-300 select-none" data-meter-surface>
  <div class="flex h-full items-center {screenshot.state ? 'overflow-visible' : 'overflow-x-scroll'} text-xs">
    {@render meterTab("DPS", MeterTab.DAMAGE)}
    {@render meterTab("PARTY", MeterTab.PARTY_BUFFS)}
    {@render meterTab("SELF", MeterTab.SELF_BUFFS)}
    {@render meterTab("TANK", MeterTab.TANK)}
    {@render meterTab("BOSS", MeterTab.BOSS)}
    {#if settings.app.general.showDetails}
      {@render meterTab("DETAILS", MeterTab.DETAILS)}
    {/if}
  </div>
  <div class="meter-footer-status flex items-center gap-1 px-1 tracking-tighter">
    {#if settings.app.meter.showPing && status.ping_ms !== null}
      <span class="text-xs text-neutral-300" title="Ping" data-testid="meter-ping">{status.ping_ms} ms</span>
    {/if}
    {#if settings.app.meter.showFps && status.fps !== null}
      <span class="text-xs text-neutral-300" title="Frames per second" data-testid="meter-fps">{status.fps} FPS</span>
    {/if}
    {#if settings.app.meter.showEnergy && status.energy !== null}
      <span class="text-xs text-neutral-300" title="Character energy" data-testid="meter-energy">{status.energy} EN</span>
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
