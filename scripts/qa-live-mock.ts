const player = (
  id: number,
  name: string,
  classId: number,
  className: string,
  damage: number,
  dps: number,
  combatPower: number,
) => ({
  player: { id, name, class_id: classId, class_name: className },
  damage,
  boss_damage: damage,
  dps,
  damage_share: 0,
  hits: 100,
  critical_hits: 50,
  crit_rate: 0.5,
  critical_damage: damage / 2,
  back_hits: 20,
  back_damage: damage / 5,
  front_hits: 30,
  front_damage: damage * 0.3,
  skills: [],
  combat_power: combatPower,
  stagger: Math.round(damage / 100),
});

const snapshot = {
  origin: "demo",
  status: "active",
  started_at_ms: Date.now() - 55_000,
  duration_ms: 55_000,
  total_damage: 20_200_000,
  total_boss_damage: 20_200_000,
  total_dps: 367_273,
  players: [
    player(1, "Homerin", 11, "Gladiator", 11_900_000, 217_600, 265_400),
    player(2, "IAOI", 14, "Ranger", 2_420_000, 44_300, 208_500),
    player(3, "xShadow", 13, "Assassin", 2_320_000, 42_400, 151_100),
    player(4, "Marombeiro", 19, "Brawler", 2_040_000, 37_300, 166_300),
    player(5, "Venvanse", 15, "Sorcerer", 1_540_000, 28_100, 115_000),
  ],
  local_player: "Venvanse",
  ended: false,
  boss: {
    id: 9001,
    name: "Talisra of the Void · Stage 4",
    hp: 8_750_000,
    max_hp: 17_500_000,
    stagger: null,
  },
  cleared: false,
  dummy: false,
  dummy_run: null,
  capture: null,
  map: null,
  enemy_skills: [],
  boss_effects: [],
  deaths: [],
  interrupts: [],
  local_casts: [],
};

const idleSnapshot = {
  ...snapshot,
  status: "idle",
  started_at_ms: null,
  duration_ms: 0,
  total_damage: 0,
  total_boss_damage: 0,
  total_dps: 0,
  players: [],
  boss: null,
};

export const qaLiveMock = `(() => {
  if (window.__TAURI_INTERNALS__) return;
  try {
    const settings = JSON.parse(localStorage.getItem("appSettings") || "{}");
    settings.meter = {
      ...settings.meter,
      showPing: true,
      showFps: true,
      showEnergy: true,
      showEvents: true,
      eventCountdown: true,
      eventSound: true,
    };
    localStorage.setItem("appSettings", JSON.stringify(settings));
  } catch {
    localStorage.setItem(
      "appSettings",
      JSON.stringify({ meter: { showPing: true, showFps: true, showEnergy: true, showEvents: true, eventCountdown: true, eventSound: true } }),
    );
  }
  const callbacks = new Map();
  let next = 1;
  const internals = window.__TAURI_INTERNALS__ = {};
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };
  internals.metadata = {
    currentWindow: { label: "main" },
    currentWebview: { windowLabel: "main", label: "main" },
  };
  internals.transformCallback = (callback) => {
    const id = next++;
    callbacks.set(id, callback);
    return id;
  };
  internals.unregisterCallback = (id) => callbacks.delete(id);
  internals.runCallback = (id, data) => callbacks.get(id)?.(data);
  internals.callbacks = callbacks;
  internals.convertFileSrc = (path) => path;
  window.__NEHA_QA__ = {
    snapshot: ${JSON.stringify(snapshot)},
    clickthrough: false,
    status: { ping_ms: 42, energy: 87, energy_bonus: 25, fps: 144 },
    statusPresets: {
      good: { ping_ms: 42, energy: 87, energy_bonus: 25, fps: 144 },
      fair: { ping_ms: 95, energy: 62, energy_bonus: 15, fps: 45 },
      bad: { ping_ms: 160, energy: 24, energy_bonus: 5, fps: 24 },
    },
  };
  internals.invoke = async (command, args = {}) => {
    if (command === "set_clickthrough") {
      window.__NEHA_QA__.clickthrough = args.set;
      return null;
    }
    if (command === "plugin:app|version") return "0.1.8-qa";
    if (command === "get_status") return structuredClone(window.__NEHA_QA__.status);
    if (command === "get_snapshot") return structuredClone(window.__NEHA_QA__.snapshot);
    if (command === "reset_meter") return ${JSON.stringify(idleSnapshot)};
    return null;
  };
})();`;
