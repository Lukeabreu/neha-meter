export interface Aion2ClassDefinition {
  id: number;
  name: string;
  icon: string;
  color: string;
}

export const aion2Classes: Aion2ClassDefinition[] = [
  { id: 11, name: "Gladiator", icon: "gladiator", color: "#5CC3D9" },
  { id: 12, name: "Templar", icon: "templar", color: "#7FA8F5" },
  { id: 13, name: "Assassin", icon: "assassin", color: "#A3D65A" },
  { id: 14, name: "Ranger", icon: "ranger", color: "#4FCF9B" },
  { id: 15, name: "Sorcerer", icon: "sorcerer", color: "#B08CF0" },
  { id: 16, name: "Spiritmaster", icon: "spiritmaster", color: "#DB74D0" },
  { id: 17, name: "Cleric", icon: "cleric", color: "#F3D660" },
  { id: 18, name: "Chanter", icon: "chanter", color: "#E07D2C" },
  { id: 19, name: "Brawler", icon: "brawler", color: "#EE8A6C" }
];

// The upstream meter hides players whose class id is 0, so an actor whose class is not
// known yet still needs a non-zero id to get a row.
export const unknownAion2Class: Aion2ClassDefinition = {
  id: 1,
  name: "Unknown",
  icon: "unknown",
  color: "#8A8FA3"
};

export const aion2ClassById = new Map(aion2Classes.map((definition) => [definition.id, definition]));
export const aion2ClassByName = new Map(aion2Classes.map((definition) => [definition.name, definition]));

export const defaultAion2ClassColors = Object.fromEntries(
  [...aion2Classes, unknownAion2Class].map((definition) => [definition.name, definition.color])
);

// The defaults before the game's own party frame colours were adopted.
const previousClassColors: Record<string, string> = {
  Gladiator: "#E75A5A",
  Templar: "#5AA9E6",
  Assassin: "#9B6BD6",
  Ranger: "#5BC46B",
  Sorcerer: "#B678F0",
  Spiritmaster: "#48C7C2",
  Cleric: "#F0C85A",
  Chanter: "#E58BB4",
  Brawler: "#D88B45"
};

/**
 * A saved colour that still equals the old default was never picked by the user, so it follows
 * the default to its new value. Any other colour is a choice and stays.
 */
export function migrateClassColors(saved: Record<string, unknown>): Record<string, unknown> {
  const migrated = { ...saved };
  for (const [name, previous] of Object.entries(previousClassColors)) {
    const value = saved[name];
    if (typeof value === "string" && value.toLowerCase() === previous.toLowerCase()) {
      migrated[name] = defaultAion2ClassColors[name];
    }
  }
  return migrated;
}
