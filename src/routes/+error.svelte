<script lang="ts">
  import { page } from "$app/state";
</script>

<div class="flex h-screen flex-col items-center justify-center gap-2 bg-neutral-800 p-4 text-center text-sm text-neutral-200">
  <p class="font-semibold">Something went wrong ({page.status})</p>
  <p class="break-all text-red-400">{page.error?.message}</p>
  <p class="text-xs text-neutral-400">The details are in the log file: Open Log Folder in the tray menu.</p>
  <button class="rounded bg-neutral-700 px-2 py-1 hover:bg-neutral-600" onclick={() => location.reload()}>Reload</button>
</div>
