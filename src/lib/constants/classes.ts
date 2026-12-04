import type { ClassMap } from "#lib/types.ts";

export const classesMap: ClassMap = {
  0: "Unknown",
  11: "Gladiator",
  12: "Templar",
  13: "Assassin",
  14: "Ranger",
  15: "Sorcerer",
  16: "Spiritmaster",
  17: "Cleric",
  18: "Chanter",
  19: "Brawler"
};

export const classNameToClassId: Record<string, number> = {
  Unknown: 0,
  Gladiator: 11,
  Templar: 12,
  Assassin: 13,
  Ranger: 14,
  Sorcerer: 15,
  Spiritmaster: 16,
  Cleric: 17,
  Chanter: 18,
  Brawler: 19
};

export const classList = [
  "Gladiator",
  "Templar",
  "Assassin",
  "Ranger",
  "Sorcerer",
  "Spiritmaster",
  "Cleric",
  "Chanter",
  "Brawler"
];

export type APTypes = "evolution" | "enlightenment" | "leap";
export const AP: Record<APTypes, [string, string]> = {
  evolution: ["Evolution", "text-amber-200"],
  enlightenment: ["Enlightenment", "text-sky-300"],
  leap: ["Leap", "text-lime-300"]
};
