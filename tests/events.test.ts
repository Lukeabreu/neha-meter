import assert from "node:assert/strict";
import { test } from "node:test";
import { EVENTS, eventSoundTransition, eventState, shouldShowEvent, untilText } from "../src/lib/neha/events.ts";

const event = (id: string) => EVENTS.find((definition) => definition.id === id)!;
const minute = 60_000;

test("Shugo opens for three minutes at the start of every hour", () => {
  const shugo = event("shugo");
  assert.deepEqual(eventState(shugo, Date.UTC(2026, 0, 1, 12, 0), 4), {
    open: true,
    left: 3 * minute,
    unknown: false,
    unknownRegion: false
  });
  assert.equal(eventState(shugo, Date.UTC(2026, 0, 1, 12, 2, 59), 4).left, 1000);
  assert.equal(eventState(shugo, Date.UTC(2026, 0, 1, 12, 3), 4).left, 57 * minute);
  assert.equal(eventState(shugo, Date.UTC(2026, 0, 1, 12, 3), 4).open, false);
});

test("Rift uses local two-hour windows with ten open minutes", () => {
  const rift = event("rift");
  assert.equal(Math.round(eventState(rift, Date.UTC(2026, 0, 1, 4, 59, 59), 4).left), 1000);
  assert.equal(eventState(rift, Date.UTC(2026, 0, 1, 5, 0), 4).open, true);
  assert.equal(eventState(rift, Date.UTC(2026, 0, 1, 5, 0), 4).left, 10 * minute);
  assert.equal(eventState(rift, Date.UTC(2026, 0, 1, 5, 10), 4).open, false);
});

test("Arena follows local 11:00-14:00 and 19:00-21:00 windows", () => {
  const arena = event("battlefield");
  assert.equal(eventState(arena, Date.UTC(2026, 0, 1, 14, 0), 4).open, true);
  assert.equal(eventState(arena, Date.UTC(2026, 0, 1, 14, 0), 4).left, 3 * 60 * minute);
  assert.equal(eventState(arena, Date.UTC(2026, 0, 1, 17, 1), 4).left, 299 * minute);
});

test("Invasion points to the next half hour and reset to 07:00 UTC", () => {
  assert.equal(eventState(event("raid"), Date.UTC(2026, 0, 1, 12, 0), 4).left, 30 * minute);
  assert.equal(eventState(event("raid"), Date.UTC(2026, 0, 1, 12, 30), 4).left, 60 * minute);
  assert.equal(eventState(event("reset"), Date.UTC(2026, 0, 1, 0, 0), 4).left, 7 * 60 * minute);
  assert.equal(eventState(event("reset"), Date.UTC(2026, 0, 1, 7, 0), 4).left, 24 * 60 * minute);
});

test("sound fires on opening and warning minute transitions, and at daily reset", () => {
  assert.deepEqual(eventSoundTransition(10 * minute, false, false, true, 3 * minute, false, 0), {
    ring: true,
    tick: false
  });
  assert.deepEqual(eventSoundTransition(301_000, false, false, false, 300_000, false, 5), {
    ring: false,
    tick: true
  });
  assert.deepEqual(eventSoundTransition(1000, false, true, false, 24 * 60 * minute, false, 0), {
    ring: true,
    tick: false
  });
  assert.deepEqual(eventSoundTransition(undefined, undefined, false, true, 3 * minute, false, 0), {
    ring: false,
    tick: false
  });
});

test("upcoming filtering and labels match the timer display", () => {
  assert.equal(shouldShowEvent(false, false, false, 60 * minute), true);
  assert.equal(shouldShowEvent(true, false, false, 6 * minute, 5), false);
  assert.equal(shouldShowEvent(true, false, false, 5 * minute, 5), true);
  assert.equal(shouldShowEvent(true, false, true, 60 * minute, 5), true);
  assert.equal(untilText(59_000), "1m");
  assert.equal(untilText(60 * minute), "1h 0m");
  assert.equal(untilText(61 * minute), "1h 1m");
});
