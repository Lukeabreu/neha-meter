<script lang="ts">
  import {
    checkStartOnBoot,
    relaunchApp,
    setAlwaysOnTop,
    setBlur,
    setBossOnlyDamage,
    setMeterMode,
    setStartOnBoot,
    stopNineveh
  } from "#lib/api.ts";
  import { addToast } from "#lib/components/Toaster.svelte";
  import { nehaFeatures } from "#lib/neha/features.ts";
  import { settings } from "#lib/stores.svelte.ts";
  import { networkSettingsChanged } from "#lib/utils/toasts.ts";
  import { createDialog, createRadioGroup, createSlider, melt } from "@melt-ui/svelte";
  import { onMount } from "svelte";
  import { writable } from "svelte/store";
  import { fade } from "svelte/transition";

  import Header from "../Header.svelte";
  import CaptureDiagnostics from "./CaptureDiagnostics.svelte";
  import ClassColors from "./ClassColors.svelte";
  import DatabaseInfo from "./DatabaseInfo.svelte";
  import EventSettings from "./EventSettings.svelte";
  import ScarecrowRuns from "./ScarecrowRuns.svelte";
  import Shortcuts from "./Shortcuts.svelte";

  let currentTab = $state("General");
  let meterMode = settings.app.general.mini;

  let minDuration = writable([settings.app.logs.minEncounterDuration]);
  const {
    elements: { root, range, thumbs, ticks }
  } = createSlider({
    defaultValue: $minDuration,
    value: minDuration,
    min: 0,
    step: 10,
    max: 300
  });

  const {
    elements: { root: radioRoot, item },
    helpers: { isChecked }
  } = createRadioGroup({
    defaultValue: settings.app.mini.info
  });

  const infoOptions = [
    {
      value: "damage",
      label: "Damage %"
    },
    {
      value: "outcomes",
      label: "Hit Summary (Crit/Perfect/Double %)"
    }
  ];

  $effect(() => {
    settings.app.logs.minEncounterDuration = $minDuration[0];
  });

  $effect(() => {
    let isMini = settings.app.general.mini;
    if (isMini === meterMode) return;
    meterMode = isMini;
    (async () => {
      await setMeterMode(isMini);
    })();
  });

  const {
    elements: {
      portalled: exitlagPortalled,
      overlay: exitlagOverlay,
      content: exitlagContent,
      title: exitlagTitle,
      description: exitlagDescription
    },
    states: { open: exitlagOpen }
  } = createDialog();

  let applyingExitlag = $state(false);

  onMount(() => {
    (async () => {
      settings.app.general.startOnBoot = await checkStartOnBoot();
    })();
  });

  const themes = [
    {
      name: "theme-red",
      color: "--color-red-500"
    },
    {
      name: "theme-pink",
      color: "--color-pink-500"
    },
    {
      name: "theme-rose",
      color: "oklch(69.9% 0.123 356.37)"
    },
    {
      name: "theme-violet",
      color: "oklch(72.3% 0.15 293.69)"
    },
    {
      name: "theme-purple",
      color: "--color-purple-500"
    },
    {
      name: "theme-blue",
      color: "--color-blue-500"
    },
    {
      name: "theme-green",
      color: "--color-green-500"
    },
    {
      name: "theme-yellow",
      color: "--color-yellow-500"
    },
    {
      name: "theme-orange",
      color: "--color-orange-500"
    }
  ];

  let before = $state(settings.app.general.autoIface);
  let beforePort = $state(settings.app.general.port);
  let networkChanged = $derived(before !== settings.app.general.autoIface || beforePort !== settings.app.general.port);
  let networkNotification = $state(false);

  $effect(() => {
    if (networkChanged) {
      if (!networkNotification) {
        addToast(networkSettingsChanged);
        setTimeout(() => {
          networkNotification = false;
        }, 20000);
      }
    }
  });
</script>

