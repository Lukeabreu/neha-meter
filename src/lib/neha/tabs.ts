import type { Encounter, Entity } from "../types.ts";
import type { NehaEffect } from "./types.ts";

export interface TabCell {
  text: string;
  /** The exact value, shown on hover. */
  title?: string;
}

export interface TabRow {
  key: string;
  label: string;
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
      count(effect.applied)
    ]
  }));
}

const effectColumns = [
  { label: "By", tooltip: "Who cast it", wide: true },
  { label: "Uptime", tooltip: "Share of the fight it was on" },
  { label: "Up", tooltip: "Seconds it was on" },
  { label: "Stacks", tooltip: "Stacks that were on during the fight" }
];

function effectSection(key: string, title: string, effects: NehaEffect[], duration: number): TabSection {
  return { key, title, columns: effectColumns, rows: effectRows(effects, duration) };
}

/** Healing by skill and the effects that were on one player; own buffs apart when split. */
export function playerEffectsView(enc: Encounter, entity: Entity, split: boolean): TabView {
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
      { label: "Max", tooltip: "Biggest heal" }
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
        amount(skill.max_heal)
      ]
    }))
  };
  const buffs = effects.filter((effect) => effect.kind === "buff");
  const debuffs = effects.filter((effect) => effect.kind === "debuff");
  const others = effects.filter((effect) => effect.kind !== "buff" && effect.kind !== "debuff");
  const effectSections = split
    ? [
        effectSection(
          "own",
          "Own buffs",
          buffs.filter((effect) => effect.by === entity.name),
          enc.duration
        ),
        effectSection(
          "others",
          "Buffs from others",
          buffs.filter((effect) => effect.by !== entity.name),
          enc.duration
        )
      ]
    : [effectSection("buffs", `Buffs on ${entity.name}`, buffs, enc.duration)];
  if ((healing > 0 || received > 0) && healSection.rows.length === 0) {
    healSection.rows.push({
      key: "total",
      label: "All heals",
      bar: 0,
      cells: [amount(healing), { text: "" }, { text: "" }, { text: "" }, { text: "" }]
    });
  }
  return view(
    [
      ...effectSections,
      effectSection("debuffs", "Debuffs", debuffs, enc.duration),
      effectSection("other", "Other effects", others, enc.duration),
      healSection
    ],
    `No healing or effects on ${entity.name} in this fight.`
  );
}

/** Each player's healing given and received and how many effects were on them. */
export function partyView(enc: Encounter): TabView {
  const rows = players(enc)
    .map((entity) => ({
      entity,
      healing: entity.neha?.healing ?? 0,
      received: entity.neha?.healingReceived ?? 0,
      effects: entity.neha?.effects?.length ?? 0
    }))
    .filter((row) => row.healing > 0 || row.received > 0 || row.effects > 0)
    .sort((a, b) => b.healing - a.healing || b.received - a.received);
  const top = Math.max(0, ...rows.map((row) => Math.max(row.healing, row.received)));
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
          { label: "Effects", tooltip: "Timed effects that were on the player" }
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
            count(row.effects)
          ],
          inspect: row.entity.name
        }))
      }
    ],
    "No healing or effects in this fight."
  );
}

export function selfView(enc: Encounter): TabView {
  const self = enc.entities[enc.localPlayer];
  if (!self) return { sections: [], empty: "Your character is not in this fight." };
  return playerEffectsView(enc, self, true);
}

/** Damage enemies dealt to each player. */
export function tankView(enc: Encounter): TabView {
  const rows = players(enc)
    .filter((entity) => (entity.neha?.taken?.damage ?? 0) > 0 || (entity.neha?.taken?.evaded ?? 0) > 0)
    .sort((a, b) => (b.neha?.taken?.damage ?? 0) - (a.neha?.taken?.damage ?? 0));
  const top = Math.max(0, ...rows.map((entity) => entity.neha?.taken?.damage ?? 0));
  return view(
    [
      {
        key: "tank",
        title: "Damage taken",
        note: "click a player for enemy skills",
        columns: [
          { label: "Taken", tooltip: "Damage taken, the barriers' share included" },
          { label: "Hits", tooltip: "Hits that landed, ticks included" },
          { label: "Evade", tooltip: "Hits evaded" },
          { label: "Parry", tooltip: "Hits parried or blocked" },
          { label: "Barrier", tooltip: "Damage barriers took instead of the player" }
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
              amount(taken.absorbed)
            ],
            inspect: entity.name
          };
        })
      }
    ],
    "No damage taken in this fight."
  );
}

