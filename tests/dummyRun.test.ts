import assert from "node:assert/strict";
import { test } from "node:test";

import {
  buffedRunTooltip,
  cleanRunTooltip,
  dummyRunView,
  runClock,
  runLengthLabel,
  signedPercent
} from "../src/lib/neha/dummyRun.ts";
import type { NehaDummyRun } from "../src/lib/neha/types.ts";

const run = (changes: Partial<NehaDummyRun>): NehaDummyRun => ({
  state: "running",
  run_id: "run-1",
  length_s: 60,
  elapsed_s: 0,
  left_s: 60,
  label: "",
  clean: true,
  dps: 0,
  pace_pct: null,
  vs_best_pct: null,
  vs_last_pct: null,
  new_best: false,
  best_dps: null,
  last_dps: null,
  ...changes
});

export const fixtures = {
  running: run({
    elapsed_s: 23.4,
    left_s: 36.6,
    label: "new stigma",
    dps: 282_746,
    pace_pct: 3.24,
    best_dps: 273_950,
    last_dps: 268_100
  }),
  finishedNewBest: run({
    state: "finished",
    elapsed_s: 60,
    left_s: 0,
    dps: 282_746,
    vs_best_pct: 3.21,
    vs_last_pct: 5.46,
    new_best: true,
    best_dps: 273_950,
    last_dps: 268_100
  }),
  finishedBuffed: run({
    state: "finished",
    elapsed_s: 60,
    left_s: 0,
    clean: false,
    dps: 301_200,
    vs_best_pct: 9.96,
    vs_last_pct: -1.52,
    best_dps: 273_950,
    last_dps: 305_850
  }),
  cancelled: run({
    state: "cancelled",
    elapsed_s: 47.7,
    left_s: 12.3,
    dps: 139_255,
    best_dps: 273_950,
    last_dps: 268_100
  }),
  noLimit: run({
    length_s: null,
    left_s: null,
    elapsed_s: 134.2,
    dps: 255_300,
    pace_pct: -4.08,
    best_dps: 266_160,
    last_dps: 266_160
  })
};

test("a running run shows its time against the length, the bar and the pace", () => {
  assert.deepEqual(dummyRunView(fixtures.running), {
    state: "running",
    clock: "0:23 / 1:00",
    progress: 23.4 / 60,
    best: { text: "+3.2% vs best", short: "+3.2% pace", tone: "ahead" },
    previous: null,
    newBest: false,
    tag: { text: "Clean run", tooltip: cleanRunTooltip, clean: true },
    notice: null,
    unsaved: null
  });
});

test("a finished run that is a new best shows the mark and both changes", () => {
  assert.deepEqual(dummyRunView(fixtures.finishedNewBest), {
    state: "finished",
    clock: "1:00 / 1:00",
    progress: 1,
    best: { text: "+3.2% vs best", short: "+3.2% best", tone: "ahead" },
    previous: { text: "+5.5% vs previous", short: "+5.5% prev", tone: "ahead" },
    newBest: true,
    tag: { text: "Clean run", tooltip: cleanRunTooltip, clean: true },
    notice: null,
    unsaved: null
  });
});

test("a finished buffed run is tagged and says it does not compare fairly", () => {
  const view = dummyRunView(fixtures.finishedBuffed);
  assert.deepEqual(view.tag, { text: "Buffed", tooltip: buffedRunTooltip, clean: false });
  assert.match(buffedRunTooltip, /does not compare fairly/);
  assert.equal(view.newBest, false);
  assert.deepEqual(view.best, { text: "+10.0% vs best", short: "+10.0% best", tone: "ahead" });
  assert.deepEqual(view.previous, { text: "−1.5% vs previous", short: "−1.5% prev", tone: "behind" });
});

