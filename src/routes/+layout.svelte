<script lang="ts">
  import type { Snippet } from "svelte";

  import { afterNavigate } from "$app/navigation";
  import { installDebugLog } from "#lib/neha/debugLog.ts";

  import "../app.css";
  import ThemeProvider from "./ThemeProvider.svelte";

  interface Props {
    children?: Snippet;
  }

  let { children }: Props = $props();

  const logNavigation = installDebugLog();
  afterNavigate(({ to }) => logNavigation(to?.url.pathname ?? "unknown"));
</script>

<svelte:window oncontextmenu={(e) => e.preventDefault()} />
<ThemeProvider />
{@render children?.()}
