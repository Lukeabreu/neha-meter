export interface Aion2ClassDefinition {
  id: number;
  name: string;
  icon: string;
  color: string;
}

export const aion2Classes: Aion2ClassDefinition[] = [
  { id: 11, name: "Gladiator", icon: "gladiator", color: "#E75A5A" },
  { id: 12, name: "Templar", icon: "templar", color: "#5AA9E6" },
  { id: 13, name: "Assassin", icon: "assassin", color: "#9B6BD6" },
  { id: 14, name: "Ranger", icon: "ranger", color: "#5BC46B" },
  { id: 15, name: "Sorcerer", icon: "sorcerer", color: "#B678F0" },
  { id: 16, name: "Elementalist", icon: "elementalist", color: "#48C7C2" },
  { id: 17, name: "Cleric", icon: "cleric", color: "#F0C85A" },
  { id: 18, name: "Chanter", icon: "chanter", color: "#E58BB4" },
  { id: 19, name: "Fighter", icon: "fighter", color: "#D88B45" }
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
