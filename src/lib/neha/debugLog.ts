import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { debug, error, info, warn } from "@tauri-apps/plugin-log";

type Sink = (message: string) => Promise<void>;

let installed = false;

function describe(value: unknown): string {
  if (typeof value === "string") return value;
  if (value instanceof Error) return value.stack ?? `${value.name}: ${value.message}`;
  try {
    return JSON.stringify(value) ?? String(value);
  } catch {
    return String(value);
  }
}

/**
 * Sends console output, uncaught errors and navigation of this webview to the app log file.
 * Does nothing in a plain browser, where the settings pages can also be opened.
 */
export function installDebugLog(): (path: string) => void {
  if (installed || !("__TAURI_INTERNALS__" in window)) return () => {};
  installed = true;

  const label = getCurrentWebviewWindow().label;
  // A failing log call must never surface as a new console error, or it would loop.
  const send = (sink: Sink, parts: unknown[]) =>
    void sink(`[webview ${label}] ${parts.map(describe).join(" ")}`).catch(() => {});

  const levels: [keyof Pick<Console, "error" | "warn" | "info" | "log" | "debug">, Sink][] = [
    ["error", error],
    ["warn", warn],
    ["info", info],
    ["log", info],
    ["debug", debug],
  ];
  for (const [method, sink] of levels) {
    const original = console[method].bind(console);
    console[method] = (...parts: unknown[]) => {
      original(...parts);
      send(sink, parts);
    };
  }

  window.addEventListener("error", (event) => {
    send(error, [
      "uncaught error:",
      event.error ?? event.message,
      `at ${event.filename}:${event.lineno}:${event.colno}`,
    ]);
  });
  window.addEventListener("unhandledrejection", (event) => {
    send(error, ["unhandled rejection:", event.reason]);
  });

  send(info, [
    "loaded",
    window.location.pathname,
    `${window.innerWidth}x${window.innerHeight}`,
    `dpr=${window.devicePixelRatio}`,
  ]);
  return (path) => send(info, ["navigated to", path]);
}
