import type { Encounter, Entity } from "../types.ts";
import type { NehaEffect, NehaRdpsRow } from "./types.ts";

export interface TabCell {
  text: string;
  /** The exact value, shown on hover. */
  title?: string;
}

export interface TabRow {
  key: string;
  label: string;
  /** Shown on hover over the label. */
  labelTitle?: string;
  /** Second line of the label, such as the enemy that used a skill. */
  sub?: string;
  /** Colors the bar with the class color. */
  className?: string;
  /** Width of the bar behind the row, 0 to 100. */
  bar: number;
  cells: TabCell[];
  /** Name of the player a click on the row opens. */
  inspect?: string;
}

export interface TabSection {
  key: string;
  title: string;
  note?: string;
  /** A wide column holds a name. */
  columns: { label: string; tooltip: string; wide?: boolean }[];
  rows: TabRow[];
}

export interface TabView {
  sections: TabSection[];
  /** The line shown instead of the sections when the fight has nothing for this tab. */
  empty: string | null;
}

export function short(n: number): string {
  if (n >= 1e6) return `${+(n / 1e6).toFixed(2)}m`;
  if (n >= 1e3) return `${(n / 1e3).toFixed(1)}k`;
  return String(Math.round(n));
}

function amount(n: number): TabCell {
  return { text: short(n), title: n.toLocaleString("en-US") };
}

function count(n: number): TabCell {
  return { text: n.toLocaleString("en-US") };
}

function percent(part: number, whole: number): TabCell {
  if (whole <= 0) return { text: "-" };
  const value = (part / whole) * 100;
  return { text: value >= 99.95 ? "100%" : `${value.toFixed(1)}%` };
}

function seconds(ms: number): string {
  return `${(ms / 1000).toFixed(1)}s`;
}

export function clock(ms: number): string {
  const total = Math.floor(ms / 1000);
  return `${Math.floor(total / 60)}:${String(total % 60).padStart(2, "0")}`;
}

function bar(value: number, top: number): number {
  return top > 0 ? (value / top) * 100 : 0;
}

export const assistedTip =
  "No confirmed value yet: the damage under it is counted as assisted, not credited.";

function effectName(row: NehaRdpsRow): string {
  return row.name ?? `#${row.id}`;
}

function marked(label: string, assisted: boolean): string {
  return assisted ? `${label} *` : label;
}

function view(sections: TabSection[], empty: string): TabView {
  const filled = sections.filter((section) => section.rows.length > 0);
  return { sections: filled, empty: filled.length > 0 ? null : empty };
}

function players(enc: Encounter): Entity[] {
  return Object.values(enc.entities).filter((entity) => entity.neha);
}

function effectRows(effects: NehaEffect[], duration: number): TabRow[] {
  const top = Math.max(0, ...effects.map((effect) => effect.uptime_ms));
  return effects.map((effect) => ({
    key: `${effect.id}-${effect.by ?? ""}`,
    label: effect.name,
    bar: bar(effect.uptime_ms, top),
    cells: [
      { text: effect.by ?? "?" },
      percent(effect.uptime_ms, duration),
      { text: seconds(effect.uptime_ms) },
      count(effect.applied),
    ],
  }));
}

const effectColumns = [
  { label: "By", tooltip: "Who cast it", wide: true },
  { label: "Uptime", tooltip: "Share of the fight it was on" },
  { label: "Up", tooltip: "Seconds it was on" },
  { label: "Stacks", tooltip: "Stacks that were on during the fight" },
];

function effectSection(
  key: string,
  title: string,
  effects: NehaEffect[],
  duration: number,
): TabSection {
  return {
    key,
    title,
    columns: effectColumns,
    rows: effectRows(effects, duration),
  };
}

function rdmg(entity: Entity): number {
  const stats = entity.damageStats;
  return stats.damageDealt - stats.rdpsDamageReceived + stats.rdpsDamageGiven;
}

function assisted(entity: Entity): boolean {
  const rdps = entity.neha?.rdps;
  return (rdps?.unvaluedDamage ?? 0) > 0 || (rdps?.unvaluedGiven ?? 0) > 0;
}