{#snippet settingsTab(tabName: string)}
  <button
    class="rounded-sm px-2 py-1 text-sm text-nowrap text-white transition focus:outline-hidden {tabName === currentTab
      ? 'border-transparent bg-accent-600/80'
      : 'bg-transparent hover:bg-neutral-700/60'}"
    onclick={() => {
      currentTab = tabName;
    }}
  >
    {tabName}
  </button>
{/snippet}
{#snippet settingOption(category: string, setting: string, name: string, description?: string, breakdown?: boolean)}
  {@const appSettings = settings.app as any}
  <div class="w-fit">
    <label class="flex items-center gap-2">
      {#if !breakdown}
        <input
          type="checkbox"
          bind:checked={appSettings[category][setting]}
          onchange={() => {
            if (category === "general" && setting === "mini") {
              if (settings.app.general.mini) {
                currentTab = "Mini";
              } else {
                settings.app.general.miniEdit = false;
              }
            }
          }}
          class="form-checkbox size-5 rounded-sm border-0 bg-neutral-700 checked:text-accent-600/80 focus:ring-0"
        />
      {:else}
        <input
          type="checkbox"
          bind:checked={appSettings[category]["breakdown"][setting]}
          class="form-checkbox size-5 rounded-sm border-0 bg-neutral-700 checked:text-accent-600/80 focus:ring-0"
        />
      {/if}
      <div class="ml-5">
        <div class="text-sm">{name}</div>
        {#if description}
          <div class="text-xs text-neutral-300">{description}</div>
        {/if}
      </div>
    </label>
  </div>
{/snippet}
{#snippet scaleOption(tab: string)}
  <div class="flex items-center gap-2 py-1">
    <div>
      <select
        id="modifiers"
        bind:value={settings.app.general[tab === "meter" ? "scale" : "logScale"]}
        class="w-28 rounded-lg bg-neutral-700 py-1 text-sm placeholder-neutral-400 focus:border-accent-500 focus:ring-accent-500"
      >
        <option value="0">Small</option>
        <option value="1">Normal</option>
        <option value="2">Large</option>
        <option value="3">Largest</option>
      </select>
    </div>
    <div>{tab === "meter" ? "Meter" : "Logs"} UI Scale</div>
  </div>
{/snippet}
{#snippet themeSetting()}
  <div class="flex flex-col gap-2 py-2">
    <div class="text-sm">Color Theme</div>
    <div class="flex items-center gap-2">
      {#each themes as theme}
        {@render themePreview(theme.name, theme.color)}
      {/each}
    </div>
  </div>
{/snippet}
{#snippet themePreview(theme: string, color: string)}
  <button
    class="size-8 rounded-full opacity-90 hover:opacity-100 {theme === settings.app.general.accentColor
      ? 'border-2 border-white'
      : ''}"
    style="background-color: var({color}); background-color: {color}"
    aria-label={theme}
    onclick={() => {
      settings.app.general.accentColor = theme;
    }}
  ></button>
{/snippet}

<Header title="Settings" />
<div class="mx-auto max-w-[180rem] px-8 py-4">
  <div class="flex flex-col gap-2">
    <div class="flex gap-2 overflow-x-auto px-2 max-md:max-w-[100vw]">
      {@render settingsTab("General")}
      {@render settingsTab("Accessibility")}
      {@render settingsTab("Logs")}
      {@render settingsTab("Meter")}
      {#if settings.app.general.mini}
        {@render settingsTab("Mini")}
      {/if}
      {#if nehaFeatures.buffs}
        {@render settingsTab("Buffs")}
      {/if}
      {@render settingsTab("Colors")}
      {@render settingsTab("Shortcuts")}
      {@render settingsTab("Database")}
      {@render settingsTab("Diagnostics")}
    </div>
    <div class="flex flex-col gap-2 px-4 py-2">
      {#if currentTab === "General"}
        {@render themeSetting()}
        {@render settingOption("general", "mini", "Mini Mode", "Experimental horizontal mode for live meter.")}
        {@render settingOption(
          "general",
          "autoShow",
          "Auto Show/Hide",
          "Automatically show and hide meter window when encounter starts and ends."
        )}
        {#if settings.app.general.autoShow}
          <div class="flex items-center">
            <input
              type="number"
              class="form-input h-8 w-12 rounded-md border-0 bg-neutral-700 text-sm focus:ring-0"
              bind:value={settings.app.general.autoHideDelay}
              placeholder={settings.app.general.autoHideDelay.toString()}
            />
            <div class="ml-5">
              <div>Hide Delay</div>
              <div class="text-xs text-neutral-300">
                Set a delay in seconds before the meter hides after an encounter ends.
              </div>
            </div>
          </div>
        {/if}
        <label class="flex items-center gap-2" class:hidden={!nehaFeatures.startOnBoot}>
          <input
            type="checkbox"
            bind:checked={settings.app.general.startOnBoot}
            onchange={async () => {
              await setStartOnBoot(settings.app.general.startOnBoot);
            }}
            class="form-checkbox size-5 rounded-sm border-0 bg-neutral-700 checked:text-accent-600 focus:ring-0"
          />
          <div class="ml-5">
            <div class="text-sm">Start with Windows</div>
            <div class="text-xs text-neutral-300">Automatically start the app when Windows boots up.</div>
          </div>
        </label>
        {@render settingOption(
          "general",
          "lowPerformanceMode",
          "Low Performance Mode",
          "Numbers jump to each new value instead of gliding, and the boss and dummy bars stop animating."
        )}
        {@render settingOption(
          "general",
          "oledFade",
          "OLED Idle Fade",
          "Fade the live and mini overlays after 30 seconds without combat or interaction."
        )}
        {@render settingOption(
          "general",
          "oledShift",
          "OLED Pixel Shift",
          "Move an idle overlay by one pixel every five minutes to reduce static image retention."
        )}
        {@render settingOption(
          "general",
          "showNames",
          "Show Player Names",
          "Show player names if it's loaded. If disabled, it will show the class name (e.g. Arcanist)."
        )}
        {@render settingOption(
          "general",
          "showGearScore",
          "Show Combat Power",
          "Show the player's Combat Power (CP) before the name if it's loaded."
        )}
        {@render settingOption(
          "general",
          "hideNames",
          "Hide Names",
          "Hides player names completely, will not show class name either."
        )}
        {#if nehaFeatures.screenshot}{@render settingOption(
          "general",
          "hideLogo",
          "Hide Logo in Screenshot",
          'Hides the meter name "Neha Meter" in the screenshot.'
        )}{/if}
        <label class="flex items-center gap-2">
          <input
            type="checkbox"
            bind:checked={settings.app.general.bossOnlyDamage}
            onchange={() => {
              setBossOnlyDamage(settings.app.general.bossOnlyDamage);
            }}
            class="form-checkbox size-5 rounded-sm border-0 bg-neutral-700 checked:text-accent-600/80 focus:ring-0"
          />
          <div class="ml-5">
            <div class="text-sm">Boss Only Damage</div>
            <div class="text-xs text-neutral-300">Only track damage dealt to bosses.</div>
          </div>
        </label>
        {@render settingOption(
          "general",
          "showDetails",
          "Show Details",
          "Shows the DETAILS tab in the live meter: each player's deaths with the hits before them, and your skill table."
        )}
        {@render settingOption(
          "general",
          "showRaidsOnly",
          "Show Raids Only",
          "Leave Training Scarecrow runs out of Past Encounters; they stay under its Training dummy filter. The list says how many fights this hides."
        )}
        <label class="flex items-center gap-2" class:hidden={!nehaFeatures.capturePort}>
          <input
            type="checkbox"
            bind:checked={settings.app.general.autoIface}
            onchange={() => {}}
            class="form-checkbox size-5 rounded-sm border-0 bg-neutral-700 checked:text-accent-600/80 focus:ring-0"
          />
          <div class="ml-5">
            <div class="text-sm">Auto Port Selection</div>
            <div class="text-xs text-neutral-300">Automatically select port to listen on. (Requires Restart)</div>
          </div>
        </label>
        {#if nehaFeatures.capturePort && !settings.app.general.autoIface}
          <div>
            <label class="flex items-center">
              <input
                type="number"
                class="form-input h-8 w-18 rounded-md border-0 bg-neutral-700 text-sm focus:ring-0"
                bind:value={settings.app.general.port}
                placeholder={settings.app.general.port.toString()}
              />
              <div class="ml-5">
                <div>Port</div>
                <div class="text-xs text-neutral-300">
                  Set custom port if not using default. Default is 6040. (Requires Restart)
                </div>
              </div>
            </label>
          </div>
        {/if}
        {#if nehaFeatures.liveShare}{@render settingOption(
          "general",
          "experimentalFeatures",
          "Enable Experimental Features",
          "Enables experimental features that may not be fully complete or stable."
        )}{/if}
        <div class="w-fit" class:hidden={!nehaFeatures.captureDriver}>
          <label class="flex items-center gap-2">
            <input
              type="checkbox"
              checked={settings.app.general.exitlagCompat}
              class="form-checkbox size-5 rounded-sm border-0 bg-neutral-700 checked:text-accent-600/80 focus:ring-0"
              onclick={(e) => {
                e.preventDefault();
                $exitlagOpen = true;
              }}
            />
            <div class="ml-5">
              <div class="text-sm">ExitLag Compatibility</div>
              <div class="text-xs text-neutral-300">Turn on this setting if you're using ExitLag with Aion 2.</div>
            </div>
          </label>
        </div>
      {:else if currentTab === "Logs"}
        <div class="flex flex-col gap-2">
          <label class="flex items-center justify-between gap-2">
            <div>Minimum Encounter Duration (to be shown)</div>
            <input
              type="text"
              disabled
              class="form-input h-8 w-16 rounded-md border-0 bg-neutral-700 text-sm focus:ring-0"
              value={$minDuration[0] + "s"}
            />
          </label>
          <span use:melt={$root} class="relative flex h-[20px] items-center">
            <span class="h-[3px] w-full bg-neutral-700">
              <span use:melt={$range} class="h-[3px] bg-accent-500/80"></span>
            </span>

            {#each $ticks as tick}
              <span use:melt={tick} class="h-[3px] w-[3px] rounded-full bg-neutral-300/50"></span>
            {/each}

            <span use:melt={$thumbs[0]} class="h-5 w-5 rounded-full bg-white focus:ring-0"></span>
          </span>
        </div>
        {@render settingOption(
          "logs",
          "abbreviateHeader",
          "Abbreviate Header",
          "Abbreviates the Total DMG and Total DPS numbers in the header"
        )}
        {#if nehaFeatures.parties}{@render settingOption(
          "logs",
          "splitPartyDamage",
          "Split Party Damage",
          "Split players into their respective parties for damage dealt"
        )}{/if}
        {#if nehaFeatures.parties}{@render settingOption(
          "logs",
          "splitPartyBuffs",
          "Split Party Buffs",
          "Split players into their respective parties for party buffs"
        )}{/if}
        {@render settingOption(
          "logs",
          "deathTime",
          "Deaths",
          "Show how many times a party member died and how long they have been dead"
        )}
        {#if nehaFeatures.incapacitation}{@render settingOption(
          "logs",
          "incapacitatedTime",
          "Incapacitated Time",
          "Show how long a party member has been incapacitated for (e.g. on the floor, paralyzed, stunned, grabbed)"
        )}{/if}
        {@render settingOption(
          "logs",
          "damage",
          "Damage",
          "Show the damage dealt by the player in the current encounter"
        )}
        {#if nehaFeatures.buffCredit}{@render settingOption("logs", "ndmg", "nDMG", "Neutral Damage (self damage with incoming buffs removed)")}{/if}
        {#if nehaFeatures.buffCredit}{@render settingOption(
          "logs",
          "rdmg",
          "rDMG",
          "Raid Damage (self damage + damage given to others from synergies and buffs)"
        )}{/if}
        {#if nehaFeatures.unbuffedDamage}{@render settingOption(
          "logs",
          "unbuffedDamage",
          "uDMG",
          "Unbuffed Damage Dealt (damage excluding support buffs/debuffs)"
        )}{/if}
        {#if nehaFeatures.unbuffedDamage}{@render settingOption("logs", "supportContrib", "Contribution %", "Show legacy uDPS Con% contribution column")}{/if}
        {#if nehaFeatures.buffCredit}{@render settingOption("logs", "rdpsContrib", "rCon%", "Show rDPS rCon% contribution column")}{/if}
        {@render settingOption(
          "logs",
          "damagePercent",
          "Damage %",
          "Show the damage percentage of the player relative to the entire raid"
        )}
        {@render settingOption("logs", "dps", "DPS", "Show the current damage per second")}
        {#if nehaFeatures.buffCredit}{@render settingOption(
          "logs",
          "ndps",
          "nDPS",
          "Neutral Damage per second (self damage with incoming buffs removed)"
        )}{/if}
        {#if nehaFeatures.buffCredit}{@render settingOption(
          "logs",
          "rdps",
          "rDPS",
          "Raid Damage per second (self damage + damage given to others from synergies and buffs)"
        )}{/if}
        {#if nehaFeatures.unbuffedDamage}{@render settingOption(
          "logs",
          "unbuffedDps",
          "Unbuffed/Buffed DPS",
          "Pseudo rDPS from in-game Combat Analyzer. Shows damage per second without support buffs"
        )}{/if}
        {@render settingOption(
          "logs",
          "hps",
          "HPS",
          "Show the healing per second done to players. Hidden when nobody healed"
        )}
        {@render settingOption("logs", "critRate", "Crit Rate", "Show the critical strike rate")}
        {@render settingOption(
          "logs",
          "rolledCritRate",
          "Crit Rate Without Guaranteed Crits",
          "Show the crit rate over hits that could miss the crit, leaving out skills that always crit. Hover the value for the raw rate"
        )}
        {@render settingOption("logs", "critDmg", "Crit Damage", "Show percentage of damage that crit")}
        {@render settingOption(
          "logs",
          "perfectRate",
          "Perfect %",
          "Show the percentage of direct hits that were perfect"
        )}
        {@render settingOption(
          "logs",
          "doubleRate",
          "Double %",
          "Show the percentage of direct hits that dealt double damage"
        )}
        {@render settingOption("logs", "frontAtk", "Front Attack", "Show the front attack percentage")}
        {@render settingOption("logs", "backAtk", "Back Attack", "Show the back attack percentage")}
        {@render settingOption(
          "logs",
          "positionalDmgPercent",
          "Positional Damage %",
          "Show front/back attack percentage as % of total damage"
        )}
        {@render settingOption("logs", "stagger", "Stagger", "Show the total stagger damage dealt")}
        {#if nehaFeatures.counters}{@render settingOption("logs", "counters", "Counters", "Show the number of counters hit")}{/if}
        {#if nehaFeatures.skillInterrupts}{@render settingOption(
          "logs",
          "skillInterrupts",
          "Skill Interrupts",
          "Show how many times player skills were interrupted (broken down by paralysis, push, crowd control, grab, and other)"
        )}{/if}
        <div class="mt-4 h-px w-full bg-neutral-600"></div>
        <div class="py-2 text-sm">Skill Breakdown</div>
        {@render settingOption("logs", "damage", "Skill Damage", "Show the total damage dealt by the skill", true)}
        {@render settingOption(
          "logs",
          "damagePercent",
          "Skill Damage %",
          "Show the damage percentage of the skill relative to all skills",
          true
        )}
        {@render settingOption("logs", "dps", "Skill DPS", "Show the damage per second of the skill", true)}
        {#if nehaFeatures.buffCredit}{@render settingOption(
          "logs",
          "ndps",
          "Skill nDMG / nDPS",
          "Neutral Damage and Neutral DPS per skill (self damage with incoming buffs removed)",
          true
        )}{/if}
        {@render settingOption(
          "logs",
          "critRate",
          "Skill Crit Rate",
          "Show the critical strike rate of the skill",
          true
        )}
        {#if nehaFeatures.castLog}{@render settingOption(
          "logs",
          "adjustedCritRate",
          "Skill Adjusted Crit Rate",
          "Show the adjusted critical strike rate. Hits that are less than 5% of the average cast are excluded. Useful for skills with one big hit and many smaller hits like Doomsday.",
          true
        )}{/if}
        {@render settingOption(
          "logs",
          "critDmg",
          "Skill Crit Damage",
          "Show the percentage of damage that crit for the skill",
          true
        )}
        {@render settingOption(
          "logs",
          "perfectRate",
          "Skill Perfect %",
          "Show the percentage of the skill's direct hits that were perfect",
          true
        )}
        {@render settingOption(
          "logs",
          "doubleRate",
          "Skill Double %",
          "Show the percentage of the skill's direct hits that dealt double damage",
          true
        )}
        {@render settingOption(
          "logs",
          "frontAtk",
          "Skill Front Attack",
          "Show the front attack percentage of the skill",
          true
        )}
        {@render settingOption(
          "logs",
          "backAtk",
          "Skill Back Attack",
          "Show the back attack percentage of the skill",
          true
        )}
        {@render settingOption(
          "logs",
          "parriedRate",
          "Skill Parried %",
          "Show the percentage of the skill's direct hits the target parried or blocked",
          true
        )}
        {@render settingOption(
          "logs",
          "evadedRate",
          "Skill Evaded %",
          "Show the percentage of the skill's hits the target evaded",
          true
        )}
        {@render settingOption(
          "logs",
          "multiRate",
          "Skill Multi-hit %",
          "Show the percentage of the skill's direct hits that carried extra hits",
          true
        )}
        {@render settingOption(
          "logs",
          "avgDamage",
          "Skill Average Damage",
          "Show the average damage dealt by the skill",
          true
        )}
        {@render settingOption(
          "logs",
          "maxDamage",
          "Skill Max Damage",
          "Show the maximum damage dealt by the skill",
          true
        )}
        {@render settingOption(
          "logs",
          "extraHits",
          "Skill Extra Hits",
          "Show the number of extra hits of the skill and their damage",
          true
        )}
        {@render settingOption(
          "logs",
          "dot",
          "Skill DoT",
          "Show the damage over time of the skill and its number of ticks",
          true
        )}
        {@render settingOption(
          "logs",
          "casts",
          "Skill Casts",
          "Show the total number of casts of the skill (note: cancelled skills still count as cast)",
          true
        )}
        {#if nehaFeatures.skillInterrupts}{@render settingOption(
          "logs",
          "interrupts",
          "Skill Interrupts",
          "Show how many times each skill was interrupted by paralysis, push, crowd control, grab, or other effects",
          true
        )}{/if}
        {@render settingOption("logs", "cpm", "Skill Casts/min", "Show the casts per minute of the skill", true)}
        {@render settingOption(
          "logs",
          "interval",
          "Skill Interval",
          "Show the average seconds between uses of the skill",
          true
        )}
        {@render settingOption(
          "logs",
          "hits",
          "Skill Hits",
          "Show the hits of the skill (note: each tick of a multi-hit skill is counted as a hit)",
          true
        )}
        {@render settingOption("logs", "hpm", "Skill Hits/min", "Show the hits per minute of the skill", true)}
      {:else if currentTab === "Meter"}
        <ScarecrowRuns />
        {@render settingOption("meter", "bossInfo", "Boss HP Info", "Show boss info in live meter")}
        {#if nehaFeatures.bossHpBars}{@render settingOption(
          "meter",
          "bossHpBar",
          "Boss HP Bars",
          "Show boss HP bars (e.g. x65) for the current boss. turn this off to show hp percentage."
        )}{/if}
        {@render settingOption(
          "meter",
          "splitBossHpBar",
          "Split Boss HP Bar",
          "Add vertical bars to the boss hp at 25%, 50%, and 75% intervals."
        )}
        {@render settingOption(
          "meter",
          "showTimeUntilKill",
          "Show Time To Kill",
          "Shows approximate time until Boss HP reaches 0"
        )}
        {@render settingOption(
          "meter",
          "showBossPace",
          "Show Boss DPS",
          "Shows the party's damage on the boss over the last 30 seconds next to the fight DPS"
        )}
        {@render settingOption(
          "meter",
          "showEnrage",
          "Show Enrage Timer",
          "Shows the time left until the boss enrages. Green: the boss dies first at the current pace. Red: too slow. ~ means the timer is an estimate"
        )}
        {@render settingOption(
          "meter",
          "showStagger",
          "Show Boss Stagger",
          "Shows the boss's stagger gauge on the boss bar: how much is left, locked, or broken. Nothing for a boss without a gauge"
        )}
        {#if nehaFeatures.personalBest}{@render settingOption(
          "meter",
          "personalBest",
          "Personal Best",
          "Show how your nDPS/Buff Performance compares with your best cleared log of this fight "
        )}{/if}
        {@render settingOption(
          "meter",
          "showClassColors",
          "Show Class Colors",
          "Shows class colors in the meter. Width of the bar shows relative % damage dealt."
        )}
        {@render settingOption(
          "meter",
          "pinSelf",
          "Pin Me to Top",
          "Always list your own row first, in the live and the mini meter."
        )}
        {@render settingOption(
          "meter",
          "dimDead",
          "Dim Dead Players",
          "Fade a player's row while they are dead, in the live and the mini meter."
        )}
        {@render settingOption(
          "meter",
          "fullNumbers",
          "Full Numbers",
          "Show damage and DPS in full in the live and the mini meter: 141,645 instead of 141.6k."
        )}
        <label class="flex items-center">
          <input
            type="number"
            min="0"
            max="50"
            class="form-input h-8 w-14 rounded-md border-0 bg-neutral-700 text-sm focus:ring-0"
            bind:value={settings.app.meter.maxRows}
            onchange={() => {
              settings.app.meter.maxRows = Math.min(Math.max(Math.round(Number(settings.app.meter.maxRows) || 0), 0), 50);
            }}
          />
          <div class="ml-5">
            <div class="text-sm">Max Rows</div>
            <div class="text-xs text-neutral-300">
              How many players the live meter lists, 0 for everyone (the mini meter shows at most 8). Your own row
              always stays.
            </div>
          </div>
        </label>
        <label class="flex items-center gap-2">
          <input
            type="range"
            min="0.2"
            max="1"
            step="0.05"
            class="w-28 accent-accent-500"
            bind:value={settings.app.meter.opacity}
            onchange={() => {
              settings.app.meter.opacity = Number(settings.app.meter.opacity);
            }}
          />
          <div class="ml-5">
            <div class="text-sm">Meter Opacity: {Math.round(settings.app.meter.opacity * 100)}%</div>
            <div class="text-xs text-neutral-300">How see-through the live and the mini meter are.</div>
          </div>
        </label>
        <label class="flex items-center gap-2">
          <input
            type="range"
            min="0"
            max="1"
            step="0.05"
            class="w-28 accent-accent-500"
            bind:value={settings.app.meter.background}
          />
          <div class="ml-5">
            <div class="text-sm">Background: {Math.round(settings.app.meter.background * 100)}%</div>
            <div class="text-xs text-neutral-300">How dark the background behind the rows is; text and bars stay solid.</div>
          </div>
        </label>
        <label class="flex items-center gap-2">
          <input
            type="range"
            min="0.2"
            max="1"
            step="0.05"
            class="w-28 accent-accent-500"
            bind:value={settings.app.meter.lockedOpacity}
          />
          <div class="ml-5">
            <div class="text-sm">Locked Opacity: {Math.round(settings.app.meter.lockedOpacity * 100)}%</div>
            <div class="text-xs text-neutral-300">Opacity of the live meter while clicks pass through it (Toggle Clickthrough shortcut).</div>
          </div>
        </label>
        {@render settingOption("meter", "rankNumbers", "Show Rank Numbers", "Show each player's place (1, 2, 3...) before the name in the live and the mini meter.")}
        {@render settingOption("meter", "onlySelf", "Show Only My Damage", "List only your own row in the live and the mini meter. The totals still count everyone.")}
        {@render settingOption("meter", "firstAtBottom", "First Place at the Bottom", "List the live meter from the last place up, for a meter low on the screen.")}
        {@render settingOption("meter", "focusMode", "Focus Mode", "Hide the header, boss bar and tabs during a fight. Hover the meter to bring them back.")}
        {@render settingOption("meter", "minimal", "Minimal Meter", "Show only the player rows, always. Hover the meter to bring the header and tabs back.")}
        {@render settingOption("meter", "copyButton", "Copy Button", "A button in the live meter's header that copies the list on screen as text, ready to paste in a chat.")}
        {@render settingOption("meter", "showPing", "Show Ping", "Show the latest latency measured from the game's clock synchronization. Hidden until a valid measurement arrives.")}
        {@render settingOption("meter", "showFps", "Show FPS", "Measure Aion2.exe with PresentMon on Windows. The collector starts only while this option is on.")}
        {@render settingOption("meter", "showEnergy", "Show Energy", "Show the logged character's energy when the game reports its contents ticket.")}
        <EventSettings />
        {@render settingOption("meter", "combatOnly", "Only Show During Combat", "Show the live and the mini meter only during a fight, hiding them 10 s after it ends.")}
        <label class="flex items-center gap-2">
          <select
            bind:value={settings.app.meter.font}
            class="form-select w-28 rounded-md border-0 bg-neutral-700 text-sm focus:ring-0"
          >
            <option value="default">Default</option>
            <option value="system">System</option>
            <option value="mono">Monospace</option>
          </select>
          <div class="ml-5">
            <div class="text-sm">Meter Font</div>
            <div class="text-xs text-neutral-300">Font of the live and the mini meter.</div>
          </div>
        </label>
        <label class="flex items-center gap-2">
          <select
            bind:value={settings.app.meter.barHeight}
            class="form-select w-28 rounded-md border-0 bg-neutral-700 text-sm focus:ring-0"
          >
            <option value="compact">Compact</option>
            <option value="normal">Normal</option>
            <option value="tall">Tall</option>
          </select>
          <div class="ml-5">
            <div class="text-sm">Row Height</div>
            <div class="text-xs text-neutral-300">Height of each player row in the live meter.</div>
          </div>
        </label>
        {#if nehaFeatures.parties}{@render settingOption(
          "meter",
          "splitPartyBuffs",
          "Split Party Buffs",
          "Split players into their respective parties for party buffs"
        )}{/if}
        {#if nehaFeatures.parties}{@render settingOption(
          "meter",
          "pinSelfParty",
          "Pin Player Party",
          "Pin the local player's party to the top of the meter in the when party buffs are split."
        )}{/if}
        {@render settingOption(
          "meter",
          "deathTime",
          "Deaths",
          "Show how many times a party member died and how long they have been dead"
        )}
        {#if nehaFeatures.incapacitation}{@render settingOption(
          "meter",
          "incapacitatedTime",
          "Incapacitated Time",
          "Show how long a party member has been incapacitated for (e.g. on the floor, paralyzed, stunned, grabbed)"
        )}{/if}
        {@render settingOption("meter", "damage", "Damage", "Show the damage dealt by player in the current encounter")}
        {#if nehaFeatures.buffCredit}{@render settingOption("meter", "ndmg", "nDMG", "Neutral Damage (self damage with incoming buffs removed)")}{/if}
        {#if nehaFeatures.buffCredit}{@render settingOption(
          "meter",
          "rdmg",
          "rDMG",
          "Raid Damage (self damage + damage given to others from synergies and buffs)"
        )}{/if}
        {#if nehaFeatures.unbuffedDamage}{@render settingOption(
          "meter",
          "unbuffedDamage",
          "uDMG",
          "Unbuffed Damage Dealt (damage excluding support buffs/debuffs)"
        )}{/if}
        {#if nehaFeatures.unbuffedDamage}{@render settingOption(
          "meter",
          "supportContrib",
          "Contribution %",
          "Show legacy uDPS Con% contribution column"
        )}{/if}
        {#if nehaFeatures.buffCredit}{@render settingOption("meter", "rdpsContrib", "rCon%", "Show rDPS rCon% contribution column")}{/if}
        {@render settingOption(
          "meter",
          "damagePercent",
          "Damage %",
          "Show the damage percentage of the player relative to the entire raid"
        )}
        {@render settingOption("meter", "dps", "DPS", "Show the current damage per second")}
        {#if nehaFeatures.buffCredit}{@render settingOption(
          "meter",
          "ndps",
          "nDPS",
          "Neutral Damage per second (self damage with incoming buffs removed)"
        )}{/if}
        {#if nehaFeatures.buffCredit}{@render settingOption(
          "meter",
          "rdps",
          "rDPS",
          "Raid Damage per second (self damage + damage given to others from synergies and buffs)"
        )}{/if}
        {#if nehaFeatures.unbuffedDamage}{@render settingOption(
          "meter",
          "unbuffedDps",
          "Unbuffed/Buffed DPS",
          "Pseudo rDPS from in-game Combat Analyzer. Shows damage per second without support buffs"
        )}{/if}
        {@render settingOption(
          "meter",
          "hps",
          "HPS",
          "Show the healing per second done to players. Hidden when nobody healed"
        )}
        {@render settingOption("meter", "critRate", "Crit Rate", "Show the critical strike rate")}
        {@render settingOption(
          "meter",
          "rolledCritRate",
          "Crit Rate Without Guaranteed Crits",
          "Show the crit rate over hits that could miss the crit, leaving out skills that always crit. Hover the value for the raw rate"
        )}
        {@render settingOption("meter", "critDmg", "Crit Damage", "Show percentage of damage that crit")}
        {@render settingOption(
          "meter",
          "perfectRate",
          "Perfect %",
          "Show the percentage of direct hits that were perfect"
        )}
        {@render settingOption(
          "meter",
          "doubleRate",
          "Double %",
          "Show the percentage of direct hits that dealt double damage"
        )}
        {@render settingOption("meter", "frontAtk", "Front Attack", "Show the front attack percentage")}
        {@render settingOption("meter", "backAtk", "Back Attack", "Show the back attack percentage")}
        {@render settingOption(
          "meter",
          "positionalDmgPercent",
          "Positional Damage %",
          "Show front/back attack percentage as % of total damage instead of % of hits"
        )}
        {@render settingOption("meter", "stagger", "Stagger", "Show the total stagger damage dealt")}
        {#if nehaFeatures.counters}{@render settingOption("meter", "counters", "Counters", "Show the number of counters hit")}{/if}
        {#if nehaFeatures.skillInterrupts}{@render settingOption(
          "meter",
          "skillInterrupts",
          "Skill Interrupts",
          "Show how many times your skills were cancelled (interrupted by paralysis, push, crowd control, grab, etc.)"
        )}{/if}
        <div class="mt-4 h-px w-full bg-neutral-600"></div>
        <div class="py-2 text-sm">Skill Breakdown</div>
        {@render settingOption("meter", "damage", "Skill Damage", "Show the total damage dealt by the skill", true)}
        {@render settingOption(
          "meter",
          "damagePercent",
          "Skill Damage %",
          "Show the damage percentage of the skill relative to all skills",
          true
        )}
        {@render settingOption("meter", "dps", "Skill DPS", "Show the damage per second of the skill", true)}
        {#if nehaFeatures.buffCredit}{@render settingOption(
          "meter",
          "ndps",
          "Skill nDMG / nDPS",
          "Neutral Damage and Neutral DPS per skill (self damage with incoming buffs removed)",
          true
        )}{/if}
        {@render settingOption(
          "meter",
          "critRate",
          "Skill Crit Rate",
          "Show the critical strike rate of the skill",
          true
        )}
        {@render settingOption(
          "meter",
          "critDmg",
          "Skill Crit Damage",
          "Show the percentage of damage that crit for the skill",
          true
        )}
        {@render settingOption(
          "meter",
          "perfectRate",
          "Skill Perfect %",
          "Show the percentage of the skill's direct hits that were perfect",
          true
        )}
        {@render settingOption(
          "meter",
          "doubleRate",
          "Skill Double %",
          "Show the percentage of the skill's direct hits that dealt double damage",
          true
        )}
        {@render settingOption(
          "meter",
          "frontAtk",
          "Skill Front Attack",
          "Show the front attack percentage of the skill",
          true
        )}
        {@render settingOption(
          "meter",
          "backAtk",
          "Skill Back Attack",
          "Show the back attack percentage of the skill",
          true
        )}
        {@render settingOption(
          "meter",
          "parriedRate",
          "Skill Parried %",
          "Show the percentage of the skill's direct hits the target parried or blocked",
          true
        )}
        {@render settingOption(
          "meter",
          "evadedRate",
          "Skill Evaded %",
          "Show the percentage of the skill's hits the target evaded",
          true
        )}
        {@render settingOption(
          "meter",
          "multiRate",
          "Skill Multi-hit %",
          "Show the percentage of the skill's direct hits that carried extra hits",
          true
        )}
        {@render settingOption(
          "meter",
          "avgDamage",
          "Skill Average Damage",
          "Show the average damage dealt by the skill",
          true
        )}
        {@render settingOption(
          "meter",
          "maxDamage",
          "Skill Max Damage",
          "Show the maximum damage dealt by the skill",
          true
        )}
        {@render settingOption(
          "meter",
          "extraHits",
          "Skill Extra Hits",
          "Show the number of extra hits of the skill and their damage",
          true
        )}
        {@render settingOption(
          "meter",
          "dot",
          "Skill DoT",
          "Show the damage over time of the skill and its number of ticks",
          true
        )}
        {@render settingOption(
          "meter",
          "casts",
          "Skill Casts",
          "Show the total number of casts of the skill (note: cancelled skills still count as cast)",
          true
        )}
        {#if nehaFeatures.skillInterrupts}{@render settingOption(
          "meter",
          "interrupts",
          "Skill Interrupts",
          "Show how many times each skill was interrupted by paralysis, push, crowd control, grab, or other effects",
          true
        )}{/if}
        {@render settingOption("meter", "cpm", "Skill Casts/min", "Show the casts per minute of the skill", true)}
        {@render settingOption(
          "meter",
          "interval",
          "Skill Interval",
          "Show the average seconds between uses of the skill",
          true
        )}
        {@render settingOption(
          "meter",
          "hits",
          "Skill Hits",
          "Show the hits of the skill (note: each tick of a multi-hit skill is counted as a hit)",
          true
        )}
        {@render settingOption("meter", "hpm", "Skill Hits/min", "Show the hits per minute of the skill", true)}
      {:else if currentTab === "Mini"}
        {@render settingOption(
          "general",
          "miniEdit",
          "Edit Mini Meter",
          "Preview sample players and drag or resize the window. Turn off when finished."
        )}
        {#if settings.app.general.miniEdit}
          <label class="flex items-center gap-2">
            <select
              bind:value={settings.app.mini.previewPlayers}
              class="form-select rounded-md border-0 bg-neutral-700 text-sm focus:ring-0"
            >
              <option value={4}>4 players</option>
              <option value={8}>8 players</option>
            </select>
            <div class="ml-5 text-sm">Preview Party</div>
          </label>
        {/if}
        {@render settingOption(
          "mini",
          "bossHpBar",
          "Boss HP",
          "Show the boss's name and health above the players."
        )}
        <div class="flex flex-col gap-2">
          <p>Player Info</p>
          <div use:melt={$radioRoot} class="flex flex-col gap-2">
            {#each infoOptions as option}
              <div class="flex items-center gap-2">
                <button
                  use:melt={$item(option.value)}
                  class="size-5 cursor-default place-items-center rounded-full bg-neutral-600 shadow-sm hover:bg-neutral-600/80"
                  onclick={() => (settings.app.mini.info = option.value)}
                  id={option.value}
                >
                  {#if $isChecked(option.value)}
                    <div class="h-3 w-3 rounded-full bg-accent-500"></div>
                  {/if}
                </button>
                <label class="pl-5" for={option.value} id="{option}-label">
                  {option.label}
                </label>
              </div>
            {/each}
          </div>
        </div>
      {:else if currentTab === "Buffs"}
        {#if nehaFeatures.buffs}{@render settingOption(
          "buffs",
          "default",
          "Offensive Buffs Only",
          "Only show Damage, Crit, Atk Speed, and Cooldown buffs. Disabling this will show all buffs"
        )}{/if}
      {:else if currentTab === "Accessibility"}
        {@render scaleOption("meter")}
        {@render scaleOption("logs")}
        <label class="flex items-center gap-2">
          <input
            type="checkbox"
            bind:checked={settings.app.general.alwaysOnTop}
            onchange={async () => {
              await setAlwaysOnTop(settings.app.general.alwaysOnTop);
            }}
            class="form-checkbox size-5 rounded-sm border-0 bg-neutral-700 checked:text-accent-600 focus:ring-0"
          />
          <div class="ml-5">
            <div class="text-sm">Always on Top</div>
            <div class="text-xs text-neutral-300">Sets the live meter to always be on top of other windows.</div>
          </div>
        </label>
        {@render settingOption(
          "general",
          "constantLocalPlayerColor",
          "Constant Local Player Color",
          "Keeps the color for the local player the same regardless of class. (Change in Class Colors)"
        )}
        {@render settingOption(
          "general",
          "splitLines",
          "Split Lines",
          "Split breakdown lines with alternating background colors for better readability"
        )}
        {@render settingOption(
          "general",
          "underlineHovered",
          "Underline Hovered",
          "Underlines the text in the row when hovering over it for better readability"
        )}
        {#if nehaFeatures.launchWindows}{@render settingOption(
          "general",
          "hideMeterOnStart",
          "Hide Meter on Launch",
          "Hide the meter window when starting the app."
        )}{/if}
        {#if nehaFeatures.launchWindows}{@render settingOption(
          "general",
          "hideLogsOnStart",
          "Hide Logs on Launch",
          "Hide the logs window when starting the app."
        )}{/if}
        {#if !nehaFeatures.windowBlur}
          <!-- No blur: the backend has no command for it. -->
        {:else if settings.app.general.isWin11}
          <label class="flex items-center gap-2">
            <input
              type="checkbox"
              bind:checked={settings.app.general.blurWin11}
              onchange={async () => {
                await setBlur(settings.app.general.blurWin11);
              }}
              class="form-checkbox size-5 rounded-sm border-0 bg-neutral-700 checked:text-accent-600 focus:ring-0"
            />
            <div class="ml-5">
              <div class="text-sm">Blur Meter Background</div>
              <div class="text-xs text-neutral-300">
                Adds background blur effect to live meter (only works on Windows 10).
              </div>
            </div>
          </label>
        {:else}
          <label class="flex items-center gap-2">
            <input
              type="checkbox"
              bind:checked={settings.app.general.blur}
              onchange={async () => {
                await setBlur(settings.app.general.blur);
              }}
              class="form-checkbox size-5 rounded-sm border-0 bg-neutral-700 checked:text-accent-600 focus:ring-0"
            />
            <div class="ml-5">
              <div>Blur Meter Background</div>
              <div class="text-xs text-neutral-300">Adds background blur effect to live meter.</div>
            </div>
          </label>
        {/if}
        {#if settings.app.general.isWin11}
          {@render settingOption(
            "general",
            "transparent",
            "Transparent Meter",
            "Turn off to enable Dark Mode for Windows 11 (with blur setting off)."
          )}
        {:else}
          {@render settingOption(
            "general",
            "transparent",
            "Transparent Meter",
            "Toggle transparent background for live meter."
          )}
        {/if}
      {:else if currentTab === "Database"}
        <DatabaseInfo />
      {:else if currentTab === "Diagnostics"}
        <CaptureDiagnostics />
      {:else if currentTab === "Colors"}
        <ClassColors />
      {:else if currentTab === "Shortcuts"}
        <Shortcuts />
      {/if}
    </div>
  </div>
</div>

{#if $exitlagOpen}
  <div use:melt={$exitlagPortalled}>
    <div use:melt={$exitlagOverlay} class="fixed inset-0 z-50 bg-black/50" transition:fade={{ duration: 150 }}></div>
    <div
      class="fixed top-1/2 left-1/2 z-50 w-[28rem] -translate-x-1/2 -translate-y-1/2 rounded-xl bg-neutral-800/40 p-6 shadow-lg drop-shadow-xl backdrop-blur-xl
      {settings.app.general.accentColor} flex flex-col gap-4 text-white"
      use:melt={$exitlagContent}
    >
      <h2 use:melt={$exitlagTitle} class="text-lg font-semibold">
        {settings.app.general.exitlagCompat ? "Disable ExitLag Compatibility" : "Enable ExitLag Compatibility"}
      </h2>
      <p use:melt={$exitlagDescription} class="text-sm text-neutral-300">
        Neha Meter needs to restart to apply this change. Your game will disconnect back to server select.
      </p>
      <div class="flex justify-end gap-3">
        <button
          class="rounded-md bg-neutral-700 px-3 py-1.5 text-sm hover:bg-neutral-600 focus:ring-0 disabled:opacity-50"
          disabled={applyingExitlag}
          onclick={() => {
            $exitlagOpen = false;
          }}
        >
          Cancel
        </button>
        <button
          class="rounded-md bg-accent-500/70 px-3 py-1.5 text-sm hover:bg-accent-500/60 focus:ring-0 disabled:opacity-50"
          disabled={applyingExitlag}
          onclick={async () => {
            applyingExitlag = true;
            settings.app.general.exitlagCompat = !settings.app.general.exitlagCompat;
            await stopNineveh();
            await relaunchApp();
          }}
        >
          {applyingExitlag ? "Restarting..." : "Confirm"}
        </button>
      </div>
    </div>
  </div>
{/if}
