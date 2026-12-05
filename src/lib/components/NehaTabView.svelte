<script lang="ts">
  import type { TabView } from "#lib/neha/tabs.ts";
  import { settings } from "#lib/stores.svelte.js";

  import QuickTooltip from "./QuickTooltip.svelte";

  interface Props {
    view: TabView;
    live: boolean;
    inspect?: (name: string) => void;
  }

  let { view, live, inspect }: Props = $props();

  function barColor(className: string | undefined): string {
    const color = className ? settings.classColors[className] : undefined;
    if (!color) return "rgb(115 115 115 / 0.35)";
    return live && !settings.app.meter.showClassColors ? "transparent" : `rgb(from ${color} r g b / 0.6)`;
  }
</script>

{#if view.empty}
  <p class="px-2 py-1 text-xs text-neutral-300" data-testid="tab-empty">{view.empty}</p>
{:else}
  <div class="flex flex-col {live ? '' : 'gap-2'}">
    {#each view.sections as section (section.key)}
      <table class="relative isolate w-full table-fixed">
        <thead class="z-40 h-6 {live ? 'sticky top-0 backdrop-blur-lg' : ''}">
          <tr class="bg-neutral-900 tracking-tight">
            <th class="w-full truncate px-2 text-left font-normal">
              {section.title}
              {#if section.note}
                <span class="text-xxs text-neutral-400">{section.note}</span>
              {/if}
            </th>
            {#each section.columns as column (column.label)}
              <th class="{column.wide ? 'w-24' : 'w-14'} font-normal">
                <QuickTooltip tooltip={column.tooltip}>{column.label}</QuickTooltip>
              </th>
            {/each}
          </tr>
        </thead>
        <tbody class="relative z-10 bar-text text-neutral-200">
          {#each section.rows as row (row.key)}
            <tr
              class="h-7 {row.inspect ? 'cursor-pointer' : ''} {row.inspect && settings.app.general.underlineHovered
                ? 'hover:underline'
                : ''}"
              onclick={() => row.inspect && inspect?.(row.inspect)}
            >
              <td class="truncate px-2" title={row.labelTitle}>
                {row.label}
                {#if row.sub}
                  <span class="text-xxs text-neutral-400">{row.sub}</span>
                {/if}
              </td>
              {#each row.cells as cell, i (i)}
                <td class="truncate pr-2 text-right" title={cell.title}>{cell.text}</td>
              {/each}
              <td
                class="absolute left-0 -z-10 h-7 px-2 py-1"
                style="background-color: {barColor(row.className)}; width: {row.bar}%"
              ></td>
            </tr>
          {/each}
        </tbody>
      </table>
    {/each}
  </div>
{/if}
