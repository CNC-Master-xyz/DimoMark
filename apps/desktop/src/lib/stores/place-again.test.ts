// @vitest-environment happy-dom
import { describe, expect, it } from "vitest";
import type { CharId, ProjectPatched } from "$lib/ipc/bindings";
import type { Result } from "$lib/ipc/result";
import { PlaceAgainStore, type PlaceAgainApi, type PlaceAgainProject } from "./place-again.svelte";

function patched(changes: number): ProjectPatched {
  return {
    session: 1,
    revision: 1,
    patch: { changes: Array.from({ length: changes }, () => ({ type: "sheet_changed" })) },
    drawing: null,
    status: {
      file_name: null,
      modified: true,
      can_undo: true,
      can_redo: false,
      autosave: { state: "clean" },
    },
  } as unknown as ProjectPatched;
}

/** Rust's side: records the asked ids and answers with `answer`. */
function fakeRust(answer: Result<ProjectPatched>) {
  const asked: CharId[][] = [];
  const api: PlaceAgainApi = {
    replaceBalloons: (ids) => {
      asked.push(ids);
      return Promise.resolve(answer);
    },
  };
  const project: PlaceAgainProject = {
    async editWith(send, patchedOf) {
      const result = await send();
      if (result.status === "error") {
        return undefined;
      }
      patchedOf(result.data);
      return result.data;
    },
  };
  return { asked, store: new PlaceAgainStore(project, api) };
}

describe("PlaceAgainStore (FR-BAL-08)", () => {
  it("sends the ids once and says whether a balloon moved", async () => {
    const { asked, store } = fakeRust({ status: "ok", data: patched(1) });
    expect(await store.run(["a", "b"])).toBe(true);
    expect(asked).toEqual([["a", "b"]]);
    expect(store.busy).toBe(false);
  });

  it("reports no move when Rust changed nothing", async () => {
    const { store } = fakeRust({ status: "ok", data: patched(0) });
    expect(await store.run(["a"])).toBe(false);
  });

  it("sends nothing for an empty selection and reports a refusal as no move", async () => {
    const empty = fakeRust({ status: "ok", data: patched(1) });
    expect(await empty.store.run([])).toBe(false);
    expect(empty.asked).toEqual([]);

    const refused = fakeRust({
      status: "error",
      error: { type: "no_project" } as never,
    });
    expect(await refused.store.run(["a"])).toBe(false);
    expect(refused.store.busy).toBe(false);
  });
});
