import { getPersonalBest, type PersonalBestCriteria } from "#lib/api.ts";
import { resolveLocalPlayerRole } from "#lib/constants/support.ts";
import type { EncounterState } from "#lib/encounter.svelte.ts";
import type { Entity } from "#lib/types.ts";
import { settings } from "#lib/stores.svelte.ts";
import {
  PersonalBestLookupController,
  buildPersonalBestCacheKey,
  resolveGateMatch
} from "./personalBest";

export function trackPersonalBest(enc: EncounterState, enabled: () => boolean) {
  const controller = new PersonalBestLookupController<PersonalBestCriteria>(
    getPersonalBest,
    (personalBest) => {
      enc.personalBest = personalBest;
    },
    (error) => console.error("failed to load personal best", error)
  );

  $effect(() => {
    const encounter = enc.encounter;
    if (!enabled() || !settings.app.meter.personalBest || !encounter?.currentBossName) {
      controller.sync(null);
      return;
    }

    const match = resolveGateMatch(encounter.currentBossName, encounter.currentBoss?.maxHp);
    // No row is keyed by the local player before they hit or while their name is unknown.
    const local: Entity | undefined = encounter.entities[encounter.localPlayer];
    const role = local ? resolveLocalPlayerRole(local) : null;
    if (!match || !role) {
      controller.sync(null);
      return;
    }

    const difficulty = encounter.difficulty ?? "";
    const isSupport = role === "support";
    const key = buildPersonalBestCacheKey({
      localPlayer: encounter.localPlayer,
      gateKey: match.gateKey,
      difficulty,
      isSupport,
      bossOnlyDamage: encounter.bossOnlyDamage
    });

    controller.sync({
      key,
      criteria: {
        localPlayer: encounter.localPlayer,
        bosses: match.bosses,
        difficulty,
        isSupport,
        bossOnlyDamage: encounter.bossOnlyDamage,
        bossMaxHpMin: match.bossMaxHpMin,
        bossMaxHpMax: match.bossMaxHpMax
      }
    });
  });
}
