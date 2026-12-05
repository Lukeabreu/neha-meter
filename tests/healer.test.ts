import assert from "node:assert/strict";
import { test } from "node:test";

import { isHealOnly } from "../src/lib/neha/healer.ts";

const player = (damageDealt: number, healing?: number) => ({ damageStats: { damageDealt }, neha: { healing } });

test("a healer with healing and no damage is listed for healing alone", () => {
  assert.equal(isHealOnly(player(0, 600)), true);
});

test("a player who dealt damage is not, healing or not", () => {
  assert.equal(isHealOnly(player(1200, 600)), false);
  assert.equal(isHealOnly(player(1200)), false);
});

test("a player with neither is not listed", () => {
  assert.equal(isHealOnly(player(0, 0)), false);
  assert.equal(isHealOnly(player(0)), false);
  assert.equal(isHealOnly({ damageStats: { damageDealt: 0 } }), false);
});
