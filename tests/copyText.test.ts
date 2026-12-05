import assert from "node:assert/strict";
import { test } from "node:test";

import { COPY_MAX, compactNumber, copyListText } from "../src/lib/neha/copyText.ts";

test("a DPS list has a heading and one ranked line per player", () => {
  const text = copyListText({
    tab: "DPS",
    fight: "Divine Auldor",
    durationMs: 125_000,
    unit: "DPS",
    rows: [
      { name: "Nehalem", amount: 75_000_000 },
      { name: "Other", amount: 25_000_000 }
    ]
  });
  assert.equal(
    text,
    [
      "Neha Meter · DPS · Divine Auldor · 2:05 · total 800k DPS",
      "1. Nehalem 600k DPS · 75.0%",
      "2. Other 200k DPS · 25.0%"
    ].join("\n")
  );
});

test("a list without a unit gives amounts, and leaves out rows with nothing", () => {
  const text = copyListText({
    tab: "Skills",
    subject: "Nehalem",
    durationMs: 10_000,
    unit: "",
    rows: [
      { name: "Strike\nTwo", amount: 1500 },
      { name: "Unused", amount: 0 }
    ]
  });
  assert.equal(text, "Neha Meter · Skills · Nehalem · 0:10 · total 1.5k\n1. Strike Two 1.5k · 100.0%");
});

test("an empty list copies nothing", () => {
  assert.equal(copyListText({ tab: "TANK", durationMs: 1000, unit: "DTPS", rows: [] }), "");
});

test("a long list is cut at a line end", () => {
  const rows = Array.from({ length: 400 }, (_, i) => ({ name: `Player number ${i}`, amount: 1000 + i }));
  const text = copyListText({ tab: "DPS", durationMs: 1000, unit: "DPS", rows });
  assert.ok(text.length <= COPY_MAX);
  assert.ok(/% *$/.test(text));
});

test("numbers are written short", () => {
  assert.equal(compactNumber(999), "999");
  assert.equal(compactNumber(1234), "1.2k");
  assert.equal(compactNumber(2_500_000), "2.5m");
  assert.equal(compactNumber(3_000_000_000), "3b");
});
