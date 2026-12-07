<script module lang="ts">
  import type { LogColumn } from "#lib/column.ts";
  import type { EncounterState } from "#lib/encounter.svelte.js";
  import { EntityState } from "#lib/entity.svelte.js";
  import { EntityType } from "#lib/types.ts";
  import { abbreviateNumber, abbreviateNumberSplit, customRound } from "#lib/utils.ts";

  import QuickTooltip from "./QuickTooltip.svelte";
  import { badTooltip, damageValue, fadTooltip, percentValue, rateTooltip, rateValue } from "./Snippets.svelte";

  export { skillInterruptsTooltip, unbuffedDamageTooltip, unbuffedDpsTooltip };

  export const logColumns: LogColumn<EncounterState, EntityState>[] = [
    // Dead for
    {
      show(enc) {
        if (!enc.curSettings.deathTime) return false;
        return enc.anyDead;
      },
      headerText: "Dead",
      headerTooltip: "Dead for",
      value: deadFor,
      valueTooltip: null
    },

    // Number of deaths
    {
      show(enc) {
        if (!enc.curSettings.deathTime) return false;
        return enc.multipleDeaths;
      },
      headerText: "Deaths",
      headerTooltip: "Death Count",
      value: deaths,
      valueTooltip: null,
      width: "w-14"
    },

    // Number of grabs
    {
      show(enc) {
        if (!enc.curSettings.incapacitatedTime) return false;
        return enc.anyPlayerGrabbed;
      },
      headerText: "GRAB",
      headerTooltip: "Number of times grabbed",
      value: grabs,
      valueTooltip: null,
      width: "w-14"
    },

    // Incapacitation time
    {
      show(enc) {
        if (!enc.curSettings.incapacitatedTime) return false;
        return enc.anyPlayerIncapacitated;
      },
      headerText: "INCAP",
      headerTooltip: "Time under control: stunned, knocked down, airborne, pulled, rooted and the like. Overlaps count once.",
      value: incap,
      valueTooltip: incapTooltip
    },

    // Damage dealt
    {
      show(enc) {
        return enc.curSettings.damage || enc.live;
      },
      headerText: "DMG",
      headerTooltip: "Damage Dealt",
      value: damage,
      valueTooltip: damageTooltip,
      width: "w-15"
    },

    // Damage percentage
    {
      show(enc) {
        if (!enc.curSettings.damagePercent) return false;
        return !enc.isSolo;
      },
      headerText: "D%",
      headerTooltip: "Damage %",
      value: damagePct,
      valueTooltip: null
    },

    // Unbuffed damage dealt
    {
      show(enc) {
        if (!enc.curSettings.unbuffedDamage) return false;
        return enc.anyUnbuffedDamage || enc.anyUdpsContributions;
      },
      headerText: "uDMG",
      headerTooltip: "Unbuffed Damage Dealt (damage dealt excluding buffs or debuffs from the support)",
      value: unbuffedDamage,
      valueTooltip: unbuffedDamageTooltip,
      width: "w-15"
    },

    // Neutral damage
    {
      show(enc) {
        if (!enc.curSettings.ndmg) return false;
        return enc.anyRdpsContributions;
      },
      headerText: "nDMG",
      headerTooltip: "Damage without what other players' effects added to it",
      value: ndmg,
      valueTooltip: ndmgTooltip,
      width: "w-15"
    },

    // Raid damage
    {
      show(enc) {
        if (!enc.curSettings.rdmg) return false;
        return enc.anyRdpsContributions;
      },
      headerText: "rDMG",
      headerTooltip:
        "Damage with effects credited to whoever cast them: own damage, minus what others' effects added to it, plus what this player's effects added to others",
      value: rdmg,
      valueTooltip: rdmgTooltip,
      width: "w-15"
    },

    // Damage per second
    {
      show(enc) {
        return enc.curSettings.dps;
      },
      headerText: "DPS",
      headerTooltip: "Damage per second",
      value: dps,
      valueTooltip: dpsTooltip,
      width: "w-14"
    },

    // Net damage per second
    {
      show(enc) {
        if (!enc.curSettings.ndps) return false;
        return enc.anyRdpsContributions;
      },
      headerText: "nDPS",
      headerTooltip: "nDMG per second: damage without what other players' effects added to it",
      value: ndps,
      valueTooltip: ndpsTooltip,
      width: "w-14"
    },

    // Raid damage per second
    {
      show(enc) {
        if (!enc.curSettings.rdps) return false;
        return enc.anyRdpsContributions;
      },
      headerText: "rDPS",
      headerTooltip:
        "rDMG per second: effects credited to whoever cast them. Buff credit only moves damage between players, so the party total does not change",
      value: rdps,
      valueTooltip: rdpsTooltip,
      width: "w-14"
    },

    // Unbuffed damage per second
    {
      show(enc) {
        if (!enc.curSettings.unbuffedDps) return false;
        return enc.anyUnbuffedDamage || enc.anyUdpsContributions;
      },
      headerText: "uDPS",
      headerTooltip: "Unbuffed Damage per second (DPS excluding buffs or debuffs from the support)",
      value: unbuffedDps,
      valueTooltip: unbuffedDpsTooltip,
      width: "w-14"
    },

    // Healing per second
    {
      show(enc) {
        return (enc.curSettings.hps && enc.anyHealing) || enc.anyHealOnly;
      },
      headerText: "HPS",
      headerTooltip: "Healing per second done to players",
      value: hps,
      valueTooltip: hpsTooltip,
      width: "w-14"
    },

    // Support contribution percentage
    {
      show(enc) {
        if (!enc.curSettings.supportContrib) return false;
        return enc.anyUdpsContributions;
      },
      headerText: "Con%",
      headerTooltip: "Support's % contribution to total party damage via buffs",
      value: supportContribPct,
      valueTooltip: supportContribTooltip
    },

    // rDPS contribution percentage
    {
      show(enc) {
        if (!enc.curSettings.rdpsContrib) return false;
        return enc.anyRdpsContributions;
      },
      headerText: "rCon%",
      headerTooltip:
        "For a player whose effects added more to others than they got: the share of the party's damage those effects added. For the others: the share of their damage that others' effects added",
      value: rdpsContribPct,
      valueTooltip: rdpsContribTooltip,
      width: "w-14"
    },

    // Crit rate
    {
      show(enc) {
        return enc.curSettings.critRate;
      },
      headerText: "CRIT",
      headerTooltip: "Crit %",
      value: critPct,
      valueTooltip: null
    },

    // Crit damage percentage
    {
      show(enc) {
        return enc.curSettings.critDmg;
      },
      headerText: "CDMG",
      headerTooltip: "% Damage that Crit",
      value: critDmgPct,
      valueTooltip: null,
      width: "w-14"
    },

    // Perfect rate
    {
      show(enc) {
        return enc.curSettings.perfectRate && enc.anyPerfect;
      },
      headerText: "PERF",
      headerTooltip: "Perfect %: direct hits that were perfect",
      value: perfectPct,
      valueTooltip: perfectTooltip
    },

    // Double rate
    {
      show(enc) {
        return enc.curSettings.doubleRate && enc.anyDouble;
      },
      headerText: "DBL",
      headerTooltip: "Double %: direct hits that dealt double damage",
      value: doublePct,
      valueTooltip: doubleTooltip
    },

    // Front attack percentage
    {
      show(enc) {
        if (!enc.curSettings.frontAtk) return false;
        return !enc.curSettings.positionalDmgPercent && enc.anyFrontAtk;
      },
      headerText: "F.A",
      headerTooltip: "Front Attack %",
      value: faPct,
      valueTooltip: null
    },

    // Front attack damage percentage
    {
      show(enc) {
        if (!enc.curSettings.frontAtk) return false;
        return enc.curSettings.positionalDmgPercent && enc.anyFrontAtk;
      },
      headerText: "F.AD%",
      headerTooltip: "Front Attack Damage %",
      value: fadPct,
      valueTooltip: fadTooltip,
      width: "w-14"
    },

    // Back attack percentage
    {
      show(enc) {
        if (!enc.curSettings.backAtk) return false;
        return !enc.curSettings.positionalDmgPercent && enc.anyBackAtk;
      },
      headerText: "B.A",
      headerTooltip: "Back Attack %",
      value: baPct,
      valueTooltip: null
    },

    // Back attack damage percentage
    {
      show(enc) {
        if (!enc.curSettings.backAtk) return false;
        return enc.curSettings.positionalDmgPercent && enc.anyBackAtk;
      },
      headerText: "B.AD%",
      headerTooltip: "Back Attack Damage %",
      value: badPct,
      valueTooltip: badTooltip,
      width: "w-14"
    },

    // Stagger
    {
      show(enc) {
        return enc.curSettings.stagger && enc.anyStagger;
      },
      headerText: "STAG",
      headerTooltip: "Stagger dealt: boss stagger gauge taken by the player's hits",
      value: stagger,
      valueTooltip: staggerTooltip
    },

    // Skill Interrupts
    {
      show(enc) {
        return enc.curSettings.skillInterrupts && enc.anySkillInterrupts;
      },
      headerText: "INT",
      headerTooltip: "Skills interrupted by paralysis, push, crowd control, grab, or other effects",
      value: skillInterrupts,
      valueTooltip: skillInterruptsTooltip,
      width: "w-10"
    },

    // Counters
    {
      show(enc) {
        return enc.curSettings.counters && enc.anyCounters;
      },
      headerText: "CTR",
      headerTooltip: "Counters",
      value: counters,
      valueTooltip: null,
      width: "w-10"
    }
  ];
