<script lang="ts">
  import type { EncounterState } from "#lib/encounter.svelte.js";
  import {
    bossView,
    deathsView,
    partyView,
    playerEffectsView,
    selfView,
    tankPlayerView,
    tankView,
    type TabView
  } from "#lib/neha/tabs.ts";
  import { MeterTab } from "#lib/types.ts";

  import Back from "./Back.svelte";
  import NehaTabView from "./NehaTabView.svelte";
  import PlayerBreakdown from "./PlayerBreakdown.svelte";

  interface Props {
    tab: MeterTab;
    enc: EncounterState;
  }

  let { tab, enc }: Props = $props();

  let inspected = $state("");

  $effect(() => {
    tab;
    inspected = "";
  });

  const noFight: TabView = { sections: [], empty: "No fight yet." };

  let entity = $derived(inspected ? enc.encounter?.entities[inspected] : undefined);
  let self = $derived(enc.encounter ? enc.encounter.entities[enc.encounter.localPlayer] : undefined);

  let view = $derived.by((): TabView => {
    const encounter = enc.encounter;
    if (!encounter) return noFight;
    switch (tab) {
      case MeterTab.PARTY_BUFFS:
        return entity ? playerEffectsView(encounter, entity, false) : partyView(encounter);
      case MeterTab.SELF_BUFFS:
        return selfView(encounter);
      case MeterTab.TANK:
        return entity ? tankPlayerView(entity) : tankView(encounter);
      case MeterTab.BOSS:
        return bossView(encounter);
      case MeterTab.DETAILS:
        return deathsView(encounter);
      default:
        return noFight;
    }
  });

  function back(e?: MouseEvent) {
    if (!inspected) return;
    e?.preventDefault();
    e?.stopPropagation();
    inspected = "";
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div oncontextmenu={back} data-testid="neha-tab">
  {#if entity}
    <div class="flex h-6 items-center px-2 text-xs {enc.live ? '' : 'bg-neutral-900'}" data-meter-surface>
      <Back handleRightClick={() => back()} />
    </div>
  {/if}
  <NehaTabView {view} live={enc.live} inspect={(name) => (inspected = name)} />
  {#if tab === MeterTab.DETAILS && self && self.skills && Object.keys(self.skills).length > 0}
    <table class="relative isolate mt-1 w-full table-fixed">
      <PlayerBreakdown entity={self} {enc} />
    </table>
  {/if}
</div>
