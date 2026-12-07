export type StatusTone = "good" | "fair" | "bad";

export function pingTone(pingMs: number): StatusTone {
  if (pingMs < 80) return "good";
  if (pingMs < 120) return "fair";
  return "bad";
}

export function fpsTone(fps: number): StatusTone {
  if (fps >= 60) return "good";
  if (fps >= 30) return "fair";
  return "bad";
}