function rdpsRows(
  rows: NehaRdpsRow[],
  whole: number,
  prefix: string,
  unvalued = false,
): TabRow[] {
  const top = Math.max(0, ...rows.map((row) => row.damage));
  return rows.map((row) => ({
    key: `${row.id}-${row.player}`,
    label: marked(effectName(row), unvalued),
    labelTitle: unvalued ? assistedTip : undefined,
    sub: `${prefix}${row.player_name}`,
    bar: bar(row.damage, top),
    cells: [amount(row.damage), percent(row.damage, whole), count(row.hits)],
  }));
}

/** Who this player's effects helped, whose effects helped them, and what rests on effects with no value. */
export function playerRdpsSections(entity: Entity): TabSection[] {
  const rdps = entity.neha?.rdps;
  if (!rdps) return [];
  const own = entity.damageStats.damageDealt;
  return [
    {
      key: "rdps-given",
      title: `Given by ${entity.name}`,
      note: `+${short(rdps.given)} to others`,
      columns: [
        {
          label: "Added",
          tooltip:
            "Damage the effect added to that player's hits, credited to the caster",
        },
        { label: "Share", tooltip: "Share of what this player gave" },
        { label: "Hits", tooltip: "Hits it was on" },
      ],
      rows: rdpsRows(rdps.givenRows, rdps.given, "to "),
    },
    {
      key: "rdps-received",
      title: `Received by ${entity.name}`,
      note: `−${short(rdps.received)} from others`,
      columns: [
        {
          label: "Added",
          tooltip:
            "Damage the effect added to this player's hits, credited to its caster",
        },
        { label: "Share", tooltip: "Share of this player's damage" },
        { label: "Hits", tooltip: "Hits it was on" },
      ],
      rows: rdpsRows(rdps.receivedRows, own, "from "),
    },
    {
      key: "rdps-unvalued",
      title: "No confirmed value *",
      note: "on this player's hits, not credited",
      columns: [
        {
          label: "Under it",
          tooltip: `Damage of the hits it was on. ${assistedTip}`,
        },
        { label: "Share", tooltip: "Share of this player's damage" },
        { label: "Hits", tooltip: "Hits it was on" },
      ],
      rows: rdpsRows(rdps.unvaluedRows, own, "from ", true),
    },
  ];
}

/** Healing by skill and the effects that were on one player; own buffs apart when split. */
export function playerEffectsView(
  enc: Encounter,
  entity: Entity,
  split: boolean,
): TabView {
  const extras = entity.neha;
  const healSkills = extras?.healSkills ?? [];
  const effects = extras?.effects ?? [];
  const healing = extras?.healing ?? 0;
  const received = extras?.healingReceived ?? 0;
  const topHeal = Math.max(0, ...healSkills.map((skill) => skill.healing));
  const healSection: TabSection = {
    key: "heal-skills",
    title: "Healing by skill",
    note: `given ${short(healing)} · received ${short(received)}`,
    columns: [
      { label: "Heal", tooltip: "Healing done" },
      { label: "Share", tooltip: "Share of this player's healing" },
      { label: "Hits", tooltip: "Heals, ticks included" },
      { label: "Crit", tooltip: "Critical heals" },
      { label: "Max", tooltip: "Biggest heal" },
    ],
    rows: healSkills.map((skill) => ({
      key: String(skill.skill.id),
      label: skill.skill.name,
      bar: bar(skill.healing, topHeal),
      cells: [
        amount(skill.healing),
        percent(skill.healing, healing),
        count(skill.hits),
        percent(skill.critical_hits, skill.hits),
        amount(skill.max_heal),
      ],
    })),
  };
  const buffs = effects.filter((effect) => effect.kind === "buff");
  const debuffs = effects.filter((effect) => effect.kind === "debuff");
  const others = effects.filter(
    (effect) => effect.kind !== "buff" && effect.kind !== "debuff",
  );
  const effectSections = split
    ? [
        effectSection(
          "own",
          "Own buffs",
          buffs.filter((effect) => effect.by === entity.name),
          enc.duration,
        ),
        effectSection(
          "others",
          "Buffs from others",
          buffs.filter((effect) => effect.by !== entity.name),
          enc.duration,
        ),
      ]
    : [effectSection("buffs", `Buffs on ${entity.name}`, buffs, enc.duration)];
  if ((healing > 0 || received > 0) && healSection.rows.length === 0) {
    healSection.rows.push({
      key: "total",
      label: "All heals",
      bar: 0,
      cells: [
        amount(healing),
        { text: "" },
        { text: "" },
        { text: "" },
        { text: "" },
      ],
    });
  }
  return view(
    [
      ...playerRdpsSections(entity),
      ...effectSections,
      effectSection("debuffs", "Debuffs", debuffs, enc.duration),
      effectSection("other", "Other effects", others, enc.duration),
      healSection,
    ],
    `No healing or effects on ${entity.name} in this fight.`,
  );
}

