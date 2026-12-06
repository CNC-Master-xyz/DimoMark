import { commands, type CharId, type ProjectPatched } from "$lib/ipc/bindings";
import { callCommand, type Result } from "$lib/ipc/result";
import { projectStore } from "./project.svelte";

/** The command. The generated `commands` in the app, a fake in tests. */
export interface PlaceAgainApi {
  replaceBalloons(ids: CharId[]): Promise<Result<ProjectPatched>>;
}

/** What the store needs of the project: the edit queue that applies the patch in turn. */
export interface PlaceAgainProject {
  editWith<T>(
    send: () => Promise<Result<T>>,
    patchedOf: (answer: T) => ProjectPatched | null,
  ): Promise<T | undefined>;
}

/**
 * "Place balloons again" (FR-BAL-08): Rust computes new positions for the balloons of the given
 * characteristics and moves them in one undo step (`replace_balloons`). The store only asks and
 * keeps the busy flag; it computes nothing (ADR 0001).
 */
export class PlaceAgainStore {
  /** True while Rust reads the sheets and places the balloons. */
  busy = $state(false);

  readonly #project: PlaceAgainProject;
  readonly #api: PlaceAgainApi;

  constructor(
    project: PlaceAgainProject = projectStore,
    api: PlaceAgainApi = commands as PlaceAgainApi,
  ) {
    this.#project = project;
    this.#api = api;
  }

  /**
   * Places the balloons of `ids` again. Resolves to whether a balloon moved; a refusal shows in
   * the window wide error line like other edits.
   */
  async run(ids: Iterable<CharId>): Promise<boolean> {
    const list = [...ids];
    if (list.length === 0 || this.busy) {
      return false;
    }
    this.busy = true;
    try {
      const answer = await this.#project.editWith(
        () => callCommand(() => this.#api.replaceBalloons(list)),
        (patched) => patched,
      );
      return answer !== undefined && answer.patch.changes.length > 0;
    } finally {
      this.busy = false;
    }
  }
}

/** The store of the app window. */
export const placeAgain = new PlaceAgainStore();