export function tankPlayerView(entity: Entity): TabView {
  const taken = entity.neha?.taken;
  const skills = taken?.skills ?? [];
  const shields = taken?.shields ?? [];
  const top = Math.max(0, ...skills.map((skill) => skill.damage));
  const topShield = Math.max(0, ...shields.map((shield) => shield.absorbed));
  return view(
    [
      {
        key: "taken-skills",
        title: `Hits on ${entity.name}`,
        note: taken ? `HP lost ${short(taken.damage - taken.absorbed)}` : undefined,
        columns: [
          { label: "Damage", tooltip: "Damage taken from this skill" },
          { label: "Share", tooltip: "Share of the damage this player took" },
          { label: "Hits", tooltip: "Hits that landed, ticks included" },
          { label: "Evade", tooltip: "Hits evaded" },
          { label: "Max", tooltip: "Biggest hit" }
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
            amount(skill.max_hit)
          ]
        }))
      },
      {
        key: "shields",
        title: "Barriers",
        columns: [
          { label: "Absorbed", tooltip: "Damage the barrier took", wide: true },
          { label: "Share", tooltip: "Share of the damage this player took" },
          { label: "Hits", tooltip: "Hits it took a share of" }
        ],
        rows: shields.map((shield) => ({
          key: String(shield.skill.id),
          label: shield.skill.name,
          bar: bar(shield.absorbed, topShield),
          cells: [amount(shield.absorbed), percent(shield.absorbed, taken?.damage ?? 0), count(shield.hits)]
        }))
      }
    ],
    `No damage taken by ${entity.name} in this fight.`
  );
}

/** What the enemies did by skill, and the effects that were on the boss. */
export function bossView(enc: Encounter): TabView {
  const skills = enc.neha?.enemySkills ?? [];
  const effects = enc.neha?.bossEffects ?? [];
  const top = Math.max(0, ...skills.map((skill) => skill.damage));
  const boss = enc.currentBoss?.name || enc.currentBossName || "the boss";
  return view(
    [
      {
        key: "enemy-skills",
        title: "Enemy skills",
        columns: [
          { label: "Damage", tooltip: "Damage dealt to players" },
          { label: "Hits", tooltip: "Hits that landed, ticks included" },
          { label: "Evaded", tooltip: "Hits players evaded" },
          { label: "Max", tooltip: "Biggest hit" },
          { label: "Players", tooltip: "Players it reached" }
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
            count(skill.targets)
          ]
        }))
      },
      effectSection(
        "boss-debuffs",
        `Debuffs on ${boss}`,
        effects.filter((effect) => effect.kind === "debuff"),
        enc.duration
      ),
      effectSection(
        "boss-buffs",
        `Buffs on ${boss}`,
        effects.filter((effect) => effect.kind !== "debuff"),
        enc.duration
      )
    ],
    "No enemy skills or boss effects in this fight."
  );
}

const noRecap: TabRow = {
  key: "none",
  label: "No hits recorded in the 10 s before",
  bar: 0,
  cells: [{ text: "" }, { text: "" }, { text: "" }]
};

/** Each death with the hits of the 10 s before it, oldest first. */
export function deathsView(enc: Encounter): TabView {
  const deaths = enc.neha?.deaths ?? [];
  const names = new Map(players(enc).map((entity) => [entity.id, entity]));
  return view(
    deaths.map((death, i) => {
      const entity = names.get(death.id);
      const top = Math.max(0, ...death.recap.map((hit) => hit.damage));
      const killer = [death.killer, death.skill?.name].filter(Boolean).join(" · ");
      return {
        key: `death-${i}`,
        title: `${entity?.name ?? `#${death.id}`} died at ${clock(death.at_ms)}`,
        note: killer ? `killed by ${killer}` : undefined,
        columns: [
          { label: "Before", tooltip: "Seconds before the death" },
          { label: "Damage", tooltip: "Damage of the hit, the barrier's share included" },
          { label: "Barrier", tooltip: "Part of the hit a barrier took" }
        ],
        rows:
          death.recap.length === 0
            ? [noRecap]
            : death.recap.map((hit, j) => ({
                key: String(j),
                label: hit.over_time ? `${hit.skill.name} (tick)` : hit.skill.name,
                sub: hit.source,
                className: entity?.class,
                bar: bar(hit.damage, top),
                cells: [{ text: `-${seconds(hit.before_ms)}` }, amount(hit.damage), amount(hit.absorbed)]
              }))
      };
    }),
    "No one died in this fight."
  );
}
