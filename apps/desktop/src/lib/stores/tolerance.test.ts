// @vitest-environment happy-dom
/**
 * The tolerance store over a fake Rust (MF D.7): every edit Rust builds for it goes through
 * the edit queue of the project store, and a refusal is shown by this store, not in the window
 * wide error line.
 */

import { flushSync } from "svelte";
import { describe, expect, it, vi } from "vitest";
import type { CommandError, ProjectPatched } from "$lib/ipc/bindings";
import type { Result } from "$lib/ipc/result";
import { emptyPatch, fakeProjectApi, fakeToleranceApi, ok } from "$lib/test/fakes";
import { emptyProject, loaded } from "./fixtures";
import { ProjectStore } from "./project.svelte";
import { ToleranceStore, type ToleranceApi } from "./tolerance.svelte";

const REFUSED: CommandError = { kind: "rejected", reason: "internal", message: "no" };

function refused<T>(): Promise<Result<T>> {
  return Promise.resolve({ status: "error", error: REFUSED });
}

/** A patch event with one change, so the project store applies it. */
function patched(revision: number): ProjectPatched {
  return {
    ...emptyPatch(1, revision),
    patch: { changes: [{ type: "order_changed", before: [], after: [] }] },
  };
}

function setup(overrides: Partial<ToleranceApi>) {
  const rust = fakeProjectApi();
  const project = new ProjectStore(rust.api);
  project.load(loaded(1, emptyProject()), true);
  // What reaches the project: the revisions of the applied patch events, in order.
  const applied: number[] = [];
  vi.spyOn(project, "applyPatched").mockImplementation((event) => {
    applied.push(event.revision);
  });
  const tolerance = new ToleranceStore(fakeToleranceApi(overrides), project);
  return { rust, project, tolerance, applied };
}

describe("tolerance store edits (MF D.7)", () => {
  it("applies the patch of each edit built by Rust through the project", async () => {
    const s = setup({
      applyGeneralTolerance: () =>
        ok({ patched: patched(1), reinterpreted: 2, skipped_manual: 0, skipped_unreadable: 0 }),
      reinterpretCharacteristics: () =>
        ok({ patched: patched(2), reinterpreted: 1, skipped_manual: 1, skipped_unreadable: 0 }),
      setShorterLeg: () => ok({ patched: patched(3), outcome: "interpreted" }),
      importToleranceTable: () =>
        ok({ result: "imported", table: { id: "shop", version: 1 }, patched: patched(4) }),
    });
    expect((await s.tolerance.applyGeneralUpdate())?.reinterpreted).toBe(2);
    expect(s.tolerance.generalUpdated).toBe(2);
    expect((await s.tolerance.reinterpret(["c1"]))?.skipped_manual).toBe(1);
    expect(await s.tolerance.setShorterLeg("c1", " 25 ")).toBe(true);
    expect(s.tolerance.legOutcome).toEqual({ id: "c1", outcome: "interpreted" });
    await s.tolerance.importTable();
    expect(s.tolerance.imported).toBe("shop v1");
    expect(s.applied).toEqual([1, 2, 3, 4]);
    expect(s.project.error).toBeNull();
    expect(s.tolerance.busy).toBe(false);
  });

  it("applies no patch for an import that changes nothing", async () => {
    const s = setup({
      importToleranceTable: () => ok({ result: "unchanged", table: { id: "shop", version: 1 } }),
    });
    await s.tolerance.importTable();
    expect(s.tolerance.importUnchanged).toBe(true);
    expect(s.applied).toEqual([]);
  });

  it("shows a refusal itself and leaves the window wide error line alone", async () => {
    const s = setup({
      applyGeneralTolerance: refused,
      reinterpretCharacteristics: refused,
      setShorterLeg: refused,
      importToleranceTable: refused,
    });
    expect(await s.tolerance.applyGeneralUpdate()).toBeNull();
    expect(s.tolerance.error).toEqual(REFUSED);
    expect(await s.tolerance.reinterpret(["c1"])).toBeNull();
    expect(await s.tolerance.setShorterLeg("c1", "x")).toBe(false);
    expect(s.tolerance.legError).toEqual({ id: "c1", error: REFUSED });
    await s.tolerance.importTable();
    expect(s.applied).toEqual([]);
    expect(s.project.error).toBeNull();
    expect(s.tolerance.busy).toBe(false);
  });

  it("waits its turn behind an edit that was sent before it", async () => {
    const order: string[] = [];
    let release: () => void = () => undefined;
    const s = setup({
      setShorterLeg: () => {
        order.push("leg sent");
        return ok({ patched: patched(2), outcome: "interpreted" });
      },
    });
    // The command is slow: Rust answers only when released.
    s.rust.api.execute = () =>
      new Promise((resolve) => {
        release = () => {
          order.push("command answered");
          resolve({ status: "ok", data: patched(1) });
        };
      });
    const first = s.project.execute({ type: "unlock_numbering" });
    const second = s.tolerance.setShorterLeg("c1", "25");
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(order).toEqual([]);
    release();
    await Promise.all([first, second]);
    // The leg was sent only after the earlier command was answered and applied.
    expect(order).toEqual(["command answered", "leg sent"]);
    expect(s.applied).toEqual([1, 2]);
  });
});

