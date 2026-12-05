export interface CopyRow {
  name: string;
  amount: number;
}

export interface CopyList {
  /** Name of the list, e.g. "DPS" or "Skills". */
  tab: string;
  /** Whose list it is, for a single player's skills. */
  subject?: string;
  fight?: string;
  durationMs: number;
  /** Per-second unit such as "DPS"; empty lists plain amounts. */
  unit: string;
  rows: CopyRow[];
}

/** Longer pastes are cut at a line end: game and voice chats refuse long messages. */
export const COPY_MAX = 4000;

const APP = "Neha Meter";

const oneLine = (value: string) => value.replace(/[\u0000-\u001f\u007f]/g, " ").trim();

export function compactNumber(n: number): string {
  const abs = Math.abs(n);
  if (abs >= 1e12) return +(n / 1e12).toFixed(2) + "t";
  if (abs >= 1e9) return +(n / 1e9).toFixed(2) + "b";
  if (abs >= 1e6) return +(n / 1e6).toFixed(1) + "m";
  if (abs >= 1e3) return +(n / 1e3).toFixed(1) + "k";
  return Math.round(n).toString();
}

function clock(ms: number): string {
  const sec = Math.max(0, Math.floor(ms / 1000));
  return `${Math.floor(sec / 60)}:${String(sec % 60).padStart(2, "0")}`;
}

function clip(text: string): string {
  if (text.length <= COPY_MAX) return text;
  const cut = text.lastIndexOf("\n", COPY_MAX);
  return cut > 0 ? text.slice(0, cut) : text.slice(0, COPY_MAX);
}

/**
 * A meter list as plain text to paste in a chat: one heading line, then every row with its
 * rank, value and share of the total. Empty when the list has no rows.
 */
export function copyListText(list: CopyList): string {
  const rows = list.rows.filter((row) => row.amount > 0);
  if (!rows.length) return "";
  const sec = Math.max(1, list.durationMs / 1000);
  const total = rows.reduce((sum, row) => sum + row.amount, 0);
  const value = (amount: number) => (list.unit ? `${compactNumber(amount / sec)} ${list.unit}` : compactNumber(amount));
  const share = (amount: number) => ((amount / total) * 100).toFixed(1);
  const head = [APP, list.tab, list.subject, list.fight, clock(list.durationMs)]
    .map((part) => oneLine(part ?? ""))
    .filter(Boolean)
    .join(" · ");
  const lines = [`${head} · total ${value(total)}`];
  rows.forEach((row, i) => lines.push(`${i + 1}. ${oneLine(row.name)} ${value(row.amount)} · ${share(row.amount)}%`));
  return clip(lines.join("\n"));
}
