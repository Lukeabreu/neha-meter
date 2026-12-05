import assert from "node:assert/strict";
import { test } from "node:test";

import { bossPlaceLabel } from "../src/lib/neha/bossPlace.ts";

test("a boss with a dungeon and a difficulty shows both", () => {
  assert.equal(bossPlaceLabel({ dungeon: "Fire Temple", difficulty: "Hard" }), "Fire Temple · Hard");
});

test("a boss with only one of them shows that one", () => {
  assert.equal(bossPlaceLabel({ dungeon: "Fire Temple", difficulty: null }), "Fire Temple");
  assert.equal(bossPlaceLabel({ difficulty: "Hard" }), "Hard");
});

test("a boss without them shows nothing", () => {
  assert.equal(bossPlaceLabel({}), undefined);
  assert.equal(bossPlaceLabel({ dungeon: null, difficulty: null }), undefined);
  assert.equal(bossPlaceLabel({ dungeon: " ", difficulty: "" }), undefined);
  assert.equal(bossPlaceLabel(undefined), undefined);
  assert.equal(bossPlaceLabel(null), undefined);
});