interface EffectTotal {
  row: NehaRdpsRow;
  caster: string;
  damage: number;
  hits: number;
  players: Set<string>;
}

function addEffect(
  totals: Map<string, EffectTotal>,
  row: NehaRdpsRow,
  caster: string,
  helped: string,
) {
  const key = `${row.id}-${caster}`;
  const total = totals.get(key) ?? {
    row,
    caster,
    damage: 0,
    hits: 0,
    players: new Set<string>(),
  };
  total.damage += row.damage;
  total.hits += row.hits;
  total.players.add(helped);
  totals.set(key, total);
}

function effectTotalRows(
  totals: Map<string, EffectTotal>,
  whole: number,
  unvalued: boolean,
): TabRow[] {
  const list = [...totals.values()].sort((a, b) => b.damage - a.damage);
  const top = Math.max(0, ...list.map((total) => total.damage));
  return list.map((total) => ({
    key: `${total.row.id}-${total.caster}`,
    label: marked(effectName(total.row), unvalued),
    labelTitle: unvalued ? assistedTip : undefined,
    sub: total.caster,
    bar: bar(total.damage, top),
    cells: [
      amount(total.damage),
      percent(total.damage, whole),
      count(total.hits),
      count(total.players.size),
    ],
  }));
}

/** rDPS by player, then who gave what through which effect, then the effects with no confirmed value. */
export function rdpsSections(enc: Encounter): TabSection[] {
  const list = players(enc).filter((entity) => entity.neha?.rdps);
  if (list.length === 0 || enc.encounterDamageStats.misc?.rdpsValid === false)
    return [];
  const durationS = Math.max(enc.duration, 1000) / 1000;
  const credited = list.reduce(
    (sum, entity) => sum + entity.damageStats.rdpsDamageGiven,
    0,
  );
  const assistedDamage = list.reduce(
    (sum, entity) => sum + (entity.neha!.rdps!.unvaluedDamage ?? 0),
    0,
  );
  // The backend loads a fight saved before buff credit with every credit at 0.
  if (credited === 0 && assistedDamage === 0) return [];
  const total = enc.encounterDamageStats.totalDamageDealt;
  const given = new Map<string, EffectTotal>();
  const unvalued = new Map<string, EffectTotal>();
  for (const entity of list) {
    for (const row of entity.neha!.rdps!.givenRows)
      addEffect(given, row, entity.name, row.player_name);
    for (const row of entity.neha!.rdps!.unvaluedRows)
      addEffect(unvalued, row, row.player_name, entity.name);
  }
  const ranked = list
    .filter(
      (entity) =>
        entity.damageStats.damageDealt > 0 ||
        entity.damageStats.rdpsDamageGiven > 0,
    )
    .sort((a, b) => rdmg(b) - rdmg(a));
  const top = Math.max(0, ...ranked.map(rdmg));
  const under =
    total > 0 ? Math.min(100, Math.ceil((assistedDamage / total) * 100)) : 0;
  return [
    {
      key: "rdps",
      title: "rDPS by player",
      note:
        assistedDamage > 0
          ? "* partly under effects with no confirmed value"
          : undefined,
      columns: [
        { label: "rDPS", tooltip: "rDMG per second" },
        {
          label: "rDMG",
          tooltip:
            "Own damage, minus what others' effects added to it, plus what this player's effects added to others",
        },
        {
          label: "Own",
          tooltip: "nDMG: damage without what others' effects added to it",
        },
        {
          label: "From",
          tooltip:
            "Damage others' effects added to this player's hits, credited to them",
        },
        {
          label: "To",
          tooltip:
            "Damage this player's effects added to others' hits, credited to this player",
        },
      ],
      rows: ranked.map((entity) => {
        const value = rdmg(entity);
        const stats = entity.damageStats;
        return {
          key: entity.name,
          label: marked(entity.name, assisted(entity)),
          labelTitle: assisted(entity) ? assistedTip : undefined,
          className: entity.class,
          bar: bar(value, top),
          cells: [
            amount(value / durationS),
            amount(value),
            amount(stats.damageDealt - stats.rdpsDamageReceived),
            amount(stats.rdpsDamageReceived),
            amount(stats.rdpsDamageGiven),
          ],
          inspect: entity.name,
        };
      }),
    },
    {
      key: "rdps-effects",
      title: "Who gave what",
      note: `${short(credited)} credited`,
      columns: [
        {
          label: "Added",
          tooltip:
            "Damage the effect added to others' hits, credited to its caster",
        },
        { label: "Share", tooltip: "Share of all credited damage" },
        { label: "Hits", tooltip: "Hits it was on" },
        { label: "Players", tooltip: "Players it helped" },
      ],
      rows: effectTotalRows(given, credited, false),
    },
    {
      key: "rdps-unvalued",
      title: "No confirmed value *",
      note: `${under}% of the damage was dealt under them; their share is not counted`,
      columns: [
        {
          label: "Under it",
          tooltip: `Damage of the hits it was on. ${assistedTip}`,
        },
        { label: "Share", tooltip: "Share of the fight's damage" },
        { label: "Hits", tooltip: "Hits it was on" },
        { label: "Players", tooltip: "Players whose hits it was on" },
      ],
      rows: effectTotalRows(unvalued, total, true),
    },
  ];
}

