import { untrack } from "svelte";
import { prefersReducedMotion } from "svelte/motion";

import { easeToward } from "./easing";

/**
 * A number shown on screen that glides toward its source instead of jumping with it.
 * It starts on the source value, and follows it exactly while `exact` holds or the user
 * asked for reduced motion. Create it while a component is being set up.
 */
export class EasedNumber {
  #shown = $state(0);
  #target = 0;
  #frame = 0;
  #last = 0;
  #snap: number;

  constructor(source: () => number, snap: number, exact: () => boolean = () => false) {
    this.#snap = snap;
    this.#shown = this.#target = untrack(source);

    $effect(() => {
      const value = source();
      this.#target = value;
      if (exact() || prefersReducedMotion.current || !Number.isFinite(value)) {
        this.#stop();
        this.#shown = value;
      } else if (!this.#frame && untrack(() => this.#shown) !== value) {
        this.#last = performance.now();
        this.#frame = requestAnimationFrame(this.#step);
      }
    });
    $effect(() => () => this.#stop());
  }

  get current(): number {
    return this.#shown;
  }

  #step = (now: number) => {
    // A value that turned NaN or infinite has no distance to cover.
    this.#shown = Number.isFinite(this.#shown)
      ? easeToward(this.#shown, this.#target, now - this.#last, this.#snap)
      : this.#target;
    this.#last = now;
    this.#frame = this.#shown === this.#target ? 0 : requestAnimationFrame(this.#step);
  };

  #stop() {
    cancelAnimationFrame(this.#frame);
    this.#frame = 0;
  }
}
