/**
 * A value asked from Rust that follows a reactive key (MF D.8).
 *
 * Stores and panels that mirror a Rust query all need the same two things: ask again when
 * what the answer depends on changes (another project, another revision, another choice), and
 * drop the answer of a request that a newer one has overtaken. `Followed` owns both, so the
 * rule "what makes this stale" sits next to the query and no component has to remember to
 * refresh.
 *
 * The owner keeps its own state: `deliver` gets each current answer (or `null` for "nothing
 * to ask", for example no project), so the fields a store exposes stay as they are.
 */

import { untrack } from "svelte";

export interface FollowedOptions<K, T> {
  /**
   * What to ask for, read reactively: every signal it reads makes the value stale when it
   * changes. `null` means there is nothing to ask (no project, panel closed).
   */
  key: () => K | null;
  /** Asks Rust. Must not throw; wrap commands in `callCommand`. */
  load: (key: K) => Promise<T>;
  /** Takes the answer of the newest request, or `null` when the key is `null`. */
  deliver: (answer: T | null) => void;
  /** Runs when a request starts, for a loading state. */
  start?: () => void;
}

export class Followed<K, T> {
  readonly #options: FollowedOptions<K, T>;
  #turn = 0;

  constructor(options: FollowedOptions<K, T>) {
    this.#options = options;
  }

  /**
   * Asks now, for the key as it is. The answer is delivered unless a newer request started in
   * the meantime. Resolves when this request is settled, delivered or dropped.
   */
  async refresh(): Promise<void> {
    const turn = ++this.#turn;
    const key = untrack(this.#options.key);
    if (key === null) {
      this.#options.deliver(null);
      return;
    }
    this.#options.start?.();
    const answer = await untrack(() => this.#options.load(key));
    if (turn === this.#turn) {
      this.#options.deliver(answer);
    }
  }

  /** Drops the answer of a request that is on its way. */
  cancel(): void {
    this.#turn += 1;
  }

  /**
   * Follows the key from inside a component or another effect: asks at once and again
   * whenever the key changes, until the component is gone. Call it during component setup.
   */
  follow(): void {
    $effect(() => {
      this.#options.key();
      untrack(() => void this.refresh());
    });
  }

  /**
   * Follows the key for as long as the app runs, for a store of the app window. Returns the
   * function that stops it (tests).
   */
  followAlways(): () => void {
    return $effect.root(() => {
      this.follow();
    });
  }
}
