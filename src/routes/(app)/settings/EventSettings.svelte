<script lang="ts">
  import { EVENTS, type EventId } from "#lib/neha/events.ts";
  import { playChime } from "#lib/neha/sound.ts";
  import { settings } from "#lib/stores.svelte.ts";

  function toggleEvent(id: EventId, checked: boolean) {
    const hidden = new Set(settings.app.meter.hiddenEvents);
    if (checked) hidden.delete(id);
    else hidden.add(id);
    settings.app.meter.hiddenEvents = [...hidden];
  }
</script>

<div class="mt-4 flex flex-col gap-2 border-t border-neutral-700/60 pt-4">
  <div class="text-sm font-medium">Event Timers</div>
  <label class="flex items-center gap-2">
    <input type="checkbox" bind:checked={settings.app.meter.showEvents} class="form-checkbox size-5 rounded-sm border-0 bg-neutral-700 checked:text-accent-600/80 focus:ring-0" />
    <div class="ml-5">
      <div class="text-sm">Show Event Timers</div>
      <div class="text-xs text-neutral-300">Show Shugo Festival, Spacetime Rift, invasion, arena and daily reset in the header.</div>
    </div>
  </label>

  {#if settings.app.meter.showEvents}
    <div class="ml-8 grid gap-2 md:grid-cols-2">
      {#each EVENTS as definition (definition.id)}
        <label class="flex items-center gap-2 text-sm">
          <input
            type="checkbox"
            checked={!settings.app.meter.hiddenEvents.includes(definition.id)}
            onchange={(event) => toggleEvent(definition.id, event.currentTarget.checked)}
            class="form-checkbox size-4 rounded-sm border-0 bg-neutral-700 checked:text-accent-600/80 focus:ring-0"
          />
          <span style="color: {definition.color}">{definition.name}</span>
        </label>
      {/each}
    </div>
    <label class="ml-8 flex items-center gap-2">
      <input type="checkbox" bind:checked={settings.app.meter.eventCountdown} class="form-checkbox size-5 rounded-sm border-0 bg-neutral-700 checked:text-accent-600/80 focus:ring-0" />
      <div class="ml-5">
        <div class="text-sm">Countdown on Every Event</div>
        <div class="text-xs text-neutral-300">Show the remaining time beside every icon, not just the next event.</div>
      </div>
    </label>
    <div class="ml-8 flex flex-wrap items-center gap-3">
      <label class="flex items-center gap-2 text-sm">
        <span>Show events</span>
        <select bind:value={settings.app.meter.eventUpcomingMin} class="rounded-lg bg-neutral-700 py-1 text-sm">
          <option value={0}>Always</option>
          <option value={5}>From 5 min before</option>
          <option value={10}>From 10 min before</option>
          <option value={15}>From 15 min before</option>
        </select>
      </label>
      <label class="flex items-center gap-2 text-sm">
        <span>Region</span>
        <select bind:value={settings.app.meter.eventRegion} class="rounded-lg bg-neutral-700 py-1 text-sm">
          <option value={0}>Automatic</option>
          <option value={1}>North America · East</option>
          <option value={2}>North America · West</option>
          <option value={3}>Europe</option>
          <option value={4}>South America</option>
          <option value={5}>Korea</option>
        </select>
      </label>
    </div>
  {/if}
</div>

<div class="mt-4 flex flex-col gap-2 border-t border-neutral-700/60 pt-4">
  <div class="text-sm font-medium">Sound Alerts</div>
  <label class="flex items-center gap-2">
    <input
      type="checkbox"
      bind:checked={settings.app.meter.eventSound}
      onchange={() => {
        if (settings.app.meter.eventSound) {
          void playChime(settings.app.meter.eventSoundVolume, false, settings.app.meter.alertSound).catch(() => {});
        }
      }}
      class="form-checkbox size-5 rounded-sm border-0 bg-neutral-700 checked:text-accent-600/80 focus:ring-0"
    />
    <div class="ml-5">
      <div class="text-sm">Enable Event Sound</div>
      <div class="text-xs text-neutral-300">Play a chime when an event opens and at daily reset.</div>
    </div>
  </label>

  {#if settings.app.meter.eventSound}
    <div class="ml-8 flex flex-col gap-2">
      <label class="flex items-center gap-3 text-sm">
        <span>Volume</span>
        <input type="range" min="0" max="100" step="5" bind:value={settings.app.meter.eventSoundVolume} class="w-44 accent-accent-500" />
        <span class="w-10 text-xs text-neutral-300">{settings.app.meter.eventSoundVolume}%</span>
      </label>
      <div class="flex items-center gap-2">
        <select
          bind:value={settings.app.meter.alertSound}
          onchange={() => void playChime(settings.app.meter.eventSoundVolume, false, settings.app.meter.alertSound).catch(() => {})}
          class="rounded-lg bg-neutral-700 py-1 text-sm"
          aria-label="Alert sound"
        >
          <option value="wood">Wooden</option>
          <option value="bell">Glass bell</option>
          <option value="shimmer">Shimmer</option>
          <option value="ping">Crystal ping</option>
          <option value="pluck">Soft pluck</option>
          <option value="found">Discovery</option>
        </select>
        <button
          type="button"
          class="rounded-md bg-neutral-700 px-3 py-1 text-sm hover:bg-neutral-600"
          onclick={() => void playChime(settings.app.meter.eventSoundVolume, false, settings.app.meter.alertSound).catch(() => {})}
        >
          Play
        </button>
      </div>
      <label class="flex items-center gap-2 text-sm">
        <input type="checkbox" bind:checked={settings.app.meter.soundAway} class="form-checkbox size-4 rounded-sm border-0 bg-neutral-700 checked:text-accent-600/80 focus:ring-0" />
        <span>Play while tabbed out</span>
      </label>
      <label class="flex items-center gap-2 text-sm">
        <span>Heads-up</span>
        <select bind:value={settings.app.meter.soundWarnMin} class="rounded-lg bg-neutral-700 py-1 text-sm">
          <option value={0}>Off</option>
          <option value={1}>1 min</option>
          <option value={2}>2 min</option>
          <option value={3}>3 min</option>
          <option value={4}>4 min</option>
          <option value={5}>5 min</option>
        </select>
      </label>
    </div>
  {/if}
</div>