/** Each player's healing given and received and how many effects were on them. */
export function partyView(enc: Encounter): TabView {
  const rows = players(enc)
    .map((entity) => ({
      entity,
      healing: entity.neha?.healing ?? 0,
      received: entity.neha?.healingReceived ?? 0,
      effects: entity.neha?.effects?.length ?? 0,
    }))
    .filter((row) => row.healing > 0 || row.received > 0 || row.effects > 0)
    .sort((a, b) => b.healing - a.healing || b.received - a.received);
  const top = Math.max(
    0,
    ...rows.map((row) => Math.max(row.healing, row.received)),
  );
  const durationS = Math.max(enc.duration, 1000) / 1000;
  return view(
    [
      {
        key: "party",
        title: "Party",
        note: "click a player for effects and heals",
        columns: [
          { label: "Heal", tooltip: "Healing given" },
          { label: "HPS", tooltip: "Healing given per second" },
          { label: "Recv", tooltip: "Healing received" },
          {
            label: "Effects",
            tooltip: "Timed effects that were on the player",
          },
        ],
        rows: rows.map((row) => ({
          key: row.entity.name,
          label: row.entity.name,
          className: row.entity.class,
          bar: bar(Math.max(row.healing, row.received), top),
          cells: [
            amount(row.healing),
            amount(row.entity.neha?.hps ?? row.healing / durationS),
            amount(row.received),
            count(row.effects),
          ],
          inspect: row.entity.name,
        })),
      },
      ...rdpsSections(enc),
    ],
    "No healing or effects in this fight.",
  );
}

/** How the local player's casts ended, by skill. */
export function castsSection(enc: Encounter): TabSection {
  const casts = enc.neha?.localCasts ?? [];
  const sum = (c: (typeof casts)[number]) =>
    c.finished + c.cancelled + c.interrupted + c.replaced + c.other;
  const top = Math.max(0, ...casts.map(sum));
  const cut = casts.reduce((n, c) => n + c.interrupted, 0);
  return {
    key: "casts",
    title: "Your casts",
    note: cut > 0 ? `${cut} interrupted` : undefined,
    columns: [
      { label: "Done", tooltip: "Casts that finished" },
      { label: "Next", tooltip: "Cut short by your next skill" },
      { label: "Intr", tooltip: "Interrupted" },
      { label: "Cancel", tooltip: "Cancelled" },
      { label: "Other", tooltip: "Ended for another reason" },
    ],
    rows: casts.map((c) => ({
      key: String(c.skill.id),
      label: c.skill.name,
      bar: bar(sum(c), top),
      cells: [
        count(c.finished),
        count(c.replaced),
        count(c.interrupted),
        count(c.cancelled),
        count(c.other),
      ],
    })),
  };
}

