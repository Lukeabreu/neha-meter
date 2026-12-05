import assert from "node:assert/strict";
import { test } from "node:test";

import { meterRows } from "../src/lib/neha/rows.ts";

const players = ["a", "b", "me", "c"].map((name) => ({ name }));
const names = (rows: { name: string }[]) => rows.map((row) => row.name);

test("keeps the order and every row by default", () => {
  assert.deepEqual(names(meterRows(players, "me", false, 0)), ["a", "b", "me", "c"]);
});

test("puts the local player first when pinned", () => {
  assert.deepEqual(names(meterRows(players, "me", true, 0)), ["me", "a", "b", "c"]);
});

test("keeps the local player on the last row a limit leaves", () => {
  assert.deepEqual(names(meterRows(players, "me", false, 2)), ["a", "me"]);
  assert.deepEqual(names(meterRows(players, "me", false, 3)), ["a", "b", "me"]);
});

test("a limit with nobody local just cuts", () => {
  assert.deepEqual(names(meterRows(players, "", true, 2)), ["a", "b"]);
});

test("lists only the local player", () => {
  assert.deepEqual(names(meterRows(players, "me", false, 0, true)), ["me"]);
  assert.deepEqual(names(meterRows(players, "", false, 0, true)), []);
});

test("puts first place at the bottom", () => {
  assert.deepEqual(names(meterRows(players, "me", true, 3, false, true)), ["b", "a", "me"]);
});
