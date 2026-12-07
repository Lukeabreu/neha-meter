import assert from "node:assert/strict";
import { test } from "node:test";

import { meterBackgroundAlpha } from "../src/lib/neha/looks.ts";

test("locking removes the live meter background in either display mode", () => {
  assert.equal(meterBackgroundAlpha(true, true, 1), 0);
  assert.equal(meterBackgroundAlpha(true, false, 1), 0);
  assert.equal(meterBackgroundAlpha(true, true, 0.5), 0);
});

test("the unlocked glass surface respects the configured background strength", () => {
  assert.equal(meterBackgroundAlpha(false, true, 1), 0.62);
  assert.equal(meterBackgroundAlpha(false, true, 0.5), 0.31);
  assert.equal(meterBackgroundAlpha(false, false, 1), 0.94);
  assert.equal(meterBackgroundAlpha(false, false, 0), 0);
});
