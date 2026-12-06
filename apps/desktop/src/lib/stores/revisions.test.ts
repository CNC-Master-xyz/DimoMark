/**
 * The revision store (A.20, FR-RVC-01 to FR-RVC-03): the import job, its plan, the sheet
 * pairing, the import and the comparison, against a fake of the Rust commands.
 */
import { describe, expect, it, vi } from "vitest";
import type { JobProgress } from "$lib/ipc/bindings";
import { COMPARISON, fakeRevisionApi, importView } from "$lib/revision/fixtures";
import { emptyPatch, fakeProjectApi, ok } from "$lib/test/fakes";
import { loaded } from "./fixtures";
import { ProjectStore } from "./project.svelte";
import { RevisionStore, type RevisionApi } from "./revisions.svelte";

function setup(overrides: Partial<RevisionApi> = {}) {
  const rust = fakeRevisionApi(overrides);
  const project = new ProjectStore(fakeProjectApi().api);
  project.load(loaded(1));
  const store = new RevisionStore(rust.api, project);
  return { ...rust, store, project };
}

describe("revision store (A.20)", () => {
  it("runs the import job, shows its progress and then the plan", async () => {
    const { store, progress, finish } = setup();
    await store.connect();
    await store.start();
    expect(store.import).toEqual({ state: "running", job: 7, fraction: 0 });
    progress({ id: 7, fraction: 0.5, message: "" } satisfies JobProgress);
    progress({ id: 8, fraction: 0.9, message: "" } satisfies JobProgress);
    expect(store.import).toMatchObject({ state: "running", fraction: 0.5 });
    finish({ id: 7, outcome: { state: "ready", import: importView() } });
    expect(store.import).toMatchObject({ state: "ready", busy: false });
  });

  it("takes an end that came before the job ID", async () => {
    const rust = fakeRevisionApi();
    const project = new ProjectStore(fakeProjectApi().api);
    const store = new RevisionStore(
      {
        ...rust.api,
        startRevisionImport: () => {
          rust.finish({ id: 7, outcome: { state: "ready", import: importView() } });
          return ok(7);
        },
      },
      project,
    );
    await store.connect();
    await store.start();
    expect(store.import.state).toBe("ready");
  });

  it("stays closed when the file dialog is cancelled", async () => {
    const { store } = setup({ startRevisionImport: () => ok(null) });
    await store.start();
    expect(store.import.state).toBe("closed");
  });

  it("shows a failed job and closes on a cancelled one", async () => {
    const { store, finish } = setup();
    await store.connect();
    await store.start();
    finish({
      id: 7,
      outcome: { state: "failed", error: { kind: "task_failed", message: "boom" } },
    });
    expect(store.import.state).toBe("failed");
    await store.start();
    finish({ id: 7, outcome: { state: "cancelled" } });
    expect(store.import.state).toBe("closed");
  });

  it("sends a corrected sheet pairing and shows the new plan", async () => {
    const { store, finish, calls } = setup();
    await store.connect();
    await store.start();
    finish({ id: 7, outcome: { state: "ready", import: importView() } });
    await store.pair(0, null);
    expect(calls).toContain("pair 7 [null]");
    expect(store.import).toMatchObject({ state: "ready", busy: false });
    if (store.import.state === "ready") {
      expect(store.import.view.plan.pairs[0]?.old_index).toBeNull();
    }
  });

  it("imports with the label, then opens the comparison", async () => {
    const { store, finish, calls } = setup();
    await store.connect();
    await store.start();
    finish({ id: 7, outcome: { state: "ready", import: importView() } });
    store.label = "B";
    expect(await store.apply()).toBe(true);
    expect(calls).toEqual(["start", "apply 7 B", "comparison"]);
    expect(store.import.state).toBe("closed");
    expect(store.comparison).toEqual(COMPARISON);
    await store.closeComparison();
    expect(store.comparison).toBeNull();
    expect(calls.at(-1)).toBe("close comparison");
  });

  it("keeps the dialog open with the reason when Rust refuses the import", async () => {
    const error = { kind: "rejected", reason: "invalid_revision", message: "changed" } as const;
    const { store, finish } = setup({
      applyRevisionImport: () => Promise.resolve({ status: "error", error }),
    });
    await store.connect();
    await store.start();
    finish({ id: 7, outcome: { state: "ready", import: importView() } });
    expect(await store.apply()).toBe(false);
    expect(store.import).toMatchObject({ state: "ready", busy: false });
    expect(store.error).toEqual(error);
    expect(store.comparison).toBeNull();
  });

  it("cancels a running job and drops a waiting plan on close", async () => {
    const { store, finish, calls } = setup();
    await store.connect();
    await store.start();
    await store.close();
    expect(calls).toContain("cancel 7");
    await store.start();
    finish({ id: 7, outcome: { state: "ready", import: importView() } });
    await store.close();
    expect(calls).toContain("discard 7");
    expect(store.import.state).toBe("closed");
  });

  it("resolves a changed characteristic through Rust", async () => {
    const resolve = vi.fn(() => ok(emptyPatch(1, 1)));
    const { store } = setup({ resolveRevisionChange: resolve });
    expect(await store.resolve("c1", false)).toBe(true);
    expect(resolve).toHaveBeenCalledWith("c1", false);
  });
});
