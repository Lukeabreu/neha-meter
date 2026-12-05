import { getCaptureDiagnostics } from "#lib/api.ts";

import { gameFlowMissing } from "./capture";

/** Whether the live capture sees the game, as this window last asked the backend. */
class GameFlow {
  missing = $state(false);

  /** Asks now and every few seconds from then on. Returns the function that stops it. */
  watch(): () => void {
    const ask = async () => {
      this.missing = gameFlowMissing(await getCaptureDiagnostics());
    };
    void ask();
    const timer = setInterval(ask, 3000);
    return () => clearInterval(timer);
  }
}

export const gameFlow = new GameFlow();
