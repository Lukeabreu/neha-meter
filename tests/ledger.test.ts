import assert from "node:assert/strict";
import { test } from "node:test";

import { fightLedger, playerLedger } from "../src/lib/neha/ledger.ts";
import { bossView, deathsView, partyView, selfView, tankPlayerView, tankView } from "../src/lib/neha/tabs.ts";
import type { Encounter, Entity } from "../src/lib/types.ts";
import type { NehaPlayerSnapshot, NehaSnapshot } from "../src/lib/neha/types.ts";

// Numbers from the dungeon recording, Divine Auldor (97.5 s, Alexia dies once).
const auldor = "Divine Auldor (Specimen)";
const windVeil = { id: 1600990, name: "Wind Veil" };

function player(name: string, id: number, extra: Partial<NehaPlayerSnapshot>): NehaPlayerSnapshot {
  return {
    player: { id, name, class_id: null, class_name: "Cleric" },
    damage: 1000,
    boss_damage: 1000,
    dps: 10,
    damage_share: 0.5,
    hits: 1,
    critical_hits: 0,
    crit_rate: 0,
    critical_damage: 0,
    back_hits: 0,
    back_damage: 0,
    front_hits: 0,
    front_damage: 0,
    skills: [],
    ...extra
  };
}

const alexia = player("Alexia", 3568, {
  healing: 593344,
  damage_taken: 87983,
  hits_taken: 13,
  evaded_hits_taken: 0,
  parried_hits_taken: 0,
  absorbed_damage: 7618,
  healing_received: 121769,
  taken_skills: [
    {
      source: auldor,
      skill: { id: 1601020, name: "Whirlwind Shot" },
      damage: 50000,
      hits: 4,
      dot_hits: 0,
      evaded_hits: 0,
      max_hit: 12814
    }
  ],
  shields: [
    { skill: { id: 17420000, name: "Yustiel's Power" }, absorbed: 5116, hits: 2 },
    { skill: { id: 17770000, name: "Prayer of Concentration" }, absorbed: 2502, hits: 1 }
  ],
  heal_skills: [
    {
      skill: { id: 17290000, name: "Absolution" },
      healing: 171481,
      hits: 70,
      critical_hits: 0,
      dot_hits: 50,
      max_heal: 10078
    }
  ],
  effects: [
    {
      id: 174100411,
      name: "Light of Protection",
      kind: "buff",
      icon: "Skill/ICON_CL_SKILL_041",
      by: "Alexia",
      uptime_ms: 87150,
      applied: 2
    }
  ]
});

const nehalem = player("Nehalem", 1001, {
  damage_taken: 83657,
  hits_taken: 14,
  evaded_hits_taken: 4,
  absorbed_damage: 3272,
  healing_received: 357597,
  effects: [
    {
      id: 174100411,
      name: "Light of Protection",
      kind: "buff",
      icon: null,
      by: "Alexia",
      uptime_ms: 89101,
      applied: 1
    },
    { id: 130000099, name: "Ambush Stance", kind: "buff", icon: null, by: "Nehalem", uptime_ms: 81001, applied: 1 }
  ]
});

const snapshot: NehaSnapshot = {
  origin: "replay",
  status: "idle",
  started_at_ms: 0,
  duration_ms: 97500,
  total_damage: 2000,
  total_boss_damage: 2000,
  total_dps: 20,
  players: [nehalem, alexia],
  local_player: "Nehalem",
  ended: true,
  boss: { id: 9, name: auldor, hp: 0, max_hp: 100 },
  cleared: true,
  enemy_skills: [
    {
      source: auldor,
      skill: { id: 1601020, name: "Whirlwind Shot" },
      damage: 124801,
      hits: 17,
      dot_hits: 0,
      evaded_hits: 0,
      max_hit: 13291,
      targets: 5
    }
  ],
  boss_effects: [
    {
      id: 130000011,
      name: "Insignia",
      kind: "debuff",
      icon: "Skill/ICON_AS_SKILL_008",
      by: "Nehalem",
      uptime_ms: 93341,
      applied: 126
    }
  ],
  deaths: [
    {
      id: 3568,
      at_ms: 59100,
      killer: auldor,
      skill: windVeil,
      recap: [
        { before_ms: 2249, source: auldor, skill: windVeil, damage: 4449, absorbed: 0, over_time: false },
        { before_ms: 750, source: auldor, skill: windVeil, damage: 4449, absorbed: 2502, over_time: false },
        { before_ms: 50, source: auldor, skill: windVeil, damage: 4449, absorbed: 0, over_time: false }
      ]
    }
  ]
};

// The part of the adapter's encounter the tab views read.
function encounterOf(source: NehaSnapshot): Encounter {
  const fight = fightLedger(source);
  const entities = Object.fromEntries(
    source.players.map((p) => [
      p.player.name,
      {
        id: p.player.id,
        name: p.player.name,
        class: p.player.class_name,
        skills: {},
        damageStats: { damageDealt: p.damage, rdpsDamageGiven: 0, rdpsDamageReceived: 0 },
        neha: {
          guaranteedCrits: 0,
          rolledCritRate: null,
          stagger: null,
          healing: p.healing,
          hps: p.hps,
          ...playerLedger(p)
        }
      } as unknown as Entity
    ])
  );
  return {
    entities,
    localPlayer: source.local_player ?? "",
    duration: source.duration_ms,
    currentBossName: source.boss?.name ?? "",
    currentBoss: null,
    encounterDamageStats: { totalDamageDealt: source.total_damage, misc: { rdpsValid: false } },
    neha: { enemySkills: fight.enemySkills, bossEffects: fight.bossEffects, deaths: fight.deaths }
  } as unknown as Encounter;
}

