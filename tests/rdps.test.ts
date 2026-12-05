import assert from "node:assert/strict";
import { test } from "node:test";

import {
  fightLedger,
  hasBuffCredit,
  playerLedger,
  skillRdpsReceived,
  unvaluedByCaster,
} from "../src/lib/neha/ledger.ts";
import {
  bossView,
  partyView,
  playerEffectsView,
  selfView,
  tankPlayerView,
  tankView,
} from "../src/lib/neha/tabs.ts";
import type {
  NehaPlayerSnapshot,
  NehaRdpsRow,
  NehaSnapshot,
} from "../src/lib/neha/types.ts";
import type { Encounter, Entity } from "../src/lib/types.ts";

// Numbers from the dungeon recording, Divine Auldor, as the backend sends them.
const ids = { Nehalem: 12252, Alexia: 3568, Asrathaela: 4465 } as const;

function row(
  name: string,
  player: keyof typeof ids,
  damage: number,
  hits: number,
  basis = "measured",
): NehaRdpsRow {
  return {
    id: name.length,
    name,
    icon: null,
    basis: basis as NehaRdpsRow["basis"],
    player: ids[player],
    player_name: player,
    damage,
    hits,
  };
}

function player(
  name: keyof typeof ids,
  extra: Partial<NehaPlayerSnapshot>,
): NehaPlayerSnapshot {
  return {
    player: { id: ids[name], name, class_id: null, class_name: "Cleric" },
    damage: 0,
    boss_damage: 0,
    dps: 0,
    damage_share: 0,
    hits: 0,
    critical_hits: 0,
    crit_rate: 0,
    critical_damage: 0,
    back_hits: 0,
    back_damage: 0,
    front_hits: 0,
    front_damage: 0,
    skills: [],
    ...extra,
  };
}

const nehalem = player("Nehalem", {
  damage: 12127762,
  rdps_damage_given: 0,
  rdps_damage_received: 2195508,
  rdps_unvalued_damage: 11522768,
  rdps_received: [
    row("Debilitating Mark", "Alexia", 1179629, 954),
    row("Shrink", "Asrathaela", 202580, 349),
  ],
  rdps_unvalued: [
    row("Light of Protection", "Alexia", 10754800, 1127, "unknown"),
  ],
  rdps_skills: [
    { skill: { id: 13350000, name: "Heart Gore" }, damage_received: 679067 },
  ],
  control_ms: 3600,
  controls: [
    {
      id: 16009201,
      name: "Airborne",
      kind: "airborne",
      by: "Divine Auldor",
      time_ms: 3600,
      applied: 1,
    },
  ],
});

const alexia = player("Alexia", {
  damage: 735793,
  rdps_damage_given: 4419772,
  rdps_damage_received: 9290,
  rdps_given: [row("Debilitating Mark", "Nehalem", 1179629, 954)],
  absorbed_given: 12000,
  shields_given: [
    {
      skill: { id: 17420000, name: "Yustiel's Power" },
      player: ids.Asrathaela,
      player_name: "Asrathaela",
      absorbed: 7688,
      hits: 3,
    },
    {
      skill: { id: 17420000, name: "Yustiel's Power" },
      player: ids.Alexia,
      player_name: "Alexia",
      absorbed: 2000,
      hits: 2,
    },
    {
      skill: { id: 17420000, name: "Yustiel's Power" },
      player: 1,
      player_name: "Iantrix",
      absorbed: 1000,
      hits: 1,
    },
    {
      skill: { id: 17420000, name: "Yustiel's Power" },
      player: ids.Nehalem,
      player_name: "Nehalem",
      absorbed: 800,
      hits: 1,
    },
    {
      skill: { id: 17770000, name: "Prayer of Concentration" },
      player: ids.Alexia,
      player_name: "Alexia",
      absorbed: 512,
      hits: 1,
    },
  ],
  damage_taken: 87983,
  shields: [
    {
      skill: { id: 17420000, name: "Yustiel's Power" },
      absorbed: 2000,
      hits: 2,
      caster: ids.Alexia,
      by: "Alexia",
    },
  ],
  control_ms: 7305,
  controls: [
    {
      id: 16009201,
      name: "Airborne",
      kind: "airborne",
      by: "Divine Auldor (Specimen)",
      time_ms: 6252,
      applied: 3,
    },
    {
      id: 16009603,
      name: "Knockdown",
      kind: "knockdown",
      by: "Divine Auldor",
      time_ms: 1053,
      applied: 1,
    },
  ],
});

const asrathaela = player("Asrathaela", {
  damage: 3596208,
  rdps_damage_given: 359580,
  rdps_damage_received: 592639,
  rdps_given: [row("Shrink", "Nehalem", 202580, 349)],
  absorbed_given: 9000,
  shields_given: [
    {
      skill: { id: 1, name: "Guarding Seal" },
      player: ids.Asrathaela,
      player_name: "Asrathaela",
      absorbed: 8000,
      hits: 5,
    },
    {
      skill: { id: 2, name: "Doom Shield" },
      player: ids.Asrathaela,
      player_name: "Asrathaela",
      absorbed: 1000,
      hits: 1,
    },
  ],
  control_ms: 16450,
});