test("a cancelled run says why and compares with nothing", () => {
  assert.deepEqual(dummyRunView(fixtures.cancelled), {
    state: "cancelled",
    clock: "0:47 / 1:00",
    progress: 47.7 / 60,
    best: null,
    previous: null,
    newBest: false,
    tag: null,
    notice: "Run cancelled: the hits stopped before the time was up.",
    unsaved: null
  });
});

test("a run without a limit shows only the elapsed time and no bar", () => {
  const view = dummyRunView(fixtures.noLimit);
  assert.equal(view.clock, "2:14");
  assert.equal(view.progress, null);
  assert.deepEqual(view.best, { text: "−4.1% vs best", short: "−4.1% pace", tone: "behind" });
});

test("a cancelled run without a limit was too short", () => {
  const view = dummyRunView(run({ state: "cancelled", length_s: null, left_s: null, elapsed_s: 4.2 }));
  assert.equal(view.clock, "0:04");
  assert.equal(view.notice, "Run cancelled: it was over in less than 10 seconds.");
});

test("a first finished run has nothing to compare with", () => {
  const view = dummyRunView(run({ state: "finished", elapsed_s: 60, left_s: 0, dps: 250_000, new_best: true }));
  assert.equal(view.newBest, true);
  assert.equal(view.best, null);
  assert.deepEqual(view.previous, { text: "No previous run", short: "", tone: "muted" });
});

test("the bar never passes the end", () => {
  assert.equal(dummyRunView(run({ elapsed_s: 61.2, left_s: 0 })).progress, 1);
});

test("clock, percent and length texts", () => {
  assert.equal(runClock(0), "0:00");
  assert.equal(runClock(59.97), "0:59");
  assert.equal(runClock(300), "5:00");
  assert.equal(signedPercent(0), "+0.0%");
  assert.equal(signedPercent(-0.04), "+0.0%");
  assert.equal(signedPercent(12.345), "+12.3%");
  assert.equal(runLengthLabel(60), "1 min");
  assert.equal(runLengthLabel(300), "5 min");
  assert.equal(runLengthLabel(null), "No limit");
});

test("a cancelled run says the reason the backend gives", () => {
  const cancelled = (changes: Partial<NehaDummyRun>) =>
    dummyRunView(run({ state: "cancelled", elapsed_s: 47.7, left_s: 12.3, ...changes })).notice;
  assert.equal(cancelled({ cancel_reason: "idle" }), "Run cancelled: the hits stopped before the time was up.");
  assert.equal(cancelled({ cancel_reason: "too_short" }), "Run cancelled: it was over in less than 10 seconds.");
  assert.equal(cancelled({ cancel_reason: "map_change" }), "Run cancelled: you left the map.");
  assert.equal(cancelled({ cancel_reason: "turned_off" }), "Run cancelled: Scarecrow runs were turned off.");
});

test("without a reason the cancelled text still follows the run length", () => {
  const timed = dummyRunView(run({ state: "cancelled", cancel_reason: null }));
  assert.equal(timed.notice, "Run cancelled: the hits stopped before the time was up.");
  const open = dummyRunView(run({ state: "cancelled", length_s: null, left_s: null }));
  assert.equal(open.notice, "Run cancelled: it was over in less than 10 seconds.");
});

test("a run that is not kept says so and why", () => {
  const finished = run({ state: "finished", elapsed_s: 60, left_s: 0, stored: false });
  assert.equal(
    dummyRunView(finished, "live").unsaved,
    "Not saved: your character is not known yet. It is known after the next map load."
  );
  assert.equal(dummyRunView(finished, "replay").unsaved, "Not saved: the meter is replaying a recording.");
  assert.equal(dummyRunView(finished, "demo").unsaved, "Not saved: the meter is in demo mode.");
});

test("a kept run, or a backend that does not say, shows no such note", () => {
  assert.equal(dummyRunView(run({ state: "finished", stored: true }), "live").unsaved, null);
  assert.equal(dummyRunView(run({ state: "finished" }), "live").unsaved, null);
});