describe("the tolerance store follows the project (MF D.8)", () => {
  async function settled(): Promise<void> {
    flushSync();
    await new Promise((resolve) => setTimeout(resolve, 0));
    flushSync();
  }

  it("asks for the tables per project and per change of the tolerance settings only", async () => {
    let asked = 0;
    const rust = fakeProjectApi();
    const project = new ProjectStore(rust.api);
    const tolerance = new ToleranceStore(
      fakeToleranceApi({
        toleranceTables: () => {
          asked += 1;
          return ok([]);
        },
      }),
      project,
    );
    tolerance.follow();
    tolerance.follow(); // Asking twice follows once.
    await settled();
    expect(asked).toBe(0); // No project: nothing to ask.

    project.load(loaded(1, emptyProject()), true);
    await settled();
    expect(asked).toBe(1);

    // A patch that leaves the tolerance settings alone does not ask again.
    project.applyPatched({
      ...emptyPatch(1, 1),
      patch: { changes: [{ type: "order_changed", before: [], after: [] }] },
    });
    await settled();
    expect(project.revision).toBe(1);
    expect(asked).toBe(1);

    // New settings (an import, an undo) do, and so does another project.
    const before = emptyProject().settings;
    const after = { ...before, tolerance: { ...before.tolerance, mm_places: 4 } };
    project.applyPatched({
      ...emptyPatch(1, 2),
      patch: { changes: [{ type: "settings_changed", before, after }] },
    });
    await settled();
    expect(asked).toBe(2);
    project.load(loaded(2, emptyProject()), true);
    await settled();
    expect(asked).toBe(3);

    tolerance.stopFollowing();
    project.load(loaded(3, emptyProject()), true);
    await settled();
    expect(asked).toBe(3);
  });

  it("withdraws an open offer when another project opens", async () => {
    const rust = fakeProjectApi();
    const project = new ProjectStore(rust.api);
    project.load(loaded(1, emptyProject()), true);
    const tolerance = new ToleranceStore(
      fakeToleranceApi({
        updateToleranceSettings: () =>
          ok({ patched: emptyPatch(1, 0), general_offer: { count: 2, removing: false } }),
      }),
      project,
    );
    tolerance.follow();
    await settled();
    await tolerance.setSettings([{ field: "general", value: null }]);
    expect(tolerance.generalOffer).toMatchObject({ count: 2, removing: false });
    project.load(loaded(2, emptyProject()), true);
    await settled();
    expect(tolerance.generalOffer).toBeNull();
    tolerance.stopFollowing();
  });
});
