import assert from "node:assert/strict";
import { test } from "node:test";

import { defaultAion2ClassColors, migrateClassColors } from "../src/lib/neha/classes.ts";

test("a saved colour equal to the old default becomes the new default", () => {
  const migrated = migrateClassColors({ Assassin: "#9B6BD6", Cleric: "#f0c85a" });
  assert.equal(migrated.Assassin, "#A3D65A");
  assert.equal(migrated.Cleric, "#F3D660");
});

test("a colour the user picked stays", () => {
  const migrated = migrateClassColors({ Assassin: "#112233", Local: "#D8B4FE", Unknown: "#8A8FA3" });
  assert.deepEqual(migrated, { Assassin: "#112233", Local: "#D8B4FE", Unknown: "#8A8FA3" });
});

test("migrating twice changes nothing more", () => {
  const once = migrateClassColors({ Gladiator: "#E75A5A", Templar: "#000000" });
  assert.deepEqual(migrateClassColors(once), once);
  assert.deepEqual(once, { Gladiator: "#5CC3D9", Templar: "#000000" });
});

test("the new defaults are the nine game colours and the grey for an unknown class", () => {
  assert.deepEqual(defaultAion2ClassColors, {
    Gladiator: "#5CC3D9",
    Templar: "#7FA8F5",
    Assassin: "#A3D65A",
    Ranger: "#4FCF9B",
    Sorcerer: "#B08CF0",
    Spiritmaster: "#DB74D0",
    Cleric: "#F3D660",
    Chanter: "#E07D2C",
    Brawler: "#EE8A6C",
    Unknown: "#8A8FA3"
  });
});
