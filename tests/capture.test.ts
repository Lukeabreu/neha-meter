import assert from "node:assert/strict";
import { test } from "node:test";

import { gameFlowMissing } from "../src/lib/neha/capture.ts";

test("no report means nothing is captured, not that the game is missing", () => {
  assert.equal(gameFlowMissing(null), false);
  assert.equal(gameFlowMissing(undefined), false);
  assert.equal(gameFlowMissing({}), false);
});

test("a live capture without a game flow misses the game", () => {
  assert.equal(gameFlowMissing({ flows: [] }), true);
  assert.equal(gameFlowMissing({ flows: [{ status: "unknown" }, { status: "tls" }, { status: "failed" }] }), true);
});

test("a game flow or a game tunnel is the game", () => {
  assert.equal(gameFlowMissing({ flows: [{ status: "tls" }, { status: "game" }] }), false);
  assert.equal(gameFlowMissing({ flows: [{ status: "tunnel" }] }), false);
});