export function selfView(enc: Encounter): TabView {
  const self = enc.entities[enc.localPlayer];
  if (!self)
    return { sections: [], empty: "Your character is not in this fight." };
  const own = playerEffectsView(enc, self, true);
  const casts = castsSection(enc);
  if (casts.rows.length === 0) return own;
  return { sections: [...own.sections, casts], empty: null };
}

/** Damage enemies dealt to each player. */
export function tankView(enc: Encounter): TabView {
  const rows = players(enc)
    .filter(
      (entity) =>
        (entity.neha?.taken?.damage ?? 0) > 0 ||
        (entity.neha?.taken?.evaded ?? 0) > 0,
    )
    .sort(
      (a, b) => (b.neha?.taken?.damage ?? 0) - (a.neha?.taken?.damage ?? 0),
    );
  const top = Math.max(
    0,
    ...rows.map((entity) => entity.neha?.taken?.damage ?? 0),
  );
  return view(
    [
      {
        key: "tank",
        title: "Damage taken",
        note: "click a player for enemy skills",
        columns: [
          {
            label: "Taken",
            tooltip: "Damage taken, the barriers' share included",
          },
          { label: "Hits", tooltip: "Hits that landed, ticks included" },
          { label: "Evade", tooltip: "Hits evaded" },
          { label: "Parry", tooltip: "Hits parried or blocked" },
          {
            label: "Barrier",
            tooltip: "Damage barriers took instead of the player",
          },
        ],
        rows: rows.map((entity) => {
          const taken = entity.neha!.taken!;
          return {
            key: entity.name,
            label: entity.name,
            className: entity.class,
            bar: bar(taken.damage, top),
            cells: [
              amount(taken.damage),
              count(taken.hits),
              count(taken.evaded),
              count(taken.parried),
              amount(taken.absorbed),
            ],
            inspect: entity.name,
          };
        }),
      },
      barriersCastSection(enc),
      controlSection(enc),
    ],
    "No damage taken in this fight.",
  );
}

/** Each barrier caster: what their barriers took off hits on anyone, self included. */
function barriersCastSection(enc: Encounter): TabSection {
  const casters = players(enc)
    .map((entity) => ({
      entity,
      absorbed: entity.neha?.absorbedGiven ?? 0,
      rows: entity.neha?.shieldsGiven ?? [],
    }))
    .filter((caster) => caster.rows.length > 0)
    .sort((a, b) => b.absorbed - a.absorbed);
  const top = Math.max(0, ...casters.map((caster) => caster.absorbed));
  return {
    key: "barriers-cast",
    title: "Barriers cast",
    columns: [
      {
        label: "Absorbed",
        tooltip: "Damage this player's barriers took off hits",
        wide: true,
      },
      { label: "Hits", tooltip: "Hits the barriers took a share of" },
      { label: "Players", tooltip: "Players covered, the caster included" },
    ],
    rows: casters.map((caster) => ({
      key: caster.entity.name,
      label: caster.entity.name,
      className: caster.entity.class,
      bar: bar(caster.absorbed, top),
      cells: [
        amount(caster.absorbed),
        count(caster.rows.reduce((n, row) => n + row.hits, 0)),
        count(new Set(caster.rows.map((row) => row.player)).size),
      ],
      inspect: caster.entity.name,
    })),
  };
}

/** Time each player spent under control effects. */
function controlSection(enc: Encounter): TabSection {
  const list = players(enc)
    .filter((entity) => (entity.neha?.controlMs ?? 0) > 0)
    .sort((a, b) => (b.neha?.controlMs ?? 0) - (a.neha?.controlMs ?? 0));
  const top = Math.max(0, ...list.map((entity) => entity.neha?.controlMs ?? 0));
  return {
    key: "control",
    title: "Under control",
    columns: [
      {
        label: "Time",
        tooltip: "Time under at least one control effect; overlaps count once",
      },
      { label: "Share", tooltip: "Share of the fight" },
      { label: "Times", tooltip: "Control effects applied" },
    ],
    rows: list.map((entity) => ({
      key: entity.name,
      label: entity.name,
      className: entity.class,
      bar: bar(entity.neha?.controlMs ?? 0, top),
      cells: [
        { text: seconds(entity.neha?.controlMs ?? 0) },
        percent(entity.neha?.controlMs ?? 0, enc.duration),
        count(
          (entity.neha?.controls ?? []).reduce(
            (n, control) => n + control.applied,
            0,
          ),
        ),
      ],
      inspect: entity.name,
    })),
  };
}