const snapshot: NehaSnapshot = {
  origin: "replay",
  status: "idle",
  started_at_ms: 0,
  duration_ms: 97500,
  total_damage: 27961575,
  total_boss_damage: 27961575,
  total_dps: 286785,
  players: [nehalem, alexia, asrathaela],
  local_player: "Nehalem",
  ended: true,
  boss: null,
  cleared: true,
  interrupts: [
    {
      at_ms: 46301,
      actor: 26799,
      source: "Divine Auldor",
      skill: { id: 1601000, name: "Attack" },
    },
  ],
  local_casts: [
    {
      skill: { id: 13350000, name: "Heart Gore" },
      finished: 260,
      cancelled: 0,
      interrupted: 1,
      replaced: 34,
      other: 0,
    },
  ],
};

// The part of the adapter's encounter the tab views read.
function encounterOf(source: NehaSnapshot): Encounter {
  const fight = fightLedger(source);
  const unvalued = unvaluedByCaster(source);
  const entities = Object.fromEntries(
    source.players.map((p) => {
      const ledger = playerLedger(p, unvalued.get(p.player.id) ?? 0);
      return [
        p.player.name,
        {
          id: p.player.id,
          name: p.player.name,
          class: p.player.class_name,
          skills: {},
          damageStats: {
            damageDealt: p.damage,
            rdpsDamageGiven: ledger.rdps.given,
            rdpsDamageReceived: ledger.rdps.received,
          },
          neha: {
            guaranteedCrits: 0,
            rolledCritRate: null,
            stagger: null,
            ...ledger,
          },
        } as unknown as Entity,
      ];
    }),
  );
  return {
    entities,
    localPlayer: source.local_player ?? "",
    duration: source.duration_ms,
    currentBossName: "Divine Auldor",
    currentBoss: null,
    encounterDamageStats: {
      totalDamageDealt: source.total_damage,
      misc: { rdpsValid: hasBuffCredit(source) },
    },
    neha: { interrupts: fight.interrupts, localCasts: fight.localCasts },
  } as unknown as Encounter;
}

const enc = encounterOf(snapshot);
const section = (view: { sections: { key: string }[] }, key: string) =>
  view.sections.find((s) => s.key === key) as
    ReturnType<typeof partyView>["sections"][number] | undefined;

test("the ledger carries buff credit, barriers cast and control time", () => {
  const ledger = playerLedger(alexia, 10754800);
  assert.equal(ledger.rdps.given, 4419772);
  assert.equal(ledger.rdps.received, 9290);
  assert.equal(ledger.rdps.unvaluedGiven, 10754800);
  assert.equal(ledger.absorbedGiven, 12000);
  assert.equal(
    ledger.shieldsGiven.reduce((n, s) => n + s.hits, 0),
    8,
  );
  assert.equal(ledger.controlMs, 7305);
  assert.equal(playerLedger(nehalem).rdps.unvaluedRows[0]!.basis, "unknown");
});

test("effects with no confirmed value are summed by their caster", () => {
  const byCaster = unvaluedByCaster(snapshot);
  assert.equal(byCaster.get(ids.Alexia), 10754800);
  assert.equal(byCaster.get(ids.Nehalem), undefined);
});

test("per-skill credit joins the skills by id", () => {
  assert.equal(skillRdpsReceived(nehalem).get(13350000), 679067);
  assert.equal(skillRdpsReceived(alexia).size, 0);
});

test("the fight ledger keeps interrupted enemy casts and the local player's cast ends", () => {
  const fight = fightLedger(snapshot);
  assert.equal(fight.interrupts[0]!.skill.name, "Attack");
  assert.equal(fight.localCasts[0]!.interrupted, 1);
});

test("a fight saved before buff credit has none, and its tabs leave the rDPS part out", () => {
  const old: NehaSnapshot = {
    ...snapshot,
    interrupts: undefined,
    local_casts: undefined,
    players: [player("Nehalem", { damage: 1000 })],
  };
  assert.equal(hasBuffCredit(old), false);
  assert.equal(hasBuffCredit(snapshot), true);
  const ledger = playerLedger(old.players[0]!);
  assert.deepEqual(ledger.rdps.givenRows, []);
  assert.equal(ledger.controlMs, 0);
  const oldEnc = encounterOf(old);
  assert.equal(section(partyView(oldEnc), "rdps"), undefined);
  assert.equal(section(bossView(oldEnc), "interrupts"), undefined);
  assert.equal(section(selfView(oldEnc), "casts"), undefined);
  // As the backend loads it: every credit present and 0.
  const zeroed: NehaSnapshot = {
    ...old,
    players: [
      player("Nehalem", {
        damage: 1000,
        rdps_damage_given: 0,
        rdps_damage_received: 0,
        rdps_unvalued_damage: 0,
      }),
    ],
  };
  assert.equal(section(partyView(encounterOf(zeroed)), "rdps"), undefined);
});

