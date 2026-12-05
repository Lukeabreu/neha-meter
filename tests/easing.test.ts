import assert from "node:assert/strict";
import { test } from "node:test";

import { easeToward } from "../src/lib/utils/easing.ts";

const close = (actual: number, expected: number) => assert.ok(Math.abs(actual - expected) < 1e-9, `${actual}`);

test("one step covers 1 - e^(-dt/70) of the distance", () => {
  close(easeToward(380, 480, 16, 1), 380 + 100 * (1 - Math.exp(-16 / 70)));
  close(easeToward(480, 380, 70, 1), 480 - 100 * (1 - Math.exp(-1)));
});

test("the elapsed time is clamped at 250 ms", () => {
  const capped = easeToward(0, 1000, 250, 1);
  close(capped, 1000 * (1 - Math.exp(-250 / 70)));
  assert.equal(easeToward(0, 1000, 5000, 1), capped);
});

test("snaps to the target within the threshold", () => {
  assert.equal(easeToward(479.5, 480, 16, 1), 480);
  assert.equal(easeToward(470, 480, 250, 1), 480);
  assert.equal(easeToward(12.345, 12.35, 16, 0.01), 12.35);
  assert.notEqual(easeToward(12.0, 12.35, 16, 0.01), 12.35);
});

test("no elapsed time leaves the value where it is", () => {
  assert.equal(easeToward(380, 480, 0, 1), 380);
  assert.equal(easeToward(380, 480, -5, 1), 380);
});
