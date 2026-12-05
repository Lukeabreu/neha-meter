import assert from "node:assert/strict";
import { test } from "node:test";

import {
  bossNames,
  fightCriteria,
  fightResult,
  hiddenFightsNotice,
  hpLeft,
  isFiltered,
  otherCharacterChoice,
  withoutDisplaySettings,
  type FightFilter
} from "../src/lib/neha/fights.ts";

const filter = (changes: Partial<FightFilter> = {}): FightFilter => ({
  search: "",
  page: 1,
  kind: "all",
  bosses: [],
  favorite: false,
  cleared: false,
  sort: "id",
  order: "desc",
  localPlayer: "",
  minDuration: 30,
  ...changes
});
const options = { pageSize: 10, raidsOnly: true };

test("a kill, a wipe with the health left, a wipe without it and a dummy run", () => {
  assert.deepEqual(fightResult({ cleared: true }), { kind: "kill", label: "Kill", tooltip: null });
  assert.deepEqual(fightResult({ cleared: false, bossHpPct: 37 }), {
    kind: "wipe",
    label: "Wipe · 37%",
    tooltip: "The boss had 37% HP left"
  });
  assert.deepEqual(fightResult({ cleared: false }), { kind: "wipe", label: "Wipe", tooltip: null });
  assert.equal(fightResult({ cleared: false, dummy: true, bossHpPct: 100 }), null);
});

test("health left keeps one decimal under 10% and stays inside 0 to 100", () => {
  assert.equal(hpLeft(36.6), "37%");
  assert.equal(hpLeft(4.26), "4.3%");
  assert.equal(hpLeft(0), "0.0%");
  assert.equal(hpLeft(140), "100%");
});

test("all fights sends no dummy filter and the raids-only setting", () => {
  const criteria = fightCriteria(filter({ search: "  auldor ", bosses: ["Divine Auldor"] }), options);
  assert.equal(criteria.search, "auldor");
  assert.equal("dummy" in criteria.filter, false);
  assert.equal(criteria.filter.raidsOnly, true);
  assert.deepEqual(criteria.filter.bosses, ["Divine Auldor"]);
  assert.equal(criteria.filter.minDuration, 30);
  assert.equal(criteria.pageSize, 10);
});

test("bosses only leaves dummy runs out, whatever the raids-only setting says", () => {
  const criteria = fightCriteria(filter({ kind: "bosses" }), { pageSize: 10, raidsOnly: false });
  assert.equal(criteria.filter.raidsOnly, true);
  assert.equal("dummy" in criteria.filter, false);
  assert.equal(fightCriteria(filter(), { pageSize: 10, raidsOnly: false }).filter.raidsOnly, false);
});

test("a search shorter than the backend reads is not sent", () => {
  assert.equal(fightCriteria(filter({ search: "au" }), options).search, "");
  assert.equal(fightCriteria(filter({ search: "aul" }), options).search, "aul");
  assert.equal(isFiltered(filter({ search: "au" })), false);
});

test("training dummy asks for dummy runs alone, whatever the boss and raid filters say", () => {
  const criteria = fightCriteria(filter({ kind: "dummy", bosses: ["Divine Auldor"] }), options);
  assert.equal(criteria.filter.dummy, true);
  assert.equal(criteria.filter.raidsOnly, false);
  assert.deepEqual(criteria.filter.bosses, []);
});

test("the count without the display settings is asked only when one of them is on", () => {
  const criteria = fightCriteria(filter({ page: 3, favorite: true }), options);
  const unfiltered = withoutDisplaySettings(criteria, "all");
  assert.equal(unfiltered?.filter.minDuration, 0);
  assert.equal(unfiltered?.filter.raidsOnly, false);
  assert.equal(unfiltered?.filter.favorite, true);
  assert.equal(unfiltered?.page, 1);
  assert.equal(unfiltered?.pageSize, 1);
  assert.equal(
    withoutDisplaySettings(fightCriteria(filter({ minDuration: 0 }), { pageSize: 10, raidsOnly: false }), "all"),
    null
  );
});

test("choosing bosses only is not counted as a setting that hides fights", () => {
  const bosses = filter({ kind: "bosses" });
  assert.equal(withoutDisplaySettings(fightCriteria(bosses, options), "bosses")?.filter.raidsOnly, true);
  assert.equal(withoutDisplaySettings(fightCriteria({ ...bosses, minDuration: 0 }, options), "bosses"), null);
});

test("the other choice of characters flips the character filter", () => {
  const mine = fightCriteria(filter({ localPlayer: "Nehalem" }), options);
  assert.equal(otherCharacterChoice(mine, "Nehalem")?.filter.localPlayer, "");
  const everyone = fightCriteria(filter(), options);
  assert.equal(otherCharacterChoice(everyone, "Nehalem")?.filter.localPlayer, "Nehalem");
  assert.equal(otherCharacterChoice(everyone, null), null);
});

test("the hidden notice names the settings that are on", () => {
  assert.equal(hiddenFightsNotice(0, { minDuration: 30, raidsOnly: true }), null);
  assert.equal(
    hiddenFightsNotice(1, { minDuration: 30, raidsOnly: false }),
    "1 more fight is hidden by Minimum Encounter Duration (30 s)."
  );
  assert.equal(
    hiddenFightsNotice(2, { minDuration: 30, raidsOnly: true }),
    "2 more fights are hidden by Minimum Encounter Duration (30 s) and Show Raids Only."
  );
  assert.equal(hiddenFightsNotice(3, { minDuration: 0, raidsOnly: true }), "3 more fights are hidden by Show Raids Only.");
});

test("boss names leave the dummy out and come sorted without repeats", () => {
  assert.deepEqual(
    bossNames([
      { bossName: "Divine Auldor" },
      { bossName: "Training Scarecrow", dummy: true },
      { bossName: "Bakarma" },
      { bossName: "Divine Auldor" },
      { bossName: "" }
    ]),
    ["Bakarma", "Divine Auldor"]
  );
});

test("the display settings alone do not count as a filter", () => {
  assert.equal(isFiltered(filter()), false);
  assert.equal(isFiltered(filter({ search: " " })), false);
  assert.equal(isFiltered(filter({ kind: "dummy" })), true);
  assert.equal(isFiltered(filter({ bosses: ["Bakarma"] })), true);
  assert.equal(isFiltered(filter({ cleared: true })), true);
});
