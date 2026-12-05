<script lang="ts" module>
  export {
    damageValue,
    percentValue,
    rateValue,
    rateTooltip,
    extraHitsValue,
    dotValue,
    skillTooltip,
    middot,
    badTooltip,
    fadTooltip,
    difficultyColor
  };
</script>

<script lang="ts">
  import { EntityState } from "#lib/entity.svelte.ts";
  import type { Skill } from "#lib/types.ts";
  import { abbreviateNumberSplit, customRound } from "#lib/utils.ts";

  import SkillTooltip from "./tooltips/SkillTooltip.svelte";
</script>

{#snippet middot()}
  <div class="mx-1 text-neutral-400">&middot;</div>
{/snippet}

{#snippet skillTooltip(skill: Skill)}
  <SkillTooltip {skill} />
{/snippet}

<!-- Render value + units -->
{#snippet damageValue(val: [number | string, string])}
  {val[0]}<span class="text-xxs text-gray-300">{val[1]}</span>
{/snippet}

<!-- Render value + percent -->
{#snippet percentValue(val: string | number)}
  {val}<span class="text-xxs text-gray-300">%</span>
{/snippet}

<!-- Share of the direct hits; a dash when the counter was not sent or no direct hit landed -->
{#snippet rateValue(rate: number | null)}
  {#if rate == null}
    -
  {:else}
    {@render percentValue(customRound(rate))}
  {/if}
{/snippet}

{#snippet rateTooltip(count: number | undefined, direct: number)}
  {#if count == null}
    Not reported for this fight
  {:else}
    {count.toLocaleString()} of {Math.max(direct, 0).toLocaleString()} direct hits
  {/if}
{/snippet}

{#snippet extraHitsValue(hits: number | undefined, damage: number | undefined)}
  {#if hits}
    {hits}<span class="text-xxs text-gray-300">&nbsp;/&nbsp;</span>{@render damageValue(
      abbreviateNumberSplit(damage ?? 0)
    )}
  {:else}
    -
  {/if}
{/snippet}

{#snippet dotValue(damage: number | undefined, ticks: number | undefined)}
  {#if damage || ticks}
    {@render damageValue(abbreviateNumberSplit(damage ?? 0))}<span class="text-xxs text-gray-300"
      >&nbsp;({ticks ?? 0})</span
    >
  {:else}
    -
  {/if}
{/snippet}

{#snippet difficultyColor(difficulty: string)}
  <span
    class:text-yellow-300={difficulty === "Hard" || difficulty === "Extreme Hard" || difficulty === "Level 2"}
    class:text-amber-600={difficulty === "Inferno" || difficulty === "Challenge" || difficulty === "Trial"}
    class:text-cyan-400={difficulty === "Solo"}
    class:text-lime-300={difficulty === "Matching"}
    class:text-violet-400={difficulty === "Nightmare" || difficulty === "Extreme Nightmare"}
    class:text-purple-500={difficulty === "Extreme" || difficulty === "The First"}
    class:text-rose-300={difficulty === "Level 3"}
  >
    {difficulty}
  </span>
{/snippet}

{#snippet badTooltip(state: EntityState)}
  <span>
    Raw Back Attack
    {@render percentValue(state.baPercentage)}
  </span>
{/snippet}

{#snippet fadTooltip(state: EntityState)}
  <span>
    Raw Front Attack
    {@render percentValue(state.faPercentage)}
  </span>
{/snippet}
