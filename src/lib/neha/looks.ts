import type { MeterSettings } from "#lib/settings.ts";

/** CSS font family of the live and mini meter; "inherit" keeps the app's font. */
export function meterFont(font: MeterSettings["font"]): string {
  if (font === "system") return "system-ui, sans-serif";
  if (font === "mono") return "ui-monospace, monospace";
  return '"Segoe UI", system-ui, sans-serif';
}

/** Height of a live meter row. */
export function rowHeight(height: MeterSettings["barHeight"]): string {
  if (height === "compact") return "1.5rem";
  if (height === "tall") return "2.25rem";
  return "1.75rem";
}

/** Strength of the live meter's glass surface; locking removes it completely. */
export function meterBackgroundAlpha(
  locked: boolean,
  transparent: boolean,
  background: number,
): number {
  if (locked) return 0;
  return (transparent ? 0.62 : 0.94) * background;
}
