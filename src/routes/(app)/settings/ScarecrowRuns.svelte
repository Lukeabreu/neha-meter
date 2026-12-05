<script lang="ts">
  import { dummyRuns } from "#lib/neha/dummy.svelte.ts";
  import { dummyRunLengths } from "#lib/neha/dummyRun.ts";
  import type { NehaDummyLength } from "#lib/neha/types.ts";
  import { onMount } from "svelte";

  // A select value is a string, and "no limit" is null on the backend.
  const NO_LIMIT = "none";

  onMount(() => {
    let stop: (() => void) | undefined;
    let gone = false;
    void dummyRuns.watch().then((unlisten) => {
      if (gone) unlisten();
      else stop = unlisten;
    });
    return () => {
      gone = true;
      stop?.();
    };
  });
</script>

<div class="flex w-fit flex-col gap-2 rounded-md border border-neutral-700/60 p-3">
  <div>
    <div class="text-sm font-semibold">Scarecrow runs</div>
    <div class="text-xs text-neutral-300">
      Timed runs on a Training Scarecrow, compared with your best and your previous run. Only your own hits count.
    </div>
  </div>
  {#if dummyRuns.settings}
    <label class="flex items-center gap-2">
      <input
        type="checkbox"
        checked={dummyRuns.settings.auto}
        onchange={(event) => dummyRuns.setAuto(event.currentTarget.checked)}
        class="form-checkbox size-5 rounded-sm border-0 bg-neutral-700 checked:text-accent-600/80 focus:ring-0"
      />
      <div class="ml-5">
        <div class="text-sm">Start a Run on the First Hit</div>
        <div class="text-xs text-neutral-300">
          Your first hit on a Training Scarecrow starts a run, and the meter starts over with it.
        </div>
      </div>
    </label>
    <label class="flex items-center gap-2">
      <select
        value={dummyRuns.settings.length_s ?? NO_LIMIT}
        onchange={(event) => {
          const value = event.currentTarget.value;
          void dummyRuns.setLength(value === NO_LIMIT ? null : (Number(value) as NehaDummyLength));
        }}
        class="form-select w-28 rounded-md border-0 bg-neutral-700 py-1 text-sm focus:ring-0"
      >
        {#each dummyRunLengths as length (length.seconds)}
          <option value={length.seconds ?? NO_LIMIT}>{length.label}</option>
        {/each}
      </select>
      <div class="ml-5">
        <div class="text-sm">Run Length</div>
        <div class="text-xs text-neutral-300">
          A run without a limit ends 10 seconds after your last hit. A run under way keeps its length.
        </div>
      </div>
    </label>
  {:else}
    <div class="text-xs text-neutral-400">These settings are read from the meter, which has not answered yet.</div>
  {/if}
</div>