</script>

{#snippet deadFor(state: EntityState)}
  {#if state.entity.isDead}
    {state.deadFor}
  {/if}
{/snippet}

{#snippet deaths(state: EntityState)}
  {#if state.entity.damageStats.deaths > 0}
    {state.entity.damageStats.deaths}
  {:else}
    -
  {/if}
{/snippet}

{#snippet grabs(state: EntityState)}
  {#if state.grabCount > 0}
    {state.grabCount}
  {:else}
    -
  {/if}
{/snippet}

{#snippet incap(state: EntityState)}
  {#if state.entity.entityType === EntityType.ESTHER}
    -
  {:else}
    {(state.incapacitatedTimeMs.total / 1000).toFixed(1)}s
  {/if}
{/snippet}

{#snippet incapTooltip(state: EntityState)}
  {#if state.entity.entityType === EntityType.ESTHER}
    N/A
  {:else if state.entity.neha?.controls}
    <div class="-mx-px flex flex-col space-y-1 py-px text-xs font-normal">
      {#each state.entity.neha.controls as control (`${control.id}-${control.by}`)}
        <span>{control.name}{control.by ? ` by ${control.by}` : ""}: {(control.time_ms / 1000).toFixed(1)}s</span>
      {:else}
        <span>Not under control</span>
      {/each}
    </div>
  {:else}
    {@const { knockDown, paralysis, cc, grab } = state.incapacitatedTimeMs}
    <div class="-mx-px flex flex-col space-y-1 py-px text-xs font-normal">
      <span>Knockdowns: {(knockDown / 1000).toFixed(1)}s</span>
      <span>Paralysis: {(paralysis / 1000).toFixed(1)}s</span>
      <span>Crowd control: {(cc / 1000).toFixed(1)}s</span>
      <span>Grabbed: {(grab / 1000).toFixed(1)}s</span>
    </div>
  {/if}
{/snippet}

{#snippet damage(state: EntityState)}
  {@render damageValue(state.damageDealtString)}
{/snippet}

{#snippet damageTooltip(state: EntityState)}
  {state.damageDealt.toLocaleString()}
{/snippet}

{#snippet assistedMark(amount: number)}
  {#if amount > 0}<span class="text-neutral-400">*</span>{/if}
{/snippet}

{#snippet assistedNote(amount: number, whose: string)}
  {#if amount > 0}
    <span class="text-neutral-400">
      * {abbreviateNumber(amount, 2)} dealt under {whose} effects with no confirmed value yet: counted as assisted, not credited
    </span>
  {/if}
{/snippet}

{#snippet ndmg(state: EntityState)}
  {@render damageValue(state.ndmgString)}{@render assistedMark(state.assistedReceived)}
{/snippet}

{#snippet ndmgTooltip(state: EntityState)}
  <div class="-mx-px flex flex-col space-y-1 py-px text-xs font-normal">
    <span>{state.baseDamage.toLocaleString()}</span>
    {@render assistedNote(state.assistedReceived, "others'")}
  </div>
{/snippet}

{#snippet rdmg(state: EntityState)}
  {@render damageValue(state.rdmgString)}{@render assistedMark(state.assistedReceived + state.assistedGiven)}
{/snippet}

{#snippet rdmgTooltip(state: EntityState)}
  <div class="-mx-px flex flex-col space-y-1 py-px text-xs font-normal">
    <span>{state.rdamage.toLocaleString()}</span>
    {@render assistedNote(state.assistedReceived, "others'")}
    {@render assistedNote(state.assistedGiven, "this player's")}
  </div>
{/snippet}

{#snippet dps(state: EntityState)}
  {@render damageValue(state.dpsString)}
{/snippet}

{#snippet dpsTooltip(state: EntityState)}
  {state.dps.toLocaleString()}
{/snippet}

{#snippet ndps(state: EntityState)}
  {@render damageValue(state.ndpsString)}{@render assistedMark(state.assistedReceived)}
{/snippet}

{#snippet ndpsTooltip(state: EntityState)}
  <div class="-mx-px flex flex-col space-y-1 py-px text-xs font-normal">
    <span>nDPS: {state.ndps.toLocaleString()}</span>
    <span>Own damage: {abbreviateNumber(state.baseDamage, 2)}</span>
    <span>From others' effects: {abbreviateNumber(state.entity.damageStats.rdpsDamageReceived, 2)}</span>
    {@render assistedNote(state.assistedReceived, "others'")}
  </div>
{/snippet}

{#snippet rdps(state: EntityState)}
  {@render damageValue(state.rdpsString)}{@render assistedMark(state.assistedReceived + state.assistedGiven)}
{/snippet}

{#snippet rdpsTooltip(state: EntityState)}
  <div class="-mx-px flex flex-col space-y-1 py-px text-xs font-normal">
    <span>rDPS: {state.rdps.toLocaleString()}</span>
    <span>Own damage: {abbreviateNumber(state.baseDamage, 2)}</span>
    <span>To others: +{abbreviateNumber(state.entity.damageStats.rdpsDamageGiven, 2)}</span>
    <span>From others: −{abbreviateNumber(state.entity.damageStats.rdpsDamageReceived, 2)}</span>
    {@render assistedNote(state.assistedReceived, "others'")}
    {@render assistedNote(state.assistedGiven, "this player's")}
  </div>
{/snippet}

{#snippet damagePct(state: EntityState)}
  {@render percentValue(state.damagePercentage)}
{/snippet}

{#snippet critPct(state: EntityState)}
  {@const rolled = state.entity.neha?.rolledCritRate}
  {#if state.encounter.curSettings.rolledCritRate && rolled != null}
    <QuickTooltip tooltip="Crit % without guaranteed crits. Raw: {state.critPercentage}%">
      {@render percentValue(customRound(rolled * 100))}
    </QuickTooltip>
  {:else}
    {@render percentValue(state.critPercentage)}
  {/if}
{/snippet}

{#snippet critDmgPct(state: EntityState)}
  {@render percentValue(state.critDmgPercentage)}
{/snippet}

{#snippet perfectPct(state: EntityState)}
  {@render rateValue(state.perfectRate)}
{/snippet}

{#snippet perfectTooltip(state: EntityState)}
  {@render rateTooltip(state.outcomes?.perfect_hits, state.directHits)}
{/snippet}

{#snippet doublePct(state: EntityState)}
  {@render rateValue(state.doubleRate)}
{/snippet}

{#snippet doubleTooltip(state: EntityState)}
  {@render rateTooltip(state.outcomes?.double_hits, state.directHits)}
{/snippet}

{#snippet hps(state: EntityState)}
  {#if state.healing > 0 || state.hps > 0}
    {@render damageValue(abbreviateNumberSplit(state.hps))}
  {:else}
    -
  {/if}
{/snippet}

{#snippet hpsTooltip(state: EntityState)}
  Healing done: {Math.round(state.healing).toLocaleString()}
{/snippet}

{#snippet faPct(state: EntityState)}
  {@render percentValue(state.faPercentage)}
{/snippet}

{#snippet fadPct(state: EntityState)}
  {@render percentValue(state.fadPercentage)}
{/snippet}

{#snippet baPct(state: EntityState)}
  {@render percentValue(state.baPercentage)}
{/snippet}

{#snippet badPct(state: EntityState)}
  {@render percentValue(state.badPercentage)}
{/snippet}

{#snippet counters(state: EntityState)}
  {#if state.entity.entityType === EntityType.ESTHER}
    -
  {:else}
    {state.entity.skillStats.counters}
  {/if}
{/snippet}

{#snippet skillInterrupts(state: EntityState)}
  {#if state.entity.entityType === EntityType.ESTHER || state.skillInterrupts.total === 0}
    -
  {:else}
    {state.skillInterrupts.total}
  {/if}
{/snippet}

{#snippet skillInterruptsTooltip(state: EntityState)}
  {#if state.entity.entityType === EntityType.ESTHER || state.skillInterrupts.total === 0}
    N/A
  {:else}
    {@const { paralysis, push, crowdControl, grab, other } = state.skillInterrupts}
    <div class="-mx-px flex flex-col space-y-1 py-px text-xs font-normal">
      <span>Paralysis: {paralysis}</span>
      <span>Push: {push}</span>
      <span>Crowd control: {crowdControl}</span>
      <span>Grab: {grab}</span>
      <span>Other: {other}</span>
    </div>
  {/if}
{/snippet}

{#snippet stagger(state: EntityState)}
  {#if state.entity.damageStats.stagger > 0}
    {@render damageValue(abbreviateNumberSplit(state.entity.damageStats.stagger))}
  {:else}
    -
  {/if}
{/snippet}

{#snippet staggerTooltip(state: EntityState)}
  {state.entity.damageStats.stagger ? state.entity.damageStats.stagger.toLocaleString() : "N/A"}
{/snippet}

{#snippet unbuffedDamage(state: EntityState)}
  {#if state.hasUdpsContributions}
    {@render damageValue(state.totalDamageBuffedString)}
  {:else if !state.anyUnbuffedDamage}
    -
  {:else}
    {@render damageValue(abbreviateNumberSplit(state.entity.damageStats.unbuffedDamage))}
  {/if}
{/snippet}

{#snippet unbuffedDamageTooltip(state: EntityState)}
  {#if state.hasUdpsContributions}
    <div class="-mx-px flex flex-col space-y-1 py-px text-xs font-normal">
      <span>Total Damage Buffed: {abbreviateNumber(state.totalDamageBuffed, 2)}</span>
    </div>
  {:else if !state.anyUnbuffedDamage}
    N/A
  {:else}
    {@const unbuffed = state.entity.damageStats.unbuffedDamage}
    {@const buffed = state.damageDealt - unbuffed}
    <div class="-mx-px flex flex-col space-y-1 py-px text-xs font-normal">
      <span>Base: {abbreviateNumber(unbuffed, 2)}</span>
      <span>Buffed: {abbreviateNumber(buffed, 2)}</span>
    </div>
  {/if}
{/snippet}

{#snippet unbuffedDps(state: EntityState)}
  {#if state.hasUdpsContributions}
    {@render damageValue(state.totalDpsBuffedString)}
  {:else if !state.anyUnbuffedDamage}
    -
  {:else}
    {@render damageValue(abbreviateNumberSplit(state.unbuffedDps))}
  {/if}
{/snippet}

{#snippet unbuffedDpsTooltip(state: EntityState)}
  {#if state.hasUdpsContributions}
    <div class="-mx-px flex flex-col space-y-1 py-px text-xs font-normal">
      <span>Buff DPS: {abbreviateNumber(state.totalDpsBuffed, 2)}</span>
    </div>
  {:else if !state.anyUnbuffedDamage}
    N/A
  {:else}
    {@const unbuffed = state.unbuffedDps}
    {@const buffed = state.dps - unbuffed}
    <div class="-mx-px flex flex-col space-y-1 py-px text-xs font-normal">
      <span>Base: {abbreviateNumber(unbuffed, 2)}</span>
      <span>Buffed: {abbreviateNumber(buffed, 2)}</span>
      {#if state.dps > 0}
        <span>Contribution: {((buffed / state.dps) * 100).toFixed(1)}%</span>
      {/if}
    </div>
  {/if}
{/snippet}

{#snippet supportContribPct(state: EntityState)}
  {#if state.hasUdpsContributions}
    {@render percentValue(customRound(state.supportContribPercent))}
  {:else if state.anyUnbuffedDamage}
    {@const buffed = state.damageDealt - state.entity.damageStats.unbuffedDamage}
    {@render percentValue(customRound((buffed / state.damageDealt) * 100))}
  {:else}
    -
  {/if}
{/snippet}

{#snippet supportContribTooltip(state: EntityState)}
  {#if state.hasUdpsContributions}
    The support contributed {customRound(state.supportContribPercent)}% damage to the party with primary buffs
  {:else if state.anyUnbuffedDamage}
    {@const buffed = state.damageDealt - state.entity.damageStats.unbuffedDamage}
    The support contributed {customRound((buffed / state.damageDealt) * 100)}% of the damage from primary buffs
  {/if}
{/snippet}

{#snippet rdpsContribPct(state: EntityState)}
  {#if state.rdpsContribDamage > 0}
    {@render percentValue(customRound(state.rdpsContribPercent))}{@render assistedMark(
      state.rdpsGiver ? state.assistedGiven : state.assistedReceived
    )}
  {:else}
    -
  {/if}
{/snippet}

{#snippet rdpsContribTooltip(state: EntityState)}
  {#if state.rdpsContribDamage > 0}
    <div class="-mx-px flex flex-col space-y-1 py-px text-xs font-normal">
      {#if state.rdpsGiver}
        <div>
          Effects of this player added {customRound(state.rdpsContribPercent)}% of the party's damage
        </div>
        <div>
          Given: {abbreviateNumber(state.entity.damageStats.rdpsDamageGiven, 2)}
        </div>
        {@render assistedNote(state.assistedGiven, "this player's")}
      {:else}
        <div>
          Others' effects added {customRound(state.rdpsContribPercent)}% of this player's damage
        </div>
        <div>
          Received: {abbreviateNumber(state.entity.damageStats.rdpsDamageReceived, 2)}
        </div>
        {@render assistedNote(state.assistedReceived, "others'")}
      {/if}
    </div>
  {:else}
    N/A
  {/if}
{/snippet}