export function tankPlayerView(entity: Entity): TabView {
  const taken = entity.neha?.taken;
  const skills = taken?.skills ?? [];
  const shields = taken?.shields ?? [];
  const top = Math.max(0, ...skills.map((skill) => skill.damage));
  const topShield = Math.max(0, ...shields.map((shield) => shield.absorbed));
  const shieldsGiven = entity.neha?.shieldsGiven ?? [];
  const topGiven = Math.max(0, ...shieldsGiven.map((row) => row.absorbed));
  const controls = entity.neha?.controls ?? [];
  const topControl = Math.max(0, ...controls.map((control) => control.time_ms));
  return view(
    [
      {
        key: "taken-skills",
        title: `Hits on ${entity.name}`,
        note: taken
          ? `HP lost ${short(taken.damage - taken.absorbed)}`
          : undefined,
        columns: [
          { label: "Damage", tooltip: "Damage taken from this skill" },
          { label: "Share", tooltip: "Share of the damage this player took" },
          { label: "Hits", tooltip: "Hits that landed, ticks included" },
          { label: "Evade", tooltip: "Hits evaded" },
          { label: "Max", tooltip: "Biggest hit" },
        ],
        rows: skills.map((skill) => ({
          key: `${skill.source}-${skill.skill.id}`,
          label: skill.skill.name,
          sub: skill.source,
          bar: bar(skill.damage, top),
          cells: [
            amount(skill.damage),
            percent(skill.damage, taken?.damage ?? 0),
            count(skill.hits),
            count(skill.evaded_hits),
            amount(skill.max_hit),
          ],
        })),
      },
      {
        key: "shields",
        title: `Barriers on ${entity.name}`,
        columns: [
          { label: "Absorbed", tooltip: "Damage the barrier took", wide: true },
          { label: "Share", tooltip: "Share of the damage this player took" },
          { label: "Hits", tooltip: "Hits it took a share of" },
        ],
        rows: shields.map((shield) => ({
          key: `${shield.skill.id}-${shield.caster ?? ""}`,
          label: shield.skill.name,
          sub: shield.by ? `by ${shield.by}` : undefined,
          bar: bar(shield.absorbed, topShield),
          cells: [
            amount(shield.absorbed),
            percent(shield.absorbed, taken?.damage ?? 0),
            count(shield.hits),
          ],
        })),
      },
      {
        key: "shields-given",
        title: `Barriers cast by ${entity.name}`,
        note: `${short(entity.neha?.absorbedGiven ?? 0)} absorbed`,
        columns: [
          {
            label: "Absorbed",
            tooltip: "Damage the barrier took off hits on that player",
            wide: true,
          },
          {
            label: "Share",
            tooltip: "Share of what this player's barriers took",
          },
          { label: "Hits", tooltip: "Hits it took a share of" },
        ],
        rows: shieldsGiven.map((row) => ({
          key: `${row.skill.id}-${row.player}`,
          label: row.skill.name,
          sub: `on ${row.player_name}`,
          bar: bar(row.absorbed, topGiven),
          cells: [
            amount(row.absorbed),
            percent(row.absorbed, entity.neha?.absorbedGiven ?? 0),
            count(row.hits),
          ],
        })),
      },
      {
        key: "controls",
        title: `Control on ${entity.name}`,
        note: `${seconds(entity.neha?.controlMs ?? 0)} in all, overlaps once`,
        columns: [
          { label: "Kind", tooltip: "What the effect does", wide: true },
          { label: "Time", tooltip: "Time it was on" },
          { label: "Times", tooltip: "Times it was applied" },
        ],
        rows: controls.map((control) => ({
          key: `${control.id}-${control.by ?? ""}`,
          label: control.name,
          sub: control.by ?? undefined,
          bar: bar(control.time_ms, topControl),
          cells: [
            { text: control.kind },
            { text: seconds(control.time_ms) },
            count(control.applied),
          ],
        })),
      },
    ],
    `Nothing hit, shielded or controlled ${entity.name} in this fight.`,
  );
}

