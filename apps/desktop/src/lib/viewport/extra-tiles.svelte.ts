/**
 * Tiles a small view outside the drawing viewport needs, for example the source crop of the
 * review card (A.10, FR-REV-03). The tile service keeps one interest per document and drops
 * queued tiles outside it, so a second view that sent its own interest would cancel the tiles
 * of the drawing. Instead the drawing's canvas sends these ranges together with its own and
 * draws only its own (`SheetCanvas`, prop `extra`). View state only.
 */

import type { TileRange } from "$lib/ipc/bindings";

export class ExtraTiles {
  /** Document the ranges belong to, `null` when nothing is asked. */
  doc = $state<string | null>(null);
  ranges = $state.raw<readonly TileRange[]>([]);
  #owner: symbol | null = null;

  /** Asks for `ranges` of `doc` until the returned function is called. */
  request(doc: string, ranges: readonly TileRange[]): () => void {
    const owner = Symbol("extra tiles");
    this.#owner = owner;
    this.doc = doc;
    this.ranges = ranges;
    return () => {
      if (this.#owner === owner) {
        this.#owner = null;
        this.doc = null;
        this.ranges = [];
      }
    };
  }
}

/** The extra tiles of the app window, sent with the drawing viewport's interest. */
export const extraTiles = new ExtraTiles();
