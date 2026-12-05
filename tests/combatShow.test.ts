import assert from "node:assert/strict";
import { test } from "node:test";

import { COMBAT_LINGER_MS, combatShowLeft, isFighting } from "../src/lib/neha/combatShow.ts";

test("a fight runs from its first hit until the snapshot ends it", () => {
  assert.equal(isFighting(undefined), false);
  assert.equal(isFighting({ fightStart: 0 }), false);
  assert.equal(isFighting({ fightStart: 5, neha: { ended: false } }), true);
  assert.equal(isFighting({ fightStart: 5 }), true);
  assert.equal(isFighting({ fightStart: 5, neha: { ended: true } }), false);
});

test("the meter stays during a fight and for ten seconds after it", () => {
  assert.equal(combatShowLeft(true, undefined, 0), Infinity);
  assert.equal(combatShowLeft(false, undefined, 1000), 0);
  assert.equal(combatShowLeft(false, 1000, 1000), COMBAT_LINGER_MS);
  assert.equal(combatShowLeft(false, 1000, 7000), 4000);
  assert.equal(combatShowLeft(false, 1000, 1000 + COMBAT_LINGER_MS + 1), 0);
});