/** What the enemies did by skill, and the effects that were on the boss. */
export function bossView(enc: Encounter): TabView {
  const skills = enc.neha?.enemySkills ?? [];
  const effects = enc.neha?.bossEffects ?? [];
  const top = Math.max(0, ...skills.map((skill) => skill.damage));
  const boss = enc.currentBoss?.name || enc.currentBossName || "the boss";
  const interrupts = enc.neha?.interrupts ?? [];
  return view(
    [
      {
        key: "interrupts",
        title: "Interrupted casts",
        note:
          interrupts.length === 1
            ? "1 enemy cast cut short"
            : `${interrupts.length} enemy casts cut short`,
        columns: [
          { label: "At", tooltip: "Fight time the cast was cut short" },
        ],
        rows: [...interrupts]
          .sort((a, b) => a.at_ms - b.at_ms)
          .map((cut, i) => ({
            key: `${cut.actor}-${cut.at_ms}-${i}`,
            label: cut.skill.name,
            sub: cut.source,
            bar: 0,
            cells: [{ text: clock(cut.at_ms) }],
          })),
      },
      {
        key: "enemy-skills",
        title: "Enemy skills",
        columns: [
          { label: "Damage", tooltip: "Damage dealt to players" },
          { label: "Hits", tooltip: "Hits that landed, ticks included" },
          { label: "Evaded", tooltip: "Hits players evaded" },
          { label: "Max", tooltip: "Biggest hit" },
          { label: "Players", tooltip: "Players it reached" },
        ],
        rows: skills.map((skill) => ({
          key: `${skill.source}-${skill.skill.id}`,
          label: skill.skill.name,
          sub: skill.source,
          bar: bar(skill.damage, top),
          cells: [
            amount(skill.damage),
            count(skill.hits),
            count(skill.evaded_hits),
            amount(skill.max_hit),
            count(skill.targets),
          ],
        })),
      },
      effectSection(
        "boss-debuffs",
        `Debuffs on ${boss}`,
        effects.filter((effect) => effect.kind === "debuff"),
        enc.duration,
      ),
      effectSection(
        "boss-buffs",
        `Buffs on ${boss}`,
        effects.filter((effect) => effect.kind !== "debuff"),
        enc.duration,
      ),
    ],
    "No enemy skills or boss effects in this fight.",
  );
}

const noRecap: TabRow = {
  key: "none",
  label: "No hits recorded in the 10 s before",
  bar: 0,
  cells: [{ text: "" }, { text: "" }, { text: "" }],
};

/** Each death with the hits of the 10 s before it, oldest first. */
export function deathsView(enc: Encounter): TabView {
  const deaths = enc.neha?.deaths ?? [];
  const names = new Map(players(enc).map((entity) => [entity.id, entity]));
  return view(
    deaths.map((death, i) => {
      const entity = names.get(death.id);
      const top = Math.max(0, ...death.recap.map((hit) => hit.damage));
      const killer = [death.killer, death.skill?.name]
        .filter(Boolean)
        .join(" · ");
      return {
        key: `death-${i}`,
        title: `${entity?.name ?? `#${death.id}`} died at ${clock(death.at_ms)}`,
        note: killer ? `killed by ${killer}` : undefined,
        columns: [
          { label: "Before", tooltip: "Seconds before the death" },
          {
            label: "Damage",
            tooltip: "Damage of the hit, the barrier's share included",
          },
          { label: "Barrier", tooltip: "Part of the hit a barrier took" },
        ],
        rows:
          death.recap.length === 0
            ? [noRecap]
            : death.recap.map((hit, j) => ({
                key: String(j),
                label: hit.over_time
                  ? `${hit.skill.name} (tick)`
                  : hit.skill.name,
                sub: hit.source,
                className: entity?.class,
                bar: bar(hit.damage, top),
                cells: [
                  { text: `-${seconds(hit.before_ms)}` },
                  amount(hit.damage),
                  amount(hit.absorbed),
                ],
              })),
      };
    }),
    "No one died in this fight.",
  );
}
