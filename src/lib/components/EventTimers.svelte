<script lang="ts">
  import QuickTooltip from "#lib/components/QuickTooltip.svelte";
  import EventIcon from "#lib/components/EventIcon.svelte";
  import {
    EVENTS,
    eventRegion,
    eventSoundTransition,
    eventState,
    eventStatus,
    shouldShowEvent,
    untilText,
    type EventId
  } from "#lib/neha/events.ts";
  import { playChime } from "#lib/neha/sound.ts";
  import { settings } from "#lib/stores.svelte.ts";
  import { onMount } from "svelte";

  let now = $state(Date.now());
  const previous = new Map<EventId, { left: number; open: boolean }>();
  const states = $derived(
    EVENTS.map((definition) => ({
      definition,
      ...eventState(definition, now, eventRegion(settings.app.meter.eventRegion))
    }))
  );
  const visible = $derived.by(() =>
    states
      .filter(
        (view) =>
          !settings.app.meter.hiddenEvents.includes(view.definition.id) &&
          shouldShowEvent(
            settings.app.meter.eventUpcomingMin > 0,
            view.unknown,
            view.open,
            view.left,
            settings.app.meter.eventUpcomingMin || 5
          )
      )
      .toSorted((a, b) => Number(b.open) - Number(a.open) || a.left - b.left)
  );

  $effect(() => {
    if (!settings.app.meter.showEvents) {
      previous.clear();
      return;
    }
    let ring = false;
    let tick = false;
    for (const view of states) {
      const before = previous.get(view.definition.id);
      const transition = eventSoundTransition(
        before?.left,
        before?.open,
        !!view.definition.reset,
        view.open,
        view.left,
        view.unknown,
        Math.min(5, settings.app.meter.soundWarnMin)
      );
      ring ||= transition.ring;
      tick ||= transition.tick;
      previous.set(view.definition.id, { left: view.left, open: view.open });
    }
    if (
      settings.app.meter.eventSound &&
      (ring || tick) &&
      (settings.app.meter.soundAway || !document.hidden)
    ) {
      void playChime(settings.app.meter.eventSoundVolume, !ring, settings.app.meter.alertSound).catch(() => {});
    }
  });

  onMount(() => {
    const interval = setInterval(() => (now = Date.now()), 1000);
    return () => clearInterval(interval);
  });
</script>

{#snippet eventPanel()}
  <div class="event-panel">
    <h5>Event timers</h5>
    {#each visible as view (view.definition.id)}
      <div
        class="event-row {view.open ? 'open' : view.left <= (view.definition.soonMin ?? 2) * 60_000 ? 'soon' : ''}"
        style="--event-color: {view.definition.color}"
      >
        <EventIcon id={view.definition.id} class="event-row-icon" />
        <span class="event-name">{view.definition.name}</span>
        <span class="event-time">{eventStatus(view.definition, view)}</span>
      </div>
    {/each}
  </div>
{/snippet}

{#if settings.app.meter.showEvents}
  <QuickTooltip tooltip={eventPanel} placement="top">
    <div class="event-timers" data-testid="event-timers">
      {#each visible.slice(0, 3) as view, index (view.definition.id)}
        <span
          class="event-timer {view.open ? 'open' : view.left <= (view.definition.soonMin ?? 2) * 60_000 ? 'soon' : ''}"
          style="--event-color: {view.definition.color}"
          data-event={view.definition.id}
          data-open={view.open}
        >
          <span class="event-icon-wrap">
            <EventIcon id={view.definition.id} class="event-icon" />
            <span class="event-glow"><EventIcon id={view.definition.id} class="event-icon" /></span>
          </span>
          <span class="event-left">
            {view.open
              ? `${Math.ceil(view.left / 60_000)}m`
              : settings.app.meter.eventCountdown || index === 0
                ? untilText(view.left)
                : ""}
          </span>
        </span>
      {/each}
      {#if visible.length > 3}
        <span class="event-more">+{visible.length - 3}</span>
      {/if}
    </div>
  </QuickTooltip>
{/if}
