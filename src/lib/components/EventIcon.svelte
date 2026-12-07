<script lang="ts">
  import type { EventId } from "#lib/neha/events.ts";

  let { id, class: className = "" }: { id: EventId; class?: string } = $props();
</script>

{#if id === "rift"}
  <svg class={className} viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
    {#each [0, 60, 120, 180, 240, 300] as rotation (rotation)}
      <path transform="rotate({rotation} 12 12)" d="M8.6 8 C10 3.4 16.8 0.8 22 4.6 C17.4 4 14.6 6.4 14 9.8 C12.6 8.4 10.6 7.8 8.6 8 Z" />
    {/each}
  </svg>
{:else if id === "shugo"}
  <svg class={className} viewBox="0 0 24 24" fill="currentColor" fill-rule="evenodd" aria-hidden="true">
    <path d="M5.2 10.2L4.2 3.2l5.4 3.9Q12 6.4 14.4 7.1l5.4-3.9-1 7Q21 13 19.6 16.6Q17.2 21 12 21Q6.8 21 4.4 16.6Q3 13 5.2 10.2ZM7.3 13a1.9 1.9 0 1 0 3.8 0a1.9 1.9 0 1 0-3.8 0ZM12.9 13a1.9 1.9 0 1 0 3.8 0a1.9 1.9 0 1 0-3.8 0ZM10.2 16.4Q12 18.6 13.8 16.4Q12 17.3 10.2 16.4Z" />
  </svg>
{:else if id === "raid"}
  <svg class={className} viewBox="0 0 24 24" fill="currentColor" fill-rule="evenodd" aria-hidden="true">
    <path d="M12 1.2L22.8 12L12 22.8L1.2 12ZM12 4L20 12L12 20L4 12ZM7.6 15.4C7.1 13.3 7.5 11.2 8.4 9.4C8.8 10.9 9.4 11.7 10.1 12.1C10.2 10 11 8.1 12 6.4C13 8.1 13.8 10 13.9 12.1C14.6 11.7 15.2 10.9 15.6 9.4C16.5 11.2 16.9 13.3 16.4 15.4Z" />
  </svg>
{:else if id === "battlefield"}
  <svg class={className} viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
    <g transform="rotate(45 12 12)">
      <path d="M12 1.5l1.6 2.2V14h-3.2V3.7z" /><rect x="8" y="14" width="8" height="1.9" rx=".9" /><rect x="11.1" y="15.9" width="1.8" height="4.2" /><circle cx="12" cy="21.2" r="1.3" />
    </g>
    <g transform="rotate(-45 12 12)" opacity=".75">
      <path d="M12 1.5l1.6 2.2V14h-3.2V3.7z" /><rect x="8" y="14" width="8" height="1.9" rx=".9" /><rect x="11.1" y="15.9" width="1.8" height="4.2" /><circle cx="12" cy="21.2" r="1.3" />
    </g>
  </svg>
{:else}
  <svg class={className} viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
    <path d="M20 12a8 8 0 1 1-2.4-5.7" /><path d="M20 3.5v4.5h-4.5" /><circle cx="12" cy="12" r="2.6" fill="currentColor" stroke="none" />
  </svg>
{/if}
