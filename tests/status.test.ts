import assert from "node:assert/strict";
import { test } from "node:test";
import { fpsTone, pingTone } from "../src/lib/neha/status.ts";

test("ping is green below 80, yellow through 119 and red from 120", () => {
  assert.equal(pingTone(0), "good");
  assert.equal(pingTone(79), "good");
  assert.equal(pingTone(80), "fair");
  assert.equal(pingTone(119), "fair");
  assert.equal(pingTone(120), "bad");
});

test("fps is red below 30, yellow through 59 and green from 60", () => {
  assert.equal(fpsTone(0), "bad");
  assert.equal(fpsTone(29), "bad");
  assert.equal(fpsTone(30), "fair");
  assert.equal(fpsTone(59), "fair");
  assert.equal(fpsTone(60), "good");
  assert.equal(fpsTone(144), "good");
});