test("PARTY ranks rDPS by player and marks numbers resting on unvalued effects", () => {
  const rdps = section(partyView(enc), "rdps")!;
  assert.deepEqual(
    rdps.rows.map((r) => r.label),
    ["Nehalem *", "Alexia *", "Asrathaela"],
  );
  const alexiaRow = rdps.rows[1]!;
  // rDMG = damage − received + given.
  assert.equal(
    alexiaRow.cells[1]!.title,
    (735793 - 9290 + 4419772).toLocaleString("en-US"),
  );
  assert.equal(alexiaRow.cells[4]!.title, "4,419,772");
  assert.ok(alexiaRow.labelTitle);
  const nehalemRow = rdps.rows[0]!;
  assert.equal(nehalemRow.cells[3]!.title, "2,195,508");
  // Each DPS receives 16.48 to 18.10 % of their damage.
  assert.equal(((2195508 / 12127762) * 100).toFixed(2), "18.10");
  assert.equal(((592639 / 3596208) * 100).toFixed(2), "16.48");
});

test("PARTY says who gave what through which effect, and what has no confirmed value", () => {
  const party = partyView(enc);
  const given = section(party, "rdps-effects")!;
  assert.deepEqual(
    given.rows.map((r) => [r.label, r.sub, r.cells[0]!.title]),
    [
      ["Debilitating Mark", "Alexia", "1,179,629"],
      ["Shrink", "Asrathaela", "202,580"],
    ],
  );
  const unvalued = section(party, "rdps-unvalued")!;
  assert.equal(unvalued.rows[0]!.label, "Light of Protection *");
  assert.equal(unvalued.rows[0]!.sub, "Alexia");
  assert.match(unvalued.note!, /^42% of the damage was dealt under them/);
});

test("an effect without a name shows its id", () => {
  const nameless = {
    ...row("x", "Alexia", 5, 1, "unknown"),
    id: 4242,
    name: null,
  };
  const view = playerEffectsView(
    enc,
    {
      ...enc.entities["Nehalem"]!,
      neha: {
        ...enc.entities["Nehalem"]!.neha!,
        rdps: {
          ...enc.entities["Nehalem"]!.neha!.rdps!,
          unvaluedRows: [nameless],
        },
      },
    },
    false,
  );
  assert.equal(section(view, "rdps-unvalued")!.rows[0]!.label, "#4242 *");
});

test("a player's detail lists what they gave and received", () => {
  const view = playerEffectsView(enc, enc.entities["Nehalem"]!, false);
  const received = section(view, "rdps-received")!;
  assert.deepEqual(
    received.rows.map((r) => [r.label, r.sub]),
    [
      ["Debilitating Mark", "from Alexia"],
      ["Shrink", "from Asrathaela"],
    ],
  );
  assert.equal(
    section(view, "rdps-unvalued")!.rows[0]!.label,
    "Light of Protection *",
  );
  const alexiaView = playerEffectsView(enc, enc.entities["Alexia"]!, false);
  assert.equal(section(alexiaView, "rdps-given")!.rows[0]!.sub, "to Nehalem");
});

test("TANK names barrier casters and the time under control", () => {
  const tank = tankView(enc);
  const casters = section(tank, "barriers-cast")!;
  assert.deepEqual(
    casters.rows.map((r) => [r.label, r.cells[1]!.text, r.cells[2]!.text]),
    [
      ["Alexia", "8", "4"],
      ["Asrathaela", "6", "1"],
    ],
  );
  assert.deepEqual(
    section(tank, "control")!.rows.map((r) => [r.label, r.cells[0]!.text]),
    [
      ["Asrathaela", "16.4s"],
      ["Alexia", "7.3s"],
      ["Nehalem", "3.6s"],
    ],
  );
  const detail = tankPlayerView(enc.entities["Alexia"]!);
  assert.equal(section(detail, "shields")!.rows[0]!.sub, "by Alexia");
  assert.equal(section(detail, "shields-given")!.rows[0]!.sub, "on Asrathaela");
  assert.deepEqual(
    section(detail, "controls")!.rows.map((r) => r.cells[0]!.text),
    ["airborne", "knockdown"],
  );
});

test("BOSS lists the interrupted enemy casts and SELF how the local player's casts ended", () => {
  const cuts = section(bossView(enc), "interrupts")!;
  assert.deepEqual(
    cuts.rows.map((r) => [r.label, r.sub, r.cells[0]!.text]),
    [["Attack", "Divine Auldor", "0:46"]],
  );
  assert.equal(cuts.note, "1 enemy cast cut short");
  const casts = section(selfView(enc), "casts")!;
  assert.deepEqual(
    casts.rows[0]!.cells.map((c) => c.text),
    ["260", "34", "1", "0", "0"],
  );
});