test("a player's ledger carries what the fight did to them", () => {
  const ledger = playerLedger(alexia);
  assert.equal(ledger.taken.damage, 87983);
  assert.equal(ledger.taken.hits, 13);
  assert.equal(ledger.taken.absorbed, 7618);
  assert.equal(ledger.healingReceived, 121769);
  assert.deepEqual(
    ledger.taken.shields.map((shield) => shield.absorbed),
    [5116, 2502]
  );
  assert.equal(ledger.healSkills[0]!.skill.name, "Absolution");
  assert.equal(ledger.effects[0]!.by, "Alexia");
});

test("the fight's ledger totals damage taken and keeps enemy skills, boss effects and deaths", () => {
  const ledger = fightLedger(snapshot);
  assert.equal(ledger.totalDamageTaken, 87983 + 83657);
  assert.deepEqual(ledger.mostDamageTaken, { name: "Alexia", damageTaken: 87983 });
  assert.equal(ledger.enemySkills[0]!.targets, 5);
  assert.equal(ledger.bossEffects[0]!.uptime_ms, 93341);
  assert.equal(ledger.deaths[0]!.recap.length, 3);
});

test("a fight saved before these fields existed opens with them empty", () => {
  const old = { ...snapshot, enemy_skills: undefined, boss_effects: undefined, deaths: undefined };
  old.players = [player("Nehalem", 1001, {})];
  const ledger = playerLedger(old.players[0]!);
  assert.equal(ledger.taken.damage, 0);
  assert.deepEqual(ledger.effects, []);
  assert.deepEqual(fightLedger(old).deaths, []);
  const enc = encounterOf(old);
  for (const view of [partyView(enc), selfView(enc), tankView(enc), bossView(enc), deathsView(enc)]) {
    assert.equal(view.sections.length, 0);
    assert.ok(view.empty && view.empty.length > 0);
  }
});

test("TANK lists players by damage taken with the barriers' share", () => {
  const view = tankView(encounterOf(snapshot));
  const rows = view.sections[0]!.rows;
  assert.deepEqual(
    rows.map((row) => row.label),
    ["Alexia", "Nehalem"]
  );
  assert.equal(rows[0]!.cells[0]!.title, "87,983");
  assert.equal(rows[0]!.cells[4]!.title, "7,618");
  assert.equal(rows[1]!.cells[2]!.text, "4");
  const detail = tankPlayerView(encounterOf(snapshot).entities["Alexia"]!);
  assert.deepEqual(
    detail.sections.map((section) => section.key),
    ["taken-skills", "shields"]
  );
  assert.equal(detail.sections[0]!.note, "HP lost 80.4k");
});

test("SELF splits own buffs from buffs others cast", () => {
  const view = selfView(encounterOf(snapshot));
  const own = view.sections.find((section) => section.key === "own")!;
  const others = view.sections.find((section) => section.key === "others")!;
  assert.deepEqual(
    own.rows.map((row) => row.label),
    ["Ambush Stance"]
  );
  assert.deepEqual(others.rows[0]!.cells[0], { text: "Alexia" });
  assert.equal(others.rows[0]!.cells[1]!.text, "91.4%");
});

test("PARTY ranks players by healing and shows healing received", () => {
  const rows = partyView(encounterOf(snapshot)).sections[0]!.rows;
  assert.equal(rows[0]!.label, "Alexia");
  assert.equal(rows[0]!.cells[2]!.title, "121,769");
  assert.equal(rows[1]!.cells[2]!.title, "357,597");
});

test("BOSS shows enemy skills and the debuffs on the boss", () => {
  const view = bossView(encounterOf(snapshot));
  assert.equal(view.sections[0]!.rows[0]!.sub, auldor);
  assert.equal(view.sections[1]!.title, `Debuffs on ${auldor}`);
  assert.equal(view.sections[1]!.rows[0]!.cells[3]!.text, "126");
});

test("DETAILS shows each death with its killer and the hits before it", () => {
  const view = deathsView(encounterOf(snapshot));
  const death = view.sections[0]!;
  assert.equal(death.title, "Alexia died at 0:59");
  assert.equal(death.note, `killed by ${auldor} · Wind Veil`);
  assert.deepEqual(
    death.rows.map((row) => row.cells[0]!.text),
    ["-2.2s", "-0.8s", "-0.1s"]
  );
  assert.equal(death.rows[1]!.cells[2]!.title, "2,502");
});

test("SELF on a fight without heals by skill still shows the healing total", () => {
  const old = { ...snapshot, players: [player("Nehalem", 1001, { healing: 100300 })] };
  const heals = selfView(encounterOf(old)).sections.find((section) => section.key === "heal-skills")!;
  assert.equal(heals.rows[0]!.label, "All heals");
  assert.equal(heals.rows[0]!.cells[0]!.title, "100,300");
});
