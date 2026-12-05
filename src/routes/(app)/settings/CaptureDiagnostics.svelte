<script lang="ts">
  import { getCaptureDiagnostics } from "#lib/api.ts";
  import { onMount } from "svelte";

  type Row = Record<string, unknown>;

  let loaded = $state(false);
  let totals = $state<Row | null>(null);
  let flows = $state<Row[]>([]);

  const isRow = (value: unknown): value is Row => typeof value === "object" && value !== null && !Array.isArray(value);
  // Capture timestamps are clock readings, not quantities, so they stay ungrouped.
  const cell = (value: unknown, key = "") =>
    typeof value === "number"
      ? key.endsWith("_ms")
        ? String(value)
        : value.toLocaleString()
      : isRow(value)
        ? JSON.stringify(value)
        : String(value ?? "");

  // Flows nest their counters (reassembly, framing); one column per leaf keeps the table flat.
  const flatten = (row: Row, prefix = ""): Row =>
    Object.fromEntries(
      Object.entries(row).flatMap(([key, value]) =>
        isRow(value) ? Object.entries(flatten(value, `${prefix}${key}.`)) : [[`${prefix}${key}`, value]]
      )
    );

  async function refresh() {
    const result = await getCaptureDiagnostics();
    if (isRow(result)) {
      totals = isRow(result.totals) ? result.totals : null;
      const list = Object.values(result).find(Array.isArray) as unknown[] | undefined;
      flows = (list ?? []).filter(isRow).map((flow) => flatten(flow));
    } else {
      totals = null;
      flows = [];
    }
    loaded = true;
  }

  // Flows of different kinds carry different counters; a column nobody filled would only widen the table.
  let columns = $derived(
    [...new Set(flows.flatMap((flow) => Object.keys(flow)))].filter((column) =>
      flows.some((flow) => flow[column] !== null && flow[column] !== undefined)
    )
  );

  onMount(refresh);
</script>

<div class="flex flex-col gap-3 text-sm">
  <div class="flex items-center gap-2">
    <div class="text-neutral-300">Packet capture counters, per connection.</div>
    <button class="rounded-sm bg-neutral-700 px-2 py-1 hover:bg-neutral-600" onclick={refresh}>Refresh</button>
  </div>
  {#if !loaded}
    <div class="text-neutral-400">Loading...</div>
  {:else if !totals && !flows.length}
    <div class="text-neutral-400">No capture data. Start the game, or run the meter with live capture.</div>
  {:else}
    {#if totals}
      <div class="flex flex-wrap gap-x-4 gap-y-1">
        {#each Object.entries(totals) as [key, value]}
          <div class="flex gap-1">
            <span class="text-neutral-400">{key}</span>
            <span>{cell(value, key)}</span>
          </div>
        {/each}
      </div>
    {/if}
    {#if flows.length}
      <div class="overflow-x-auto">
        <table class="text-left text-xs">
          <thead class="text-neutral-400">
            <tr>
              {#each columns as column}
                <th class="px-2 py-1 font-normal">{column}</th>
              {/each}
            </tr>
          </thead>
          <tbody>
            {#each flows as flow}
              <tr class="odd:bg-neutral-800/40">
                {#each columns as column}
                  <td class="px-2 py-1 whitespace-nowrap">{cell(flow[column], column)}</td>
                {/each}
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    {/if}
  {/if}
</div>
