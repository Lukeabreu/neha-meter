<script lang="ts">
  import type { NehaStatus } from "#lib/api.ts";
  import { screenshot, settings } from "#lib/stores.svelte.ts";
  import { MeterTab } from "#lib/types.ts";
  import { getVersion } from "@tauri-apps/api/app";

  let { tab = $bindable(), status }: { tab: MeterTab; status: NehaStatus } = $props();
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
